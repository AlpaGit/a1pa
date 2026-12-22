use super::*;
use alpaa_core::{Ask, Stop};
use chrono::Datelike;
use tokio::sync::mpsc;

fn stream(tools: bool) -> (ClaudeStream, mpsc::UnboundedReceiver<Event>) {
    let (tx, rx) = mpsc::unbounded_channel();
    (ClaudeStream::new(tools, Live::new(tx)), rx)
}

fn drain(rx: &mut mpsc::UnboundedReceiver<Event>) -> Vec<Event> {
    std::iter::from_fn(|| rx.try_recv().ok()).collect()
}

struct NoTools;

impl alpaa_core::ToolHost for NoTools {
    fn specs(&self) -> std::sync::Arc<[alpaa_core::ToolSpec]> {
        Default::default()
    }

    fn call(&self, _: String, _: Value) -> alpaa_core::BoxFuture<'static, alpaa_core::Say> {
        Box::pin(async { alpaa_core::Say::default() })
    }
}

/// A background call's input: no tools at all.
fn background_call() -> Ask {
    Ask {
        pick: alpaa_core::Pick {
            connector: "c".into(),
            model: "haiku".into(),
            effort: None,
            speed: None,
        },
        system: "s".into(),
        blocks: Vec::new(),
        imgs: Vec::new(),
        tools: None,
        foreground: false,
    }
}

/// A turn's: with tools.
fn turn() -> Ask {
    Ask {
        tools: Some(std::sync::Arc::new(NoTools)),
        foreground: true,
        ..background_call()
    }
}

/// Its task list as Claude Code 2.1 builds it in a stream (`TaskCreate`, its result, then
/// `TaskUpdate`), a sub-agent's left out.
#[test]
fn its_task_list_is_told_as_it_stands_and_a_subagents_is_not() {
    let (mut s, mut rx) = stream(true);
    let lines = [
        r#"{"type":"assistant","message":{"content":[{"type":"tool_use","id":"t9","name":"TaskCreate","input":{"subject":"Inner","description":"d","activeForm":"x"}}]},"parent_tool_use_id":"p1"}"#,
        r#"{"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"t9","content":"Task #1 created successfully: Inner"}]},"parent_tool_use_id":"p1"}"#,
        r#"{"type":"assistant","message":{"content":[{"type":"tool_use","id":"t1","name":"TaskCreate","input":{"subject":"Read the parser","description":"d","activeForm":"Reading the parser"}}]},"parent_tool_use_id":null}"#,
        r#"{"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"t1","content":"Task #1 created successfully: Read the parser"}]},"parent_tool_use_id":null}"#,
        r#"{"type":"assistant","message":{"content":[{"type":"tool_use","id":"t2","name":"TaskUpdate","input":{"taskId":"1","status":"in_progress"}}]},"parent_tool_use_id":null}"#,
    ];
    for l in lines {
        s.line(l).unwrap();
    }
    let todos: Vec<Vec<alpaa_core::Todo>> = drain(&mut rx)
        .into_iter()
        .filter_map(|e| match e {
            Event::Todos(t) => Some(t),
            _ => None,
        })
        .collect();
    assert_eq!(todos.len(), 2, "made, then at work: the main agent's only");
    assert_eq!(todos[1][0].text, "Read the parser");
    assert_eq!(todos[1][0].state, alpaa_core::TodoState::Doing);
    assert_eq!(todos[1][0].words(), "Reading the parser", "its activeForm");
}

/// Lines as Claude Code 2.1 writes them for a turn with one tool call.
const TURN: &[&str] = &[
    r#"{"type":"system","subtype":"init","session_id":"s","tools":["mcp__a1pa__recall"],"mcp_servers":[{"name":"a1pa","status":"connected"}],"model":"claude-opus-5-5"}"#,
    r#"{"type":"stream_event","event":{"type":"message_start","message":{"usage":{"input_tokens":3,"cache_creation_input_tokens":1000,"cache_read_input_tokens":20000,"output_tokens":1}}},"parent_tool_use_id":null,"session_id":"s"}"#,
    r#"{"type":"stream_event","event":{"type":"content_block_start","index":0,"content_block":{"type":"thinking","thinking":""}},"parent_tool_use_id":null}"#,
    r#"{"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"thinking_delta","thinking":"Let me look."}},"parent_tool_use_id":null}"#,
    r#"{"type":"stream_event","event":{"type":"content_block_start","index":1,"content_block":{"type":"tool_use","id":"t1","name":"mcp__a1pa__recall","input":{}}},"parent_tool_use_id":null}"#,
    r#"{"type":"stream_event","event":{"type":"content_block_delta","index":1,"delta":{"type":"input_json_delta","partial_json":"{\"id\":0,\"n\":2}"}},"parent_tool_use_id":null}"#,
    r#"{"type":"assistant","message":{"content":[{"type":"thinking","thinking":"Let me look.","signature":"x"}]},"parent_tool_use_id":null,"session_id":"s"}"#,
    r#"{"type":"assistant","message":{"content":[{"type":"tool_use","id":"t1","name":"mcp__a1pa__recall","input":{"id":0,"n":2}}]},"parent_tool_use_id":null,"session_id":"s"}"#,
    r#"{"type":"stream_event","event":{"type":"message_delta","delta":{"stop_reason":"tool_use"},"usage":{"output_tokens":40}},"parent_tool_use_id":null}"#,
    r#"{"type":"stream_event","event":{"type":"message_stop"},"parent_tool_use_id":null}"#,
    r#"{"type":"rate_limit_event","rate_limit_info":{"status":"allowed","resetsAt":4102444800,"rateLimitType":"five_hour","utilization":0.42,"isUsingOverage":false},"uuid":"u","session_id":"s"}"#,
    r#"{"type":"user","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"t1","content":[{"type":"text","text":"0+1|hello"}]}]},"parent_tool_use_id":null,"session_id":"s"}"#,
    r#"{"type":"stream_event","event":{"type":"message_start","message":{"usage":{"input_tokens":2,"cache_read_input_tokens":21000,"output_tokens":1}}},"parent_tool_use_id":null}"#,
    r#"{"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"It says "}},"parent_tool_use_id":null}"#,
    r#"{"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"hello."}},"parent_tool_use_id":null}"#,
    r#"{"type":"assistant","message":{"content":[{"type":"text","text":"It says hello."}]},"parent_tool_use_id":null,"session_id":"s"}"#,
    r#"{"type":"stream_event","event":{"type":"message_delta","delta":{"stop_reason":"end_turn"},"usage":{"output_tokens":5}},"parent_tool_use_id":null}"#,
    r#"{"type":"stream_event","event":{"type":"message_stop"},"parent_tool_use_id":null}"#,
    r#"{"type":"result","subtype":"success","is_error":false,"result":"It says hello.","usage":{"input_tokens":5,"output_tokens":45},"total_cost_usd":0.1,"session_id":"s"}"#,
];

#[test]
fn a_turn_with_a_tool_call() {
    let (mut s, mut rx) = stream(true);
    let mut end = None;
    for line in TURN {
        if let Some(o) = s.line(line).unwrap() {
            end = Some(o);
        }
    }
    assert_eq!(
        end,
        Some(Outcome {
            ok: true,
            text: "It says hello.".into(),
            refused: false,
            errors: String::new(),
            idle: false,
        })
    );
    let events = drain(&mut rx);
    let entries: Vec<_> = events
        .iter()
        .filter(|e| matches!(e, Event::Entry { .. }))
        .cloned()
        .collect();
    assert_eq!(
        entries,
        vec![
            Event::Entry {
                kind: Kind::Tool,
                text: r#"recall {"id":0,"n":2}"#.into()
            },
            Event::Entry {
                kind: Kind::Echo,
                text: "0+1|hello".into()
            },
            Event::Entry {
                kind: Kind::Agent,
                text: "It says hello.".into()
            },
        ]
    );
    let texts: String = events
        .iter()
        .filter_map(|e| {
            if let Event::Text(t) = e {
                Some(t.as_str())
            } else {
                None
            }
        })
        .collect();
    assert_eq!(
        texts, "It says hello.",
        "streamed once, not again from the finished message"
    );
    assert!(events.contains(&Event::Thought("Let me look.".into())));
    let usages: Vec<_> = events
        .iter()
        .filter_map(|e| {
            if let Event::Usage(u) = e {
                Some(*u)
            } else {
                None
            }
        })
        .collect();
    assert_eq!(
        usages,
        vec![
            Usage {
                input: 3,
                cache_write: 1000,
                cache_read: 20000,
                output: 40,
                web_searches: 0,
                cache_write_long: 0,
            },
            Usage {
                input: 2,
                cache_write: 0,
                cache_read: 21000,
                output: 5,
                web_searches: 0,
                cache_write_long: 0,
            }
        ]
    );
    assert!(events.iter().any(|e| matches!(e, Event::Window { name, used, resets_in: Some(_) } if name == "five_hour" && (*used - 0.42).abs() < 1e-6)));
    assert!(s.began);
}

#[test]
fn unstreamed_messages_still_show_and_subagents_are_skipped() {
    let (mut s, mut rx) = stream(false);
    s.line(r#"{"type":"assistant","message":{"content":[{"type":"text","text":"inner"}]},"parent_tool_use_id":"t9"}"#).unwrap();
    s.line(r#"{"type":"assistant","message":{"content":[{"type":"text","text":"Hi"}]},"parent_tool_use_id":null}"#).unwrap();
    let out = s.line(r#"{"type":"result","subtype":"success","is_error":false,"result":"Hi","usage":{"input_tokens":9,"output_tokens":1}}"#).unwrap();
    assert_eq!(out.map(|o| o.text), Some("Hi".into()));
    let events = drain(&mut rx);
    assert_eq!(
        events,
        vec![
            Event::Text("Hi".into()),
            Event::Entry {
                kind: Kind::Agent,
                text: "Hi".into()
            },
            Event::Usage(Usage {
                input: 9,
                output: 1,
                ..Usage::default()
            }),
        ]
    );
}

#[test]
fn failures_are_sorted() {
    let (mut s, mut rx) = stream(false);
    s.line(r#"{"type":"assistant","message":{"content":[{"type":"text","text":"Invalid API key \u00b7 Please run /login"}]},"error":"authentication_failed","parent_tool_use_id":null}"#).unwrap();
    let out = s.line(r#"{"type":"result","subtype":"success","is_error":true,"result":"Invalid API key \u00b7 Please run /login"}"#).unwrap().unwrap();
    assert!(!out.ok);
    assert_eq!(out.text, "", "an error result is no reply");
    assert_eq!(s.stop(&out.errors, &turn()), Stop::Auth);
    assert!(!s.began, "an API error does not show the session works");
    assert!(
        drain(&mut rx).is_empty(),
        "an API error is never logged as a reply"
    );

    let (mut s, _rx) = stream(false);
    s.line(r#"{"type":"rate_limit_event","rate_limit_info":{"status":"rejected","resetsAt":4102444800,"rateLimitType":"five_hour"}}"#).unwrap();
    let out = s.line(r#"{"type":"result","subtype":"success","is_error":true,"result":"Claude AI usage limit reached|4102444800"}"#).unwrap().unwrap();
    assert_eq!(s.stop(&out.errors, &turn()), Stop::Limit);

    let (mut s, _rx) = stream(false);
    let out = s.line(r#"{"type":"result","subtype":"error_during_execution","is_error":true,"errors":["API Error: 529 overloaded"]}"#).unwrap().unwrap();
    assert_eq!(out.errors, "API Error: 529 overloaded");
    assert_eq!(s.stop(&out.errors, &turn()), Stop::Down);

    let (mut s, _rx) = stream(false);
    let out = s
        .line(r#"{"type":"result","subtype":"error_max_turns","is_error":true}"#)
        .unwrap()
        .unwrap();
    assert_eq!(out.errors, "Claude Code ended the turn: error_max_turns.");

    let (mut s, _rx) = stream(false);
    s.line(r#"{"type":"assistant","message":{"content":[{"type":"text","text":"API Error: 400 prompt is too long"}]},"error":"invalid_request","parent_tool_use_id":null}"#).unwrap();
    let out = s.line(r#"{"type":"result","subtype":"success","is_error":true,"result":"API Error: 400 prompt is too long"}"#).unwrap().unwrap();
    assert_eq!(s.stop(&out.errors, &turn()), Stop::Fail, "a turn shows it");
    assert_eq!(
        s.stop(&out.errors, &background_call()),
        Stop::Down,
        "a background call is only delayed"
    );
}

#[test]
fn the_models_words_never_sort_a_failure() {
    let (mut s, _rx) = stream(false);
    let said = "Your refresh_token expired: run /login, then claude auth login. Not logged in?";
    s.line(&format!(r#"{{"type":"stream_event","event":{{"type":"content_block_delta","index":0,"delta":{{"type":"text_delta","text":"{said}"}}}},"parent_tool_use_id":null}}"#)).unwrap();
    s.line(&format!(r#"{{"type":"assistant","message":{{"content":[{{"type":"text","text":"{said}"}}]}},"parent_tool_use_id":null}}"#)).unwrap();
    let out = s.line(r#"{"type":"result","subtype":"error_during_execution","is_error":true,"errors":["API Error: 500 Internal server error"]}"#).unwrap().unwrap();
    assert!(!out.errors.contains("/login"), "{}", out.errors);
    assert_eq!(s.stop(&out.errors, &turn()), Stop::Down);

    let (mut s, _rx) = stream(false);
    s.line(&format!(r#"{{"type":"assistant","message":{{"content":[{{"type":"text","text":"{said}"}}]}},"parent_tool_use_id":null}}"#)).unwrap();
    let out = s
        .line(&format!(
            r#"{{"type":"result","subtype":"success","is_error":false,"result":"{said}"}}"#
        ))
        .unwrap()
        .unwrap();
    assert!(out.ok);
    assert_eq!(out.text, said);
    assert_eq!(out.errors, "", "a reply is no error");
}

#[test]
fn our_tools_must_connect() {
    let (mut s, _rx) = stream(true);
    let err = s.line(r#"{"type":"system","subtype":"init","mcp_servers":[{"name":"a1pa","status":"failed"}]}"#).unwrap_err();
    assert!(err.contains("failed"));
    assert!(s.line("not json").is_err());
}

#[test]
fn a_refusal_is_told() {
    let (mut s, _rx) = stream(false);
    s.line(r#"{"type":"stream_event","event":{"type":"message_delta","delta":{"stop_reason":"refusal"}},"parent_tool_use_id":null}"#).unwrap();
    let out = s
        .line(r#"{"type":"result","subtype":"success","is_error":false,"result":""}"#)
        .unwrap()
        .unwrap();
    assert!(out.refused);
}

#[test]
fn a_server_still_connecting_is_no_failure() {
    let (mut s, _rx) = stream(true);
    let init =
        r#"{"type":"system","subtype":"init","mcp_servers":[{"name":"a1pa","status":"pending"}]}"#;
    assert_eq!(s.line(init), Ok(None));
    let (mut s, _rx) = stream(true);
    assert!(
        s.line(r#"{"type":"system","subtype":"init","mcp_servers":[]}"#)
            .is_err()
    );
}

/// The windows a call told.
fn told(rx: &mut mpsc::UnboundedReceiver<Event>) -> Vec<(String, f32, Option<u64>)> {
    drain(rx)
        .into_iter()
        .filter_map(|e| match e {
            Event::Window {
                name,
                used,
                resets_in,
            } => Some((name, used, resets_in)),
            _ => None,
        })
        .collect()
}

#[test]
fn a_rejected_window_is_used_up_until_its_reset() {
    // As Claude Code writes it when a plan window refuses: no utilization with it.
    let (mut s, mut rx) = stream(false);
    s.line(r#"{"type":"rate_limit_event","rate_limit_info":{"status":"rejected","resetsAt":4102444800,"rateLimitType":"five_hour"}}"#).unwrap();
    let out = s.line(r#"{"type":"result","subtype":"success","is_error":true,"result":"Claude AI usage limit reached|4102444800"}"#).unwrap().unwrap();
    assert_eq!(s.stop(&out.errors, &turn()), Stop::Limit);
    let windows = told(&mut rx);
    assert!(
        matches!(&windows[..], [(name, used, Some(r))] if name == "five_hour" && *used == 1.0 && *r > 0),
        "one window, used up, its reset from the event, not again from the message: {windows:?}"
    );

    // Only the message says when the limit lifts (two hours from now: a reset further than a
    // week away is taken for a misread one).
    let (mut s, mut rx) = stream(false);
    let reset = crate::limits::now() + 7_200;
    let result = format!(
        r#"{{"type":"result","subtype":"success","is_error":true,"result":"Claude AI usage limit reached|{reset}"}}"#
    );
    let out = s.line(&result).unwrap().unwrap();
    assert_eq!(s.stop(&out.errors, &turn()), Stop::Limit);
    let windows = told(&mut rx);
    assert!(
        matches!(&windows[..], [(name, used, Some(r))] if name == LIMIT && *used == 1.0 && (7_190..=7_200).contains(r)),
        "{windows:?}"
    );

    // The reset in words, as Claude Code 2.1 says it: the queue waits until then. Tomorrow's
    // weekday, so that the reset is a day or so ahead whatever the day the test runs. Without
    // the zone Claude Code names beside it, the machine's own: here it is read against the
    // machine's zone, which differs from one machine to the next (reset.rs reads named zones
    // against a zone of its own).
    let (mut s, mut rx) = stream(false);
    let day = (chrono::Local::now() + chrono::Duration::days(1)).weekday();
    let words = format!("You've hit your weekly limit \\u00b7 resets {day} 9am");
    s.line(&format!(r#"{{"type":"assistant","message":{{"model":"<synthetic>","content":[{{"type":"text","text":"{words}"}}]}},"error":"rate_limit","parent_tool_use_id":null}}"#)).unwrap();
    let out = s
        .line(&format!(
            r#"{{"type":"result","subtype":"success","is_error":true,"result":"{words}"}}"#
        ))
        .unwrap()
        .unwrap();
    assert!(!out.ok);
    assert_eq!(s.stop(&out.errors, &turn()), Stop::Limit);
    let windows = told(&mut rx);
    assert!(
        matches!(&windows[..], [(name, used, Some(r))] if name == LIMIT && *used == 1.0 && *r <= 7 * 86_400),
        "{windows:?}"
    );

    // A refusal its event does not name.
    let (mut s, mut rx) = stream(false);
    s.line(r#"{"type":"rate_limit_event","rate_limit_info":{"status":"rejected","resetsAt":4102444800}}"#).unwrap();
    let windows = told(&mut rx);
    assert!(
        matches!(&windows[..], [(name, used, Some(_))] if name == LIMIT && *used == 1.0),
        "{windows:?}"
    );
}

/// Whatever error Claude Code tags it with, a plan's limit lifts on its own: never signed out.
#[test]
fn a_limit_tagged_as_billing_still_waits() {
    let (mut s, _rx) = stream(false);
    s.line(r#"{"type":"assistant","message":{"content":[{"type":"text","text":"You're out of extra usage, resets 3am"}]},"error":"billing_error","parent_tool_use_id":null}"#).unwrap();
    let out = s.line(r#"{"type":"result","subtype":"success","is_error":true,"result":"You're out of extra usage, resets 3am"}"#).unwrap().unwrap();
    assert_eq!(s.stop(&out.errors, &turn()), Stop::Limit);
}

/// A model at capacity is an outage, asked again: never a failed turn.
#[test]
fn capacity_is_asked_again() {
    let (mut s, _rx) = stream(false);
    s.line(r#"{"type":"assistant","message":{"content":[{"type":"text","text":"API Error: Repeated 529 Overloaded errors"}]},"error":"overloaded","parent_tool_use_id":null}"#).unwrap();
    let out = s.line(r#"{"type":"result","subtype":"success","is_error":true,"result":"API Error: Repeated 529 Overloaded errors"}"#).unwrap().unwrap();
    assert_eq!(s.stop(&out.errors, &turn()), Stop::Down);
}

#[test]
fn billing_needs_the_user() {
    let (mut s, _rx) = stream(false);
    s.line(r#"{"type":"assistant","message":{"content":[{"type":"text","text":"Credit balance is too low"}]},"error":"billing_error","parent_tool_use_id":null}"#).unwrap();
    let out = s.line(r#"{"type":"result","subtype":"success","is_error":true,"result":"Credit balance is too low"}"#).unwrap().unwrap();
    assert_eq!(
        s.stop(&out.errors, &turn()),
        Stop::Credit,
        "no window resets it, signing in again changes nothing: only its owner can act"
    );
}

#[test]
fn an_answered_turn_leaves_nothing_to_the_next() {
    let (mut s, _rx) = stream(false);
    s.line(r#"{"type":"rate_limit_event","rate_limit_info":{"status":"rejected","rateLimitType":"five_hour"}}"#).unwrap();
    let first = s
        .line(r#"{"type":"result","subtype":"success","is_error":false,"result":"Fine."}"#)
        .unwrap()
        .unwrap();
    assert!(first.ok);
    let next = s.line(r#"{"type":"result","subtype":"error_during_execution","is_error":true,"errors":["API Error: 500"]}"#).unwrap().unwrap();
    assert_eq!(
        s.stop(&next.errors, &turn()),
        Stop::Down,
        "the first turn's window is not this failure's"
    );
}

#[test]
fn a_window_marked_rejected_is_full_only_when_the_event_refuses() {
    // Requests still go (another window lets them): the window keeps its utilization.
    let (mut s, mut rx) = stream(false);
    s.line(r#"{"type":"rate_limit_event","rate_limit_info":{"status":"allowed_warning","rateLimitType":"five_hour","utilization":0.91,"resetsAt":4102444800,"unifiedWindows":{"seven_day_opus":{"status":"rejected","utilization":0.97,"resetsAt":4102444800}}}}"#).unwrap();
    let windows = told(&mut rx);
    let opus = windows.iter().find(|(name, _, _)| name == "seven_day_opus");
    assert!(
        matches!(opus, Some((_, used, _)) if (*used - 0.97).abs() < 1e-6),
        "{windows:?}"
    );
    // The event refuses: the window it marks is used up.
    let (mut s, mut rx) = stream(false);
    s.line(r#"{"type":"rate_limit_event","rate_limit_info":{"status":"rejected","rateLimitType":"seven_day_opus","resetsAt":4102444800,"unifiedWindows":{"seven_day_opus":{"status":"rejected","utilization":0.97,"resetsAt":4102444800}}}}"#).unwrap();
    let windows = told(&mut rx);
    assert!(
        matches!(&windows[..], [(name, used, Some(_))] if name == "seven_day_opus" && *used == 1.0),
        "{windows:?}"
    );
}

#[test]
fn a_family_limit_in_words_names_its_family() {
    let (mut s, mut rx) = stream(false);
    let text = "You've hit your Opus limit, resets in 2h";
    s.line(&format!(r#"{{"type":"assistant","message":{{"model":"<synthetic>","content":[{{"type":"text","text":"{text}"}}]}},"error":"rate_limit","parent_tool_use_id":null}}"#)).unwrap();
    let out = s
        .line(&format!(
            r#"{{"type":"result","subtype":"success","is_error":true,"result":"{text}"}}"#
        ))
        .unwrap()
        .unwrap();
    assert_eq!(s.stop(&out.errors, &turn()), Stop::Limit);
    let windows = told(&mut rx);
    assert!(
        matches!(&windows[..], [(name, used, Some(_))] if name == "limit:opus" && *used == 1.0),
        "{windows:?}"
    );
}

/// The speed a turn ran at, as Claude Code's `result` tells it: on is fast; off says why, and
/// fast mode's own cooldown is its why; a result that says nothing tells nothing.
#[test]
fn the_speed_a_turn_ran_at_is_told() {
    let speed = |line: &str| -> Vec<Event> {
        let (mut s, mut rx) = stream(false);
        s.line(line).unwrap();
        drain(&mut rx)
            .into_iter()
            .filter(|e| matches!(e, Event::Speed { .. }))
            .collect()
    };
    let on = r#"{"type":"result","subtype":"success","is_error":false,"result":"Hi","fast_mode_state":"on"}"#;
    assert_eq!(
        speed(on),
        [Event::Speed {
            ran: Some("fast".into()),
            why: None
        }]
    );
    let off = r#"{"type":"result","subtype":"success","is_error":false,"result":"Hi","fast_mode_state":"off","fast_mode_disabled_reason":"extra_usage_disabled"}"#;
    assert_eq!(
        speed(off),
        [Event::Speed {
            ran: None,
            why: Some("extra_usage_disabled".into())
        }]
    );
    let cooldown = r#"{"type":"result","subtype":"success","is_error":false,"result":"Hi","fast_mode_state":"cooldown"}"#;
    assert_eq!(
        speed(cooldown),
        [Event::Speed {
            ran: None,
            why: Some("cooldown".into())
        }]
    );
    let silent = r#"{"type":"result","subtype":"success","is_error":false,"result":"Hi"}"#;
    assert!(speed(silent).is_empty());
    // Credits ran out during the turn: sent again at the normal speed, the state still `on`.
    let (mut s, mut rx) = stream(false);
    s.line(r#"{"type":"system","subtype":"notification","key":"fast-mode-overage-rejected","text":"Fast mode requires usage credits","priority":"immediate","uuid":"u","session_id":"s"}"#).unwrap();
    s.line(on).unwrap();
    let told: Vec<Event> = drain(&mut rx)
        .into_iter()
        .filter(|e| matches!(e, Event::Speed { .. }))
        .collect();
    assert_eq!(
        told,
        [Event::Speed {
            ran: None,
            why: Some("out_of_credits".into())
        }]
    );
}

/// Claude Code at the output limit: all it wrote stands, said as such for a turn (never a
/// refusal); a background call stops as it did.
#[test]
fn the_output_limit_is_a_cut_for_a_turn() {
    for (ask, want) in [(turn(), Stop::Cut), (background_call(), Stop::Fail)] {
        let (mut s, _rx) = stream(false);
        s.line(r#"{"type":"assistant","message":{"content":[{"type":"text","text":"API Error: Claude's response exceeded the 32000 output token maximum."}]},"error":"max_output_tokens","parent_tool_use_id":null}"#).unwrap();
        let out = s.line(r#"{"type":"result","subtype":"success","is_error":true,"result":"API Error: Claude's response exceeded the 32000 output token maximum."}"#).unwrap().unwrap();
        assert_eq!(s.stop(&out.errors, &ask), want);
    }
}
