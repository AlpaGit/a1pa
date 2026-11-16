use alpaa_core::{Kind, Subagent};
use serde_json::json;

use crate::cli::claude_stream::ClaudeStream;

/// A session where the turn starts two subagents, in the shape Claude Code 2.1.322 writes them
/// (`forwardSubagentText`): each one's words, tool calls and results under its call, its thoughts
/// never kept. The first runs in the foreground and starts a subagent of its own, which ends with
/// its call's result; the second is launched in the background (its call answered
/// `async_launched` before its task says so), hands its report through `SubagentHandback` and ends
/// with its task's notification. A message under a call never told has no thread.
const SESSION: &[&str] = &[
    r#"{"type":"assistant","message":{"content":[{"type":"tool_use","id":"a1","name":"Agent","input":{"description":"Find the parser","subagent_type":"Explore","prompt":"Where is the parser?"}}]},"parent_tool_use_id":null}"#,
    r#"{"type":"system","subtype":"task_started","task_id":"t1","tool_use_id":"a1","description":"Find the parser","subagent_type":"Explore","task_type":"local_agent","awaited":true}"#,
    r#"{"type":"assistant","message":{"content":[{"type":"thinking","thinking":"hmm"},{"type":"tool_use","id":"g1","name":"Grep","input":{"pattern":"fn parse"}}]},"parent_tool_use_id":"a1"}"#,
    r#"{"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"g1","content":"src/parser.rs:12"}]},"parent_tool_use_id":"a1"}"#,
    r#"{"type":"assistant","message":{"content":[{"type":"tool_use","id":"n1","name":"Agent","input":{"description":"Read it","prompt":"Read src/parser.rs."}}]},"parent_tool_use_id":"a1"}"#,
    r#"{"type":"assistant","message":{"content":[{"type":"text","text":"Read."}]},"parent_tool_use_id":"n1"}"#,
    r#"{"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"n1","content":"Read."}]},"parent_tool_use_id":"a1"}"#,
    r#"{"type":"assistant","message":{"content":[{"type":"text","text":"It is in src/parser.rs."}]},"parent_tool_use_id":"a1"}"#,
    r#"{"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"a1","content":"It is in src/parser.rs."}]},"parent_tool_use_id":null}"#,
    r#"{"type":"assistant","message":{"content":[{"type":"tool_use","id":"a2","name":"Agent","input":{"description":"Run the tests","prompt":"Run cargo test."}}]},"parent_tool_use_id":null}"#,
    r#"{"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"a2","content":"Async agent launched successfully."}]},"parent_tool_use_id":null,"tool_use_result":{"status":"async_launched"}}"#,
    r#"{"type":"system","subtype":"background_tasks_changed","tasks":[{"task_id":"t2","task_type":"local_agent","description":"Run the tests"}]}"#,
    r#"{"type":"system","subtype":"task_started","task_id":"t2","tool_use_id":"a2","task_type":"local_agent","is_backgrounded":true}"#,
    r#"{"type":"assistant","message":{"content":[{"type":"tool_use","id":"h2","name":"SubagentHandback","input":{"message":"All 12 tests pass."}}]},"parent_tool_use_id":"a2"}"#,
    r#"{"type":"assistant","message":{"content":[{"type":"text","text":"never told"}]},"parent_tool_use_id":"zz"}"#,
    r#"{"type":"system","subtype":"task_notification","task_id":"t2","status":"completed","summary":"done"}"#,
];

fn entry(call: &str, kind: Kind, text: &str) -> Subagent {
    Subagent::Entry {
        call: call.into(),
        kind,
        text: text.into(),
    }
}

fn ended(call: &str, ok: bool) -> Subagent {
    Subagent::Ended {
        call: call.into(),
        ok,
    }
}

/// The stream hands each subagent's messages to its thread, never to the turn, and ends each one
/// once; a background subagent's work is tied to it, for the track to show rather than the
/// background work.
#[test]
fn subagents_are_followed_under_the_call_that_started_them() {
    let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
    let mut stream = ClaudeStream::new(false, crate::agent::wire::Live::new(tx));
    for line in &SESSION[..13] {
        stream.line(line).unwrap();
    }
    // Its work, told before its start, is tied to it once it started.
    let tied: Vec<Option<String>> = stream
        .jobs
        .take_changed()
        .unwrap_or_default()
        .into_iter()
        .map(|j| j.agent)
        .collect();
    assert_eq!(tied, [Some("a2".to_string())]);
    for line in &SESSION[13..] {
        stream.line(line).unwrap();
    }
    let nested = json!({"description": "Read it", "prompt": "Read src/parser.rs."});
    assert_eq!(
        stream.subagents.take(),
        vec![
            Subagent::Started {
                call: "a1".into(),
                what: "Find the parser".into(),
                kind: "Explore".into(),
                task: "Where is the parser?".into(),
                parent: None,
                background: false,
                cli: "Claude Code",
            },
            entry("a1", Kind::Tool, r#"Grep {"pattern":"fn parse"}"#),
            entry("a1", Kind::Echo, "src/parser.rs:12"),
            entry("a1", Kind::Tool, &format!("Agent {nested}")),
            Subagent::Started {
                call: "n1".into(),
                what: "Read it".into(),
                kind: String::new(),
                task: "Read src/parser.rs.".into(),
                parent: Some("a1".into()),
                background: false,
                cli: "Claude Code",
            },
            entry("n1", Kind::Agent, "Read."),
            entry("a1", Kind::Echo, "Read."),
            ended("n1", true),
            entry("a1", Kind::Agent, "It is in src/parser.rs."),
            ended("a1", true),
            Subagent::Started {
                call: "a2".into(),
                what: "Run the tests".into(),
                kind: String::new(),
                task: "Run cargo test.".into(),
                parent: None,
                background: true,
                cli: "Claude Code",
            },
            entry("a2", Kind::Agent, "All 12 tests pass."),
            ended("a2", true),
        ]
    );
    let end = stream
        .line(r#"{"type":"result","subtype":"success","is_error":false,"result":"Found it."}"#)
        .unwrap()
        .unwrap();
    assert_eq!(end.text, "Found it.");
}

/// A task done while its own subagent still runs ends with that subagent; a subagent given more
/// to do (`SendMessage`, another call's id) goes on in its thread, in the background (said too
/// when its task says so after a message of its own started it); a call
/// refused before its subagent ran is never told; the process gone, what still ran ends, once.
#[test]
fn subagents_wait_resume_and_end_with_their_process() {
    let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
    let mut stream = ClaudeStream::new(false, crate::agent::wire::Live::new(tx));
    let read = |stream: &mut ClaudeStream, lines: &[&str]| {
        for line in lines {
            stream.line(line).unwrap();
        }
        stream.subagents.take()
    };
    let calls = |told: Vec<Subagent>| -> Vec<String> {
        told.into_iter()
            .map(|t| match t {
                Subagent::Started { call, .. } => format!("start {call}"),
                Subagent::Background { call } => format!("background {call}"),
                Subagent::Resumed { call, task, .. } => format!("resumed {call}: {task}"),
                Subagent::Entry { call, text, .. } => format!("entry {call}: {text}"),
                Subagent::Ended { call, ok } => format!("ended {call} {ok}"),
                Subagent::Usage { call, .. } => format!("usage {call}"),
            })
            .collect()
    };
    let told = read(
        &mut stream,
        &[
            r#"{"type":"assistant","message":{"content":[{"type":"tool_use","id":"b1","name":"Agent","input":{"description":"Plan"}}]},"parent_tool_use_id":null}"#,
            r#"{"type":"system","subtype":"task_started","task_id":"t3","tool_use_id":"b1"}"#,
            r#"{"type":"system","subtype":"task_updated","task_id":"t3","patch":{"is_backgrounded":true}}"#,
            r#"{"type":"assistant","message":{"content":[{"type":"tool_use","id":"c1","name":"Agent","input":{"description":"Look"}}]},"parent_tool_use_id":"b1"}"#,
            r#"{"type":"system","subtype":"task_started","task_id":"t4","tool_use_id":"c1"}"#,
            r#"{"type":"system","subtype":"task_notification","task_id":"t3","status":"completed"}"#,
            r#"{"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"c1","content":"ok"}]},"parent_tool_use_id":"b1"}"#,
            r#"{"type":"assistant","message":{"content":[{"type":"tool_use","id":"e1","name":"Agent","input":{"description":"Early"}}]},"parent_tool_use_id":null}"#,
            r#"{"type":"assistant","message":{"content":[{"type":"text","text":"On it."}]},"parent_tool_use_id":"e1"}"#,
            r#"{"type":"system","subtype":"task_started","task_id":"t6","tool_use_id":"e1","is_backgrounded":true}"#,
            r#"{"type":"system","subtype":"task_notification","task_id":"t6","status":"completed"}"#,
        ],
    );
    assert_eq!(
        calls(told),
        [
            "start b1",
            "background b1",
            "entry b1: Agent {\"description\":\"Look\"}",
            "start c1",
            "entry b1: ok",
            "ended c1 true",
            "ended b1 true",
            "start e1",
            "entry e1: On it.",
            "background e1",
            "ended e1 true",
        ]
    );
    let told = read(
        &mut stream,
        &[
            r#"{"type":"assistant","message":{"content":[{"type":"tool_use","id":"s1","name":"SendMessage","input":{"to":"t3","message":"Also look at the tests."}}]},"parent_tool_use_id":null}"#,
            r#"{"type":"system","subtype":"task_started","task_id":"t3","tool_use_id":"s1","prompt":"Also look at the tests.","is_backgrounded":true}"#,
            r#"{"type":"assistant","message":{"content":[{"type":"text","text":"Tests read."}]},"parent_tool_use_id":"s1"}"#,
            r#"{"type":"system","subtype":"task_notification","task_id":"t3","status":"completed"}"#,
            r#"{"type":"assistant","message":{"content":[{"type":"tool_use","id":"d1","name":"Agent","input":{"description":"Refused"}}]},"parent_tool_use_id":null}"#,
            r#"{"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"d1","content":"The user declined.","is_error":true}]},"parent_tool_use_id":null}"#,
            r#"{"type":"assistant","message":{"content":[{"type":"tool_use","id":"a3","name":"Agent","input":{"description":"x"}}]},"parent_tool_use_id":null}"#,
            r#"{"type":"system","subtype":"task_started","task_id":"t5","tool_use_id":"a3"}"#,
        ],
    );
    assert_eq!(
        calls(told),
        [
            "resumed b1: Also look at the tests.",
            "entry b1: Tests read.",
            "ended b1 true",
            "start a3",
        ]
    );
    stream.subagents.cut();
    stream.subagents.cut();
    assert_eq!(stream.subagents.take(), vec![ended("a3", false)]);
}
