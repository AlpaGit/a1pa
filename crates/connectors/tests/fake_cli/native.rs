//! The fakes of a turn: Claude Code on a saved session of its own (a new
//! one under the id given, or one resumed), and Codex's app server on a kept thread. A Claude
//! session is where Claude Code keeps one, `projects/<project>/<id>.jsonl` in the account's
//! folder (`<project>`: the working folder, each character but letters and digits a `-`),
//! holding what it was sent, one message a line; a Codex thread, a file in its `threads` folder.

use std::io::BufRead;
use std::path::Path;

use serde_json::{Value, json};

use super::{after, claude_reply, out};

/// Claude Code on its own session: never fresh (`--no-session-persistence`), never our system
/// prompt; the user's instructions after its own, if any.
pub fn claude(args: &[String], dir: &Path) -> i32 {
    if args
        .iter()
        .any(|a| a == "--no-session-persistence" || a == "--system-prompt-file")
    {
        return 4;
    }
    let sessions = dir.join("projects").join(project());
    let _ = std::fs::create_dir_all(&sessions);
    let id = match (after(args, "--resume"), after(args, "--session-id")) {
        (Some(id), None) => {
            // A later version's words for the same: the session is not there.
            if id.starts_with("reworded") {
                eprintln!("Error: session {id} could not be loaded");
                return 1;
            }
            if !sessions.join(format!("{id}.jsonl")).exists() {
                println!("No conversation found with session ID: {id}");
                return 1;
            }
            id.to_string()
        }
        (None, Some(id)) => {
            let _ = std::fs::write(sessions.join(format!("{id}.jsonl")), "");
            id.to_string()
        }
        // A copy of a session under a new id, as Claude Code takes it with `--fork-session`.
        (Some(from), Some(id)) if args.iter().any(|a| a == "--fork-session") => {
            let Ok(held) = std::fs::read_to_string(sessions.join(format!("{from}.jsonl"))) else {
                println!("No conversation found with session ID: {from}");
                return 1;
            };
            let _ = std::fs::write(sessions.join(format!("{id}.jsonl")), held);
            id.to_string()
        }
        _ => return 5,
    };
    let appended =
        after(args, "--append-system-prompt-file").and_then(|p| std::fs::read_to_string(p).ok());
    let _ = std::fs::write(
        dir.join("native.json"),
        json!({"args": args, "appended": appended}).to_string(),
    );
    out(
        json!({"type": "system", "subtype": "init", "session_id": id, "mcp_servers": [{"name": "a1pa", "status": "connected"}]}),
    );
    for line in std::io::stdin().lock().lines() {
        let Ok(line) = line else { break };
        let msg: Value = serde_json::from_str(&line).unwrap_or_default();
        // A whole text is a command the user sent, as Claude Code's documentation sends one.
        let text = match msg["message"]["content"].as_str() {
            Some(typed) => format!("as typed: {typed}"),
            None => msg["message"]["content"][0]["text"]
                .as_str()
                .unwrap_or_default()
                .to_string(),
        };
        let path = sessions.join(format!("{id}.jsonl"));
        let mut held = std::fs::read_to_string(&path).unwrap_or_default();
        held.push_str(&text);
        held.push('\n');
        let _ = std::fs::write(&path, held);
        let answer = format!("native reply to {text}");
        claude_reply(&answer);
        out(json!({"type": "result", "subtype": "success", "is_error": false, "result": answer}));
    }
    0
}

/// The working folder as Claude Code names its project folder.
fn project() -> String {
    let cwd = std::env::current_dir().unwrap_or_default();
    cwd.to_string_lossy()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect()
}

/// Codex's app server, opening a thread of the conversation's own: a new one kept by Codex
/// (`ephemeral: false`), with Codex's own prompt (no `model_instructions_file`) and the user's
/// instructions as the thread's; or one resumed by its id alone, its turns with it. None: not
/// a native thread's request, for the other fakes.
pub fn codex(args: &[String], dir: &Path, msg: &Value) -> Option<Value> {
    let id = msg["id"].clone();
    let params = &msg["params"];
    let ours = args
        .iter()
        .any(|a| a.starts_with("model_instructions_file="));
    let threads = dir.join("threads");
    let _ = std::fs::create_dir_all(&threads);
    match msg["method"].as_str()? {
        "thread/start" if params["ephemeral"] == false => {
            if ours {
                return Some(json!({"id": id, "error": {"code": -32600, "message": "ours"}}));
            }
            let _ = std::fs::write(threads.join("th-1"), "");
            let _ = std::fs::write(dir.join("native-thread.json"), params.to_string());
            Some(json!({"id": id, "result": {"thread": {"id": "th-1"}}}))
        }
        "thread/resume" if params.get("path").is_none() => {
            let thread = params["threadId"].as_str().unwrap_or_default();
            let _ = std::fs::write(dir.join("native-resume.json"), params.to_string());
            if ours || !threads.join(thread).exists() {
                return Some(
                    json!({"id": id, "error": {"code": -32600, "message": format!("no rollout found for thread id {thread}")}}),
                );
            }
            let turns = json!([{"id": "turn-old", "status": "completed", "items": []}]);
            Some(json!({"id": id, "result": {"thread": {"id": thread, "turns": turns}}}))
        }
        "thread/fork" => {
            let thread = params["threadId"].as_str().unwrap_or_default();
            let _ = std::fs::write(dir.join("native-fork.json"), params.to_string());
            if !threads.join(thread).exists() {
                return Some(
                    json!({"id": id, "error": {"code": -32600, "message": format!("no rollout found for thread id {thread}")}}),
                );
            }
            let _ = std::fs::write(threads.join("th-2"), "");
            Some(json!({"id": id, "result": {"thread": {"id": "th-2"}}}))
        }
        _ => None,
    }
}
