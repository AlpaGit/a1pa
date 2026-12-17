use super::*;
use crate::cli::DECLINED;
use tokio::sync::mpsc;

fn stream() -> (AppStream, mpsc::UnboundedReceiver<Event>) {
    let (tx, rx) = mpsc::unbounded_channel();
    (AppStream::new(Live::new(tx)), rx)
}

fn drain(rx: &mut mpsc::UnboundedReceiver<Event>) -> Vec<Event> {
    std::iter::from_fn(|| rx.try_recv().ok()).collect()
}

fn note(s: &mut AppStream, method: &str, p: Value) -> Option<Outcome> {
    s.note(method, &p, Some("tu"))
}

#[test]
fn its_plan_is_told_as_it_stands_for_its_turn_only() {
    let (mut s, mut rx) = stream();
    let plan = |turn: &str| {
        json!({"threadId": "th", "turnId": turn, "explanation": null, "plan": [
            {"step": "Look", "status": "completed"},
            {"step": "Fix", "status": "inProgress"},
        ]})
    };
    note(&mut s, "turn/plan/updated", plan("other"));
    assert!(drain(&mut rx).is_empty(), "another turn's plan");
    note(&mut s, "turn/plan/updated", plan("tu"));
    let told = drain(&mut rx);
    assert!(
        matches!(&told[..], [Event::Todos(t)] if t[1].state == alpaa_core::TodoState::Doing),
        "{told:?}"
    );
}

#[test]
fn a_turn_with_a_command() {
    let (mut s, mut rx) = stream();
    let cmd = json!({"id": "c1", "type": "commandExecution", "command": "cargo test", "cwd": "D:/p", "commandActions": [], "status": "inProgress"});
    note(&mut s, "item/started", json!({"item": cmd}));
    assert_eq!(
        s.doing.get("c1").map(String::as_str),
        Some("cargo test"),
        "what its approval shows"
    );
    let mut done = cmd.clone();
    done["status"] = json!("completed");
    done["exitCode"] = json!(0);
    done["aggregatedOutput"] = json!("ok: 12 passed");
    note(&mut s, "item/completed", json!({"item": done}));
    note(
        &mut s,
        "item/agentMessage/delta",
        json!({"itemId": "m1", "delta": "All "}),
    );
    note(
        &mut s,
        "item/agentMessage/delta",
        json!({"itemId": "m1", "delta": "pass."}),
    );
    note(
        &mut s,
        "item/completed",
        json!({"item": {"id": "m1", "type": "agentMessage", "text": "All pass."}}),
    );
    let usage = json!({"tokenUsage": {"last": {"inputTokens": 1200, "cachedInputTokens": 1000, "outputTokens": 30, "reasoningOutputTokens": 0, "totalTokens": 1230}, "total": {"inputTokens": 1200, "cachedInputTokens": 1000, "outputTokens": 30, "reasoningOutputTokens": 0, "totalTokens": 1230}}});
    note(&mut s, "thread/tokenUsage/updated", usage.clone());
    note(&mut s, "thread/tokenUsage/updated", usage);
    let end = note(
        &mut s,
        "turn/completed",
        json!({"turn": {"id": "tu", "status": "completed", "items": []}}),
    );
    assert_eq!(
        end,
        Some(Outcome {
            ok: true,
            text: "All pass.".into(),
            info: Value::Null
        })
    );
    let events = drain(&mut rx);
    assert_eq!(
        events,
        vec![
            Event::Entry {
                kind: Kind::Tool,
                text: r#"commandExecution {"command":"cargo test","cwd":"D:/p"}"#.into()
            },
            Event::Entry {
                kind: Kind::Echo,
                text: "ok: 12 passed".into()
            },
            Event::Text("All ".into()),
            Event::Text("pass.".into()),
            Event::Entry {
                kind: Kind::Agent,
                text: "All pass.".into()
            },
            Event::Usage(Usage {
                input: 200,
                cache_read: 1000,
                cache_write: 0,
                output: 30,
                web_searches: 0,
                cache_write_long: 0,
            }),
        ],
        "the call logged as it starts, the usage counted once"
    );
    assert!(s.began);
}

#[test]
fn results() {
    let declined =
        json!({"id": "c", "type": "commandExecution", "command": "rm -rf x", "status": "declined"});
    assert_eq!(
        echo(&declined, Some(DECLINED)),
        format!("error: {DECLINED}")
    );
    // Declined by the user's message: its result says so, as Claude Code's does.
    assert_eq!(
        echo(&declined, Some(alpaa_core::ANSWERED)),
        format!("error: {}", alpaa_core::ANSWERED)
    );
    assert_eq!(
        echo(&declined, None),
        "error: declined",
        "Codex's own review declined it, not the user"
    );
    let failed = json!({"id": "c", "type": "commandExecution", "command": "false", "status": "failed", "exitCode": 1, "aggregatedOutput": ""});
    assert_eq!(echo(&failed, None), "error: exit code 1\n(no output)");
    let files = json!({"id": "f", "type": "fileChange", "status": "completed", "changes": [
        {"path": "src/a.rs", "kind": {"type": "update"}, "diff": "@@ -1 +1 @@\n-a\n+b"},
        {"path": "src/b.rs", "kind": {"type": "add"}, "diff": "+new"}
    ]});
    assert_eq!(echo(&files, None), "update src/a.rs\nadd src/b.rs");
    assert_eq!(
        doing(&files).as_deref(),
        Some("update src/a.rs\n@@ -1 +1 @@\n-a\n+b\n\nadd src/b.rs\n+new")
    );
    let ours = json!({"id": "z", "type": "mcpToolCall", "server": "a1pa", "tool": "recall", "arguments": {"id": 0, "n": 2}, "status": "completed", "result": {"content": [{"type": "text", "text": "0+1|hello"}]}});
    assert_eq!(call(&ours).as_deref(), Some(r#"recall {"id":0,"n":2}"#));
    assert_eq!(echo(&ours, None), "0+1|hello");
    let theirs = json!({"id": "g", "type": "mcpToolCall", "server": "github", "tool": "get_issue", "arguments": {"n": 1}, "status": "failed", "error": {"message": "404"}});
    assert_eq!(
        call(&theirs).as_deref(),
        Some(r#"mcp__github__get_issue {"n":1}"#)
    );
    assert_eq!(echo(&theirs, None), "error: 404");
    assert_eq!(
        call(&json!({"id": "m", "type": "agentMessage", "text": "x"})),
        None
    );
    let other = json!({"id": "v", "type": "imageView", "path": "a.png"});
    assert_eq!(
        call(&other).as_deref(),
        Some(r#"imageView {"path":"a.png"}"#)
    );
    assert_eq!(echo(&other, None), "(done)");
}

#[test]
fn failures_and_retries() {
    let (mut s, mut rx) = stream();
    note(
        &mut s,
        "item/agentMessage/delta",
        json!({"itemId": "m1", "delta": "Half"}),
    );
    note(
        &mut s,
        "error",
        json!({"error": {"message": "stream disconnected"}, "willRetry": true}),
    );
    assert!(s.seen().is_empty(), "what streamed of it goes");
    let events = drain(&mut rx);
    assert_eq!(
        events.last(),
        Some(&Event::Retry {
            why: "stream disconnected".into(),
            wait_ms: 0
        })
    );
    let end = note(
        &mut s,
        "turn/completed",
        json!({"turn": {"id": "tu", "status": "failed", "error": {"message": "You've hit your usage limit. Try again at 8:30 PM.", "codexErrorInfo": "usageLimitExceeded"}}}),
    );
    let end = end.unwrap();
    assert!(!end.ok);
    assert_eq!(
        end.text,
        "You've hit your usage limit. Try again at 8:30 PM."
    );
    assert_eq!(end.info, json!("usageLimitExceeded"));
    assert_eq!(
        note(
            &mut s,
            "turn/completed",
            json!({"turn": {"id": "other", "status": "completed"}})
        ),
        None,
        "another turn's end is not ours"
    );
}

#[test]
fn an_unstreamed_reply_and_thought_still_show() {
    let (mut s, mut rx) = stream();
    note(
        &mut s,
        "item/completed",
        json!({"item": {"id": "r", "type": "reasoning", "summary": ["**Plan**", "Then"]}}),
    );
    note(
        &mut s,
        "item/completed",
        json!({"item": {"id": "m", "type": "agentMessage", "text": "Hi"}}),
    );
    assert_eq!(
        drain(&mut rx),
        vec![
            Event::Thought("**Plan**\n\nThen".into()),
            Event::Text("Hi".into()),
            Event::Entry {
                kind: Kind::Agent,
                text: "Hi".into()
            },
        ]
    );
}
