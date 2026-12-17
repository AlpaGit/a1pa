//! Protocol-surface checks: requests written by the call and events read by its caller.

use super::*;
use alpaa_core::{Block, Pick, Usage};
use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};

fn ask(model: &str) -> Ask {
    Ask {
        pick: Pick {
            connector: "agent".into(),
            model: model.into(),
            effort: None,
            speed: None,
        },
        system: "system".into(),
        blocks: vec![Block::new("hello", true)],
        imgs: Vec::new(),
        tools: None,
        foreground: false,
    }
}

fn next(lines: &mut UnboundedReceiver<String>) -> Value {
    serde_json::from_str(&lines.try_recv().expect("a request")).unwrap()
}

fn open(call: &mut Call<'_>, lines: &mut UnboundedReceiver<String>, close: Value) -> Value {
    call.start();
    let init = next(lines);
    call.on(&json!({"id": init["id"], "result": {"protocolVersion": 1,
        "agentCapabilities": {"loadSession": true, "sessionCapabilities": {"close": close}}}}));
    let new = next(lines);
    call.on(&json!({"id": new["id"], "result": {"sessionId": "s",
        "models": {"currentModelId": "m1", "availableModels": [{"modelId": "m1"}]}}}));
    next(lines)
}

struct Resumed;

impl ToolHost for Resumed {
    fn specs(&self) -> Arc<[alpaa_core::ToolSpec]> {
        Arc::default()
    }
    fn call(&self, _: String, _: Value) -> alpaa_core::BoxFuture<'static, Say> {
        Box::pin(async { Say::text("unused") })
    }
    fn native(&self) -> Option<Native> {
        Some(Native {
            resume: Some("s".into()),
            fork: false,
            command: false,
        })
    }
}

#[test]
fn resumed_and_following_prompts_do_not_mislabel_cumulative_usage_as_a_new_turn() {
    for resumed in [false, true] {
        let mut ask = ask("default");
        if resumed {
            ask.tools = Some(Arc::new(Resumed));
        }
        let (tx, mut lines) = unbounded_channel();
        let (events, mut rx) = unbounded_channel();
        let mut call = Call::new(&ask, PathBuf::from("."), None, tx, &events);
        let first = open(&mut call, &mut lines, Value::Null);
        call.hand(Say::text("more"));
        // Sent now: the prompt is cancelled for it (an agent may end it normally all the same).
        assert_eq!(next(&mut lines)["method"], "session/cancel");
        let usage = json!({"inputTokens": 50, "outputTokens": 3, "totalTokens": 53});
        call.on(&json!({"id": first["id"], "result": {"stopReason": "end_turn", "usage": usage}}));
        let second = next(&mut lines);
        assert_eq!(second["method"], "session/prompt");
        call.on(&json!({"id": second["id"], "result": {"stopReason": "end_turn", "usage": usage}}));
        let count = std::iter::from_fn(|| rx.try_recv().ok())
            .filter(|e| matches!(e, Event::Usage(_)))
            .count();
        assert_eq!(count, usize::from(!resumed));
    }
}

#[test]
fn close_requires_the_negotiated_object_and_keeps_the_finished_answer() {
    for (capability, expected) in [
        (Value::Null, false),
        (json!(true), false),
        (json!({}), true),
    ] {
        let ask = ask("default");
        let (tx, mut lines) = unbounded_channel();
        let (events, _rx) = unbounded_channel();
        let mut call = Call::new(&ask, PathBuf::from("."), None, tx, &events);
        let prompt = open(&mut call, &mut lines, capability);
        call.on(&json!({"id": prompt["id"], "result": {"stopReason": "end_turn"}}));
        assert!(matches!(call.outcome, Some(Outcome::Done(_))));
        assert_eq!(call.close().is_some(), expected);
        if expected {
            let close = next(&mut lines);
            assert_eq!(close["method"], "session/close");
            assert_eq!(close["params"], json!({"sessionId": "s"}));
        }
        call.hang_up();
        assert!(matches!(
            lines.try_recv(),
            Err(tokio::sync::mpsc::error::TryRecvError::Disconnected)
        ));
    }
}

#[test]
fn a_model_added_by_hand_is_requested_and_its_rejection_uses_the_agents_model() {
    let ask = ask("added");
    let (tx, mut lines) = unbounded_channel();
    let (events, _rx) = unbounded_channel();
    let mut call = Call::new(&ask, PathBuf::from("."), None, tx, &events);
    let model = open(&mut call, &mut lines, Value::Null);
    assert_eq!(model["method"], "session/set_model");
    assert_eq!(model["params"]["modelId"], "added");
    call.on(&json!({"id": model["id"], "error": {"code": -32602, "message": "Unknown model"}}));
    assert_eq!(next(&mut lines)["method"], "session/prompt");
}

#[test]
fn usage_only_emits_a_breakdown_when_the_total_identifies_the_categories() {
    // Same input and output, four possible total meanings, then an ambiguous equality.
    for (read, write, thought, total, expected) in [
        (40, 0, 2, Some(53), Some((10, 3))),
        (40, 0, 2, Some(55), Some((10, 5))),
        (40, 0, 2, Some(93), Some((50, 3))),
        (40, 0, 2, Some(95), Some((50, 5))),
        (2, 0, 2, Some(55), None),
        (40, 0, 2, None, None),
        (40, 0, 2, Some(54), None),
        (2, 3, 2, Some(55), None),
        (2, 3, 0, Some(56), Some((48, 3))),
    ] {
        let ask = ask("default");
        let (tx, mut lines) = unbounded_channel();
        let (events, mut rx) = unbounded_channel();
        let mut call = Call::new(&ask, PathBuf::from("."), None, tx, &events);
        let prompt = open(&mut call, &mut lines, Value::Null);
        call.on(&json!({"id": prompt["id"], "result": {"stopReason": "end_turn", "usage": {
            "inputTokens": 50, "outputTokens": 3, "cachedReadTokens": read, "cachedWriteTokens": write,
            "thoughtTokens": thought, "totalTokens": total}}}));
        let usages: Vec<Usage> = std::iter::from_fn(|| rx.try_recv().ok())
            .filter_map(|e| match e {
                Event::Usage(u) => Some(u),
                _ => None,
            })
            .collect();
        match expected {
            Some((input, output)) => assert_eq!(
                usages,
                [Usage {
                    input,
                    output,
                    cache_read: read,
                    cache_write: write,
                    web_searches: 0,
                    cache_write_long: 0,
                }]
            ),
            None => assert!(usages.is_empty(), "ambiguous counts are unmeasured"),
        }
    }
}

fn update(u: Value) -> Value {
    json!({"method": "session/update", "params": {"sessionId": "s", "update": u}})
}

/// A message sent now waits for the tool call under way (forming, then running), then the
/// prompt is cancelled for it, and it goes in the next prompt of the session.
#[test]
fn a_message_sent_now_waits_for_the_tool_call_then_cancels_the_prompt() {
    let ask = ask("default");
    let (tx, mut lines) = unbounded_channel();
    let (events, _rx) = unbounded_channel();
    let mut call = Call::new(&ask, PathBuf::from("."), None, tx, &events);
    let first = open(&mut call, &mut lines, Value::Null);
    call.on(&update(
        json!({"sessionUpdate": "tool_call", "toolCallId": "t",
        "kind": "read", "status": "pending"}),
    ));
    call.hand(Say::text("publish it"));
    call.on(&update(
        json!({"sessionUpdate": "tool_call_update", "toolCallId": "t",
        "status": "in_progress"}),
    ));
    assert!(lines.try_recv().is_err(), "never during a tool call");
    call.on(&update(
        json!({"sessionUpdate": "tool_call_update", "toolCallId": "t",
        "status": "completed"}),
    ));
    assert_eq!(next(&mut lines)["method"], "session/cancel");
    call.on(&json!({"id": first["id"], "result": {"stopReason": "cancelled"}}));
    let second = next(&mut lines);
    assert_eq!(second["method"], "session/prompt");
    assert!(second.to_string().contains("publish it"), "{second}");
}

/// A queued message the user took back before the turn reached a step's end.
#[derive(Debug)]
struct TakenBack;

impl alpaa_core::PendingInput for TakenBack {
    fn pending(&self) -> bool {
        false
    }
    fn claim(&self) -> alpaa_core::BoxFuture<'_, Option<Say>> {
        Box::pin(async { None })
    }
}

#[test]
fn a_message_taken_back_cancels_nothing() {
    let ask = ask("default");
    let (tx, mut lines) = unbounded_channel();
    let (events, _rx) = unbounded_channel();
    let mut call = Call::new(&ask, PathBuf::from("."), None, tx, &events);
    let first = open(&mut call, &mut lines, Value::Null);
    call.hand(alpaa_core::Input::Pending(Arc::new(TakenBack)));
    call.on(&update(json!({"sessionUpdate": "agent_message_chunk",
        "content": {"type": "text", "text": "Done."}})));
    assert!(
        lines.try_recv().is_err(),
        "no cancel for a message taken back"
    );
    call.on(&json!({"id": first["id"], "result": {"stopReason": "end_turn"}}));
    assert!(matches!(&call.outcome, Some(Outcome::Done(t)) if t == "Done."));
}

#[test]
fn antigravity_usage_update_keeps_done_answer_and_still_catches_limit_failures() {
    let ask = ask("default");
    let (tx, mut lines) = unbounded_channel();
    let (events, _rx) = unbounded_channel();
    let mut call = Call::new(&ask, PathBuf::from("."), None, tx, &events);
    call.antigravity = true;
    let first = open(&mut call, &mut lines, Value::Null);
    call.on(&update(json!({"sessionUpdate": "agent_message_chunk",
        "content": {"type": "text", "text": "All set."}})));
    call.on(&update(
        json!({"sessionUpdate": "usage_update", "used": 2966, "size": 1048576}),
    ));
    call.on(&json!({"id": first["id"], "result": {"stopReason": "end_turn"}}));
    assert!(matches!(&call.outcome, Some(Outcome::Done(t)) if t == "All set."));

    let (tx, mut lines) = unbounded_channel();
    let (events, _rx) = unbounded_channel();
    let mut call = Call::new(&ask, PathBuf::from("."), None, tx, &events);
    call.antigravity = true;
    let first = open(&mut call, &mut lines, Value::Null);
    call.on(&update(json!({"sessionUpdate": "agent_message_chunk",
        "content": {"type": "text", "text": "Usage Limit Reached\n\nYou have reached your current quota for this period."}})));
    call.on(&update(
        json!({"sessionUpdate": "usage_update", "used": 2966, "size": 1048576}),
    ));
    call.on(&json!({"id": first["id"], "result": {"stopReason": "end_turn"}}));
    assert!(matches!(
        &call.outcome,
        Some(Outcome::Failed(Class::Limit, _))
    ));
}
