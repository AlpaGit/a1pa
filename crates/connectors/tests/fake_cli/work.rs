//! The fakes of a coding conversation: Claude Code with its own tools, asking through its
//! control protocol (`--permission-prompt-tool stdio`), and Codex's app server running a thread
//! and its turns. Each writes what it was started with into the account's dir (`work.json`,
//! `thread.json`, `turn.json`), for the tests to check, and plays a turn picked by its text.

use std::io::{Lines, StdinLock};
use std::path::Path;
use std::time::Duration;

use serde_json::{Value, json};

use super::{
    LOGIN_WORDS, SYSTEM, after, claude_reply, consume, model_limit, out, rate_limits, usage_limit,
};

/// The command the fakes ask leave to run, and what it prints.
pub const COMMAND: &str = "echo hi";
pub const PRINTED: &str = "hi";

pub(super) fn record(dir: &Path, name: &str, v: &Value) {
    let _ = std::fs::write(dir.join(name), v.to_string());
}

fn cwd() -> String {
    std::env::current_dir()
        .map(|d| d.display().to_string())
        .unwrap_or_default()
}

/// The next message on the input; None: it closed.
pub(super) fn next(lines: &mut Lines<StdinLock<'static>>) -> Option<Value> {
    loop {
        let line = lines.next()?.ok()?;
        if let Ok(v) = serde_json::from_str::<Value>(&line) {
            return Some(v);
        }
    }
}

/// Claude Code in a folder: its own tools, its prompts sent to the host on its input.
pub fn claude(args: &[String], dir: &Path) -> i32 {
    let prompt = after(args, "--system-prompt-file").and_then(|p| std::fs::read_to_string(p).ok());
    if prompt.as_deref() != Some(SYSTEM)
        || !args.iter().any(|a| a == "--no-session-persistence")
        || after(args, "--permission-prompt-tool") != Some("stdio")
    {
        return 4;
    }
    let claude_ai = std::env::var("ENABLE_CLAUDEAI_MCP_SERVERS").ok();
    let cache_5m = std::env::var("FORCE_PROMPT_CACHING_5M").ok();
    let capabilities = std::env::var("CLAUDE_CODE_MODEL_CAPABILITIES").ok();
    record(
        dir,
        "work.json",
        &json!({"args": args, "cwd": cwd(), "claude_ai": claude_ai, "cache_5m": cache_5m, "capabilities": capabilities}),
    );
    let mcp: Value = after(args, "--mcp-config")
        .and_then(|m| serde_json::from_str(m).ok())
        .unwrap_or_default();
    let connected = if mcp["mcpServers"]["a1pa"]["url"].is_string() {
        "connected"
    } else {
        "missing"
    };
    // Its own tools, ToolSearch among them: as Claude Code 2.1.321 does, every MCP tool is
    // deferred behind it (the model sees its name alone, no description) unless its server's
    // entry says `alwaysLoad`.
    let upfront = mcp["mcpServers"]["a1pa"]["alwaysLoad"] == true;
    let asked = after(args, "--permission-mode").unwrap_or("default");
    let bypass = asked == "bypassPermissions";
    // Root, as Claude Code refuses it full access: on stderr, before anything starts.
    if bypass && dir.join("root").exists() {
        eprintln!(
            "--dangerously-skip-permissions cannot be used with root/sudo privileges for security reasons"
        );
        return 1;
    }
    // A setting of the user's forbids full access, or Auto: Claude Code falls back to the
    // user's `defaultMode` (here `dontAsk`, as seen live).
    let mode = if (bypass && dir.join("no-bypass").exists())
        || (asked == "auto" && dir.join("no-auto").exists())
    {
        "dontAsk"
    } else {
        asked
    };
    record(dir, "first.json", &json!({"asked": asked, "took": mode}));
    out(
        json!({"type": "system", "subtype": "init", "permissionMode": mode, "apiKeySource": "none", "mcp_servers": [{"name": "a1pa", "status": connected}]}),
    );
    let mut lines = std::io::stdin().lines();
    let mut turn = 0;
    while let Some(msg) = next(&mut lines) {
        match msg["type"].as_str() {
            Some("control_request") => {
                out(
                    json!({"type": "control_response", "response": {"subtype": "success", "request_id": msg["request_id"], "response": {}}}),
                );
                continue;
            }
            Some("user") if turn == 0 => {
                // The call's first message, as it came: its blocks and their marks.
                record(dir, "message.json", &msg["message"]["content"]);
            }
            Some("user") => record(dir, "followup.json", &msg["message"]["content"]),
            _ => continue,
        }
        let text = msg["message"]["content"][0]["text"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        match text.as_str() {
            "steer while working" => {
                claude_reply("working");
                loop {
                    let Some(m) = next(&mut lines) else { return 9 };
                    if m["type"] == "control_request" && m["request"]["subtype"] == "interrupt" {
                        record(dir, "interrupted.json", &json!(true));
                        out(
                            json!({"type": "control_response", "response": {"subtype": "success", "request_id": m["request_id"], "response": {}}}),
                        );
                        out(
                            json!({"type": "result", "subtype": "error_during_execution", "is_error": true}),
                        );
                        break;
                    }
                }
                turn += 1;
                continue;
            }
            "approve" | "approve-hang" => {
                out(
                    json!({"type": "assistant", "message": {"content": [{"type": "tool_use", "id": "t1", "name": "Bash", "input": {"command": COMMAND}}]}, "parent_tool_use_id": null}),
                );
                out(
                    json!({"type": "control_request", "request_id": "perm-1", "request": {"subtype": "can_use_tool", "tool_name": "Bash", "input": {"command": COMMAND}, "tool_use_id": "t1", "decision_reason": "Bash needs approval", "permission_suggestions": []}}),
                );
                if text == "approve-hang" {
                    std::thread::sleep(Duration::from_secs(600));
                }
                let answer = loop {
                    let Some(m) = next(&mut lines) else { return 9 };
                    if m["type"] == "control_response" && m["response"]["request_id"] == "perm-1" {
                        break m["response"]["response"].clone();
                    }
                };
                let result = match answer["behavior"].as_str() {
                    Some("allow") if answer["updatedInput"]["command"] == COMMAND => {
                        json!({"type": "tool_result", "tool_use_id": "t1", "content": PRINTED})
                    }
                    Some("deny") => {
                        json!({"type": "tool_result", "tool_use_id": "t1", "is_error": true, "content": answer["message"]})
                    }
                    _ => return 8,
                };
                out(
                    json!({"type": "user", "message": {"content": [result]}, "parent_tool_use_id": null}),
                );
                // Declined by the user's message: the host interrupts the turn, which ends as
                // Claude Code ends an interrupted one, with no reply.
                let by_message = answer["message"]
                    .as_str()
                    .is_some_and(|m| m.contains("answered with a message"));
                if by_message {
                    loop {
                        let Some(m) = next(&mut lines) else { return 9 };
                        if m["type"] == "control_request" && m["request"]["subtype"] == "interrupt"
                        {
                            out(
                                json!({"type": "control_response", "response": {"subtype": "success", "request_id": m["request_id"], "response": {}}}),
                            );
                            break;
                        }
                    }
                    record(dir, "interrupted.json", &json!(true));
                    out(
                        json!({"type": "result", "subtype": "error_during_execution", "is_error": true}),
                    );
                    turn += 1;
                    continue;
                }
            }
            "question" => {
                // AskUserQuestion: its permission request, answered with the answers in its
                // input; the tool's result says them back.
                let input = json!({"questions": [{"question": "Which database?", "header": "Database", "multiSelect": false, "options": [{"label": "Postgres", "description": "A server"}, {"label": "SQLite (Recommended)", "description": "One file"}]}]});
                out(
                    json!({"type": "assistant", "message": {"content": [{"type": "tool_use", "id": "t9", "name": "AskUserQuestion", "input": input}]}, "parent_tool_use_id": null}),
                );
                out(
                    json!({"type": "control_request", "request_id": "perm-q", "request": {"subtype": "can_use_tool", "tool_name": "AskUserQuestion", "input": input, "tool_use_id": "t9"}}),
                );
                let answer = loop {
                    let Some(m) = next(&mut lines) else { return 9 };
                    if m["type"] == "control_response" && m["response"]["request_id"] == "perm-q" {
                        break m["response"]["response"].clone();
                    }
                };
                if answer["behavior"] != "allow" {
                    return 8;
                }
                let said = answer["updatedInput"]["answers"].to_string();
                out(
                    json!({"type": "user", "message": {"content": [{"type": "tool_result", "tool_use_id": "t9", "content": said}]}, "parent_tool_use_id": null}),
                );
            }
            "background late" | "background seen" | "background unsaid" => {
                // A command started in the background ends during the turn: after the model's
                // last request ("late"), before a request of the same turn ("seen"), or gone from
                // the set before the result, its notification after it ("unsaid").
                out(
                    json!({"type": "system", "subtype": "task_started", "task_id": "b1", "tool_use_id": "t3", "description": "npm test", "task_type": "local_bash", "is_backgrounded": true}),
                );
                out(
                    json!({"type": "system", "subtype": "background_tasks_changed", "tasks": [{"task_id": "b1", "task_type": "local_bash", "description": "npm test"}]}),
                );
                let notification = || {
                    out(
                        json!({"type": "system", "subtype": "task_notification", "task_id": "b1", "status": "completed", "summary": "Tests passed", "output_file": "C:/a1pa-none/b1.output"}),
                    );
                };
                let gone = || {
                    out(
                        json!({"type": "system", "subtype": "background_tasks_changed", "tasks": []}),
                    );
                };
                match text.as_str() {
                    "background seen" => {
                        notification();
                        gone();
                        claude_reply("started");
                    }
                    "background late" => {
                        claude_reply("started");
                        notification();
                        gone();
                    }
                    _ => {
                        gone();
                        claude_reply("started");
                    }
                }
                out(
                    json!({"type": "result", "subtype": "success", "is_error": false, "result": "started"}),
                );
                if text == "background unsaid" {
                    notification();
                }
                // The turn of its own Claude Code begins on what the model never read.
                if text != "background seen" {
                    out(
                        json!({"type": "stream_event", "event": {"type": "message_start", "message": {"usage": {"input_tokens": 1}}}, "parent_tool_use_id": null}),
                    );
                }
                while let Some(m) = next(&mut lines) {
                    if m["type"] != "control_request" {
                        continue;
                    }
                    let output = if m["request"]["subtype"] == "get_task_output" {
                        json!({"output": "all 3 tests passed\n", "truncated": false})
                    } else {
                        json!({})
                    };
                    out(
                        json!({"type": "control_response", "response": {"subtype": "success", "request_id": m["request_id"], "response": output}}),
                    );
                }
                return 0;
            }
            "background" | "background ends" => {
                // A command left running in the background (Claude Code 2.1.322's frames), the
                // turn answered while it runs.
                let ends = text == "background ends";
                let what = if ends { "npm test" } else { "npm run dev" };
                out(
                    json!({"type": "system", "subtype": "task_started", "task_id": "b1", "tool_use_id": "t3", "description": what, "task_type": "local_bash", "is_backgrounded": true}),
                );
                out(
                    json!({"type": "system", "subtype": "background_tasks_changed", "tasks": [{"task_id": "b1", "task_type": "local_bash", "description": what}, {"task_id": "h1", "task_type": "monitor_ws", "description": "housekeeping", "ambient": true}]}),
                );
                claude_reply("started");
                out(
                    json!({"type": "result", "subtype": "success", "is_error": false, "result": "started"}),
                );
                if ends {
                    std::thread::sleep(Duration::from_millis(200));
                    out(
                        json!({"type": "system", "subtype": "task_notification", "task_id": "b1", "status": "completed", "summary": "Tests passed", "output_file": "C:/tmp/b1.output"}),
                    );
                    out(
                        json!({"type": "system", "subtype": "background_tasks_changed", "tasks": []}),
                    );
                }
                // Held: what the host asks of its work, then a turn of its own once it ended.
                while let Some(m) = next(&mut lines) {
                    if m["type"] != "control_request" {
                        continue;
                    }
                    let id = &m["request_id"];
                    let request = &m["request"];
                    let ok = |response: Value| {
                        out(
                            json!({"type": "control_response", "response": {"subtype": "success", "request_id": id, "response": response}}),
                        );
                    };
                    match request["subtype"].as_str() {
                        Some("get_task_output") => {
                            ok(
                                json!({"output": "\u{1b}[32mall 3 tests passed\u{1b}[0m\nready on :3000\r\n", "total_bytes": 40, "truncated": false}),
                            );
                            if ends {
                                out(
                                    json!({"type": "stream_event", "event": {"type": "message_start", "message": {"usage": {"input_tokens": 1}}}, "parent_tool_use_id": null}),
                                );
                            }
                        }
                        Some("stop_task") => {
                            ok(json!({}));
                            out(
                                json!({"type": "system", "subtype": "task_notification", "task_id": "b1", "status": "stopped", "summary": "Stopped"}),
                            );
                            out(
                                json!({"type": "system", "subtype": "background_tasks_changed", "tasks": []}),
                            );
                            out(
                                json!({"type": "stream_event", "event": {"type": "message_start", "message": {"usage": {"input_tokens": 1}}}, "parent_tool_use_id": null}),
                            );
                        }
                        _ => ok(json!({})),
                    }
                }
                return 0;
            }
            "background agent" => {
                // A subagent launched in the background (Claude Code 2.1.322's frames), the turn
                // answered while it runs; held, its own messages come, then its notification.
                out(
                    json!({"type": "assistant", "message": {"content": [{"type": "tool_use", "id": "a1", "name": "Agent", "input": {"description": "Run the tests", "subagent_type": "general-purpose", "prompt": "Run cargo test."}}]}, "parent_tool_use_id": null}),
                );
                out(
                    json!({"type": "user", "message": {"content": [{"type": "tool_result", "tool_use_id": "a1", "content": "Async agent launched successfully."}]}, "parent_tool_use_id": null, "tool_use_result": {"status": "async_launched"}}),
                );
                out(
                    json!({"type": "system", "subtype": "task_started", "task_id": "t1", "tool_use_id": "a1", "description": "Run the tests", "task_type": "local_agent", "is_backgrounded": true}),
                );
                out(
                    json!({"type": "system", "subtype": "background_tasks_changed", "tasks": [{"task_id": "t1", "task_type": "local_agent", "description": "Run the tests"}]}),
                );
                claude_reply("started");
                out(
                    json!({"type": "result", "subtype": "success", "is_error": false, "result": "started"}),
                );
                for m in [
                    json!({"type": "assistant", "message": {"content": [{"type": "text", "text": "Running cargo test."}, {"type": "tool_use", "id": "b1", "name": "Bash", "input": {"command": "cargo test"}}]}, "parent_tool_use_id": "a1"}),
                    json!({"type": "user", "message": {"content": [{"type": "tool_result", "tool_use_id": "b1", "content": "test result: ok"}]}, "parent_tool_use_id": "a1"}),
                    json!({"type": "assistant", "message": {"content": [{"type": "text", "text": "All tests pass."}]}, "parent_tool_use_id": "a1"}),
                    json!({"type": "system", "subtype": "task_notification", "task_id": "t1", "status": "completed", "summary": "All tests pass"}),
                    json!({"type": "system", "subtype": "background_tasks_changed", "tasks": []}),
                ] {
                    out(m);
                }
                while let Some(m) = next(&mut lines) {
                    if m["type"] != "control_request" {
                        continue;
                    }
                    if m["request"]["subtype"] == "interrupt" {
                        record(dir, "interrupted.json", &m);
                    }
                    out(
                        json!({"type": "control_response", "response": {"subtype": "success", "request_id": m["request_id"], "response": {"output": "", "truncated": false}}}),
                    );
                }
                return 0;
            }
            "background monitor" => return super::monitor::run(dir, &mut lines),
            "background two" => {
                // Two commands left running; the tests end first (the set that no longer has them
                // before their notification), then Claude Code begins a turn of its own, which
                // must be interrupted while the dev server runs on.
                let set = |ids: &[(&str, &str)]| {
                    let tasks: Vec<Value> = ids
                        .iter()
                        .map(|(id, what)| json!({"task_id": id, "task_type": "local_bash", "description": what}))
                        .collect();
                    out(
                        json!({"type": "system", "subtype": "background_tasks_changed", "tasks": tasks}),
                    );
                };
                let mut live = vec![("b1", "npm run dev"), ("b2", "cargo test")];
                set(&live);
                claude_reply("started");
                out(
                    json!({"type": "result", "subtype": "success", "is_error": false, "result": "started"}),
                );
                std::thread::sleep(Duration::from_millis(100));
                live.retain(|(id, _)| *id != "b2");
                set(&live);
                out(
                    json!({"type": "system", "subtype": "task_notification", "task_id": "b2", "status": "completed", "summary": "Tests passed", "output_file": "C:/a1pa-none/b2.output"}),
                );
                out(
                    json!({"type": "stream_event", "event": {"type": "message_start", "message": {"usage": {"input_tokens": 1}}}, "parent_tool_use_id": null}),
                );
                while let Some(m) = next(&mut lines) {
                    if m["type"] != "control_request" {
                        continue;
                    }
                    let id = &m["request_id"];
                    let request = &m["request"];
                    out(
                        json!({"type": "control_response", "response": {"subtype": "success", "request_id": id, "response": if request["subtype"] == "get_task_output" { json!({"output": "test result: ok. 3 passed", "truncated": false}) } else { json!({}) }}}),
                    );
                    match request["subtype"].as_str() {
                        Some("interrupt") => {
                            out(
                                json!({"type": "result", "subtype": "error_during_execution", "is_error": true}),
                            );
                            live.push(("b3", "after the interrupt"));
                            set(&live);
                        }
                        Some("stop_task") => {
                            let task = request["task_id"].as_str().unwrap_or_default();
                            live.retain(|(id, _)| *id != task);
                            out(
                                json!({"type": "system", "subtype": "task_notification", "task_id": task, "status": "stopped"}),
                            );
                            set(&live);
                        }
                        _ => {}
                    }
                }
                return 0;
            }
            "withdraw" => {
                out(
                    json!({"type": "control_request", "request_id": "perm-2", "request": {"subtype": "can_use_tool", "tool_name": "Edit", "input": {"file_path": "a.rs"}, "tool_use_id": "t2"}}),
                );
                std::thread::sleep(Duration::from_millis(300));
                out(json!({"type": "control_cancel_request", "request_id": "perm-2"}));
            }
            "remove" | "ruled" => {
                // A recursive delete: Claude Code's own removal check, or an ask rule of the
                // user's.
                let rule = if text == "ruled" {
                    json!({"source": "userSettings", "tool_name": "Bash", "rule_content": "rm:*"})
                } else {
                    Value::Null
                };
                out(
                    json!({"type": "control_request", "request_id": "perm-rm", "request": {"subtype": "can_use_tool", "tool_name": "Bash", "input": {"command": "rm -rf junk"}, "tool_use_id": "t5", "decision_reason": "Dangerous rm operation detected: rm -rf junk", "matched_ask_rule": rule}}),
                );
                let answer = loop {
                    let Some(m) = next(&mut lines) else { return 9 };
                    if m["type"] == "control_response" && m["response"]["request_id"] == "perm-rm" {
                        break m["response"]["response"].clone();
                    }
                };
                if answer["behavior"] != "allow" {
                    return 8;
                }
            }
            "two" => {
                // Two prompts at once, the second delivered twice then taken back: the first
                // one's answer must still come.
                let edit = json!({"type": "control_request", "request_id": "perm-b", "request": {"subtype": "can_use_tool", "tool_name": "Edit", "input": {"file_path": "a.rs"}, "tool_use_id": "t7"}});
                out(
                    json!({"type": "control_request", "request_id": "perm-a", "request": {"subtype": "can_use_tool", "tool_name": "Bash", "input": {"command": COMMAND}, "tool_use_id": "t4"}}),
                );
                out(edit.clone());
                out(edit);
                std::thread::sleep(Duration::from_millis(100));
                out(json!({"type": "control_cancel_request", "request_id": "perm-b"}));
                loop {
                    let Some(m) = next(&mut lines) else { return 9 };
                    if m["type"] == "control_response" && m["response"]["request_id"] == "perm-a" {
                        break;
                    }
                }
            }
            "a1pa tools" => {
                // What the model was handed of a1pa's tools, as the init lists them.
                turn += 1;
                let answer = match upfront {
                    true => "mcp__a1pa__goal loaded",
                    false => "mcp__a1pa__goal deferred",
                };
                claude_reply(answer);
                out(
                    json!({"type": "result", "subtype": "success", "is_error": false, "result": answer}),
                );
                continue;
            }
            _ => {}
        }
        turn += 1;
        let answer = format!("reply {turn}");
        claude_reply(&answer);
        out(json!({"type": "result", "subtype": "success", "is_error": false, "result": answer}));
    }
    0
}

/// Whether Codex's app server was started for a coding call as it should be: our prompt, the
/// account's own setup, no memory of its own.
fn coding(args: &[String]) -> bool {
    let file = args
        .windows(2)
        .filter(|w| w[0] == "-c")
        .find_map(|w| w[1].strip_prefix("model_instructions_file="))
        .and_then(|v| serde_json::from_str::<String>(v).ok());
    file.and_then(|f| std::fs::read_to_string(f).ok())
        .as_deref()
        == Some(SYSTEM)
        && args
            .windows(2)
            .any(|w| w[0] == "--disable" && w[1] == "memories")
        && !args.iter().any(|a| a == "--ignore-user-config")
}

/// The thread the last turn started on, when another than `th-1` (a fork's copy): the turn's
/// notes name it.
static THREAD: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

fn note(method: &str, mut params: Value) {
    if params["threadId"] == "th-1"
        && let Some(thread) = THREAD.lock().ok().and_then(|t| t.clone())
    {
        params["threadId"] = json!(thread);
    }
    out(json!({"method": method, "params": params}));
}

/// A reply streamed, then the turn's end.
fn codex_reply(turn: &str, text: &str) {
    let (head, tail) = text.split_at(text.len() / 2);
    for delta in [head, tail] {
        note(
            "item/agentMessage/delta",
            json!({"threadId": "th-1", "turnId": turn, "itemId": "msg-1", "delta": delta}),
        );
    }
    note(
        "item/completed",
        json!({"threadId": "th-1", "turnId": turn, "item": {"id": "msg-1", "type": "agentMessage", "text": text}}),
    );
    let usage = json!({"inputTokens": 120, "cachedInputTokens": 100, "outputTokens": 7, "reasoningOutputTokens": 0, "totalTokens": 127});
    note(
        "thread/tokenUsage/updated",
        json!({"threadId": "th-1", "turnId": turn, "tokenUsage": {"last": usage, "total": usage}}),
    );
    note(
        "turn/completed",
        json!({"threadId": "th-1", "turn": {"id": turn, "status": "completed", "items": []}}),
    );
}

/// Codex's app server: `initialize`, the plan windows (a read at rest), and for a coding call a
/// thread, its turns, their approvals and steers.
pub fn app_server(args: &[String], dir: &Path) -> i32 {
    let mut lines = std::io::stdin().lines();
    let mut turns = 0;
    // The plan windows cannot be read (a turn asked so): the limit's own words tell its reset.
    let mut unread = false;
    while let Some(msg) = next(&mut lines) {
        let id = msg["id"].clone();
        if let Some(answer) = super::native::codex(args, dir, &msg) {
            out(answer);
            continue;
        }
        match msg["method"].as_str() {
            Some("initialize") => out(
                json!({"id": id, "result": {"userAgent": "a1pa/0.166.0 (Windows 10.0; x86_64) fake"}}),
            ),
            Some("account/rateLimits/read") if unread => out(
                json!({"id": id, "error": {"code": -32603, "message": "rate limits unavailable"}}),
            ),
            Some("account/rateLimits/read") => out(rate_limits(&id, dir)),
            Some("account/rateLimitResetCredit/consume") => out(consume(&id, &msg, dir)),
            // A key's login: nobody to name.
            Some("account/read") => out(json!({"id": id, "result": {"account": null}})),
            // Its models as Codex 0.166 lists them, one with both speeds.
            Some("model/list") => out(json!({"id": id, "result": {"data": [
                {"id": "gpt-6-astra", "model": "gpt-6-astra", "displayName": "GPT-6-Astra",
                 "hidden": false, "supportedReasoningEfforts": [{"reasoningEffort": "high"}],
                 "serviceTiers": [{"id": "priority", "name": "Fast", "description": "2x speed"},
                    {"id": "ultrafast", "name": "Ultrafast", "description": ""}]},
                {"id": "gpt-6-luna", "model": "gpt-6-luna", "displayName": "GPT-6-Luna",
                 "hidden": false, "supportedReasoningEfforts": [],
                 "additionalSpeedTiers": ["fast"]}
            ], "nextCursor": null}})),
            // The account's threads, as the test wrote them (`threads.json`), a page of one at a
            // time to walk the cursor; each request recorded (`listed.json`, one a line).
            Some("thread/list") => {
                let params = &msg["params"];
                let mut asked =
                    std::fs::read_to_string(dir.join("listed.json")).unwrap_or_default();
                asked.push_str(&format!("{params}\n"));
                let _ = std::fs::write(dir.join("listed.json"), asked);
                let all: Vec<Value> = std::fs::read_to_string(dir.join("threads.json"))
                    .ok()
                    .and_then(|t| serde_json::from_str(&t).ok())
                    .unwrap_or_default();
                let archived = params["archived"] == true;
                let shown: Vec<&Value> = all
                    .iter()
                    .filter(|t| (t["archived"] == true) == archived)
                    .collect();
                let at: usize = params["cursor"]
                    .as_str()
                    .and_then(|c| c.parse().ok())
                    .unwrap_or(0);
                let next = (at + 1 < shown.len()).then(|| (at + 1).to_string());
                let data: Vec<&Value> = shown.get(at).into_iter().copied().collect();
                out(json!({"id": id, "result": {"data": data, "nextCursor": next}}));
            }
            // A thread taken off (a sub-agent's, once its call is over): said in the order asked;
            // as Codex, `thread/delete` takes only an archived thread, or one whose rollout file
            // is gone, which it cannot archive.
            Some(method @ ("thread/archive" | "thread/delete")) => {
                let thread = msg["params"]["threadId"].as_str().unwrap_or_default();
                let rolloutless = std::fs::read_to_string(dir.join("threads.json"))
                    .ok()
                    .and_then(|t| serde_json::from_str::<Vec<Value>>(&t).ok())
                    .is_some_and(|all| {
                        all.iter()
                            .any(|t| t["id"] == thread && t["rollout"] == false)
                    });
                if method == "thread/archive" && rolloutless {
                    out(
                        json!({"id": id, "error": {"code": -32600, "message": format!("no rollout found for thread id {thread}")}}),
                    );
                    continue;
                }
                let mut said = std::fs::read_to_string(dir.join("tidied.txt")).unwrap_or_default();
                let archived = said.contains(&format!("thread/archive {thread}\n"));
                if method == "thread/delete" && !archived && !rolloutless {
                    out(json!({"id": id, "error": {"code": -32600, "message": "not archived"}}));
                    continue;
                }
                said.push_str(&format!("{method} {thread}\n"));
                let _ = std::fs::write(dir.join("tidied.txt"), said);
                out(json!({"id": id, "result": {}}));
            }
            Some("skills/extraRoots/set") => {
                record(dir, "roots.json", &msg["params"]);
                out(json!({"id": id, "result": {}}));
            }
            Some("thread/start") => {
                if !coding(args) {
                    return 4;
                }
                record(
                    dir,
                    "thread.json",
                    // Whether a1pa's skills' root was set before: the thread lists them then.
                    &json!({"args": args, "cwd": cwd(), "params": msg["params"], "rooted": dir.join("roots.json").exists()}),
                );
                out(json!({"id": id, "result": {"thread": {"id": "th-1"}}}));
            }
            Some("turn/start") => {
                turns += 1;
                let turn = format!("turn-{turns}");
                record(dir, "turn.json", &msg["params"]);
                if let Ok(mut thread) = THREAD.lock() {
                    *thread = msg["params"]["threadId"].as_str().map(str::to_string);
                }
                out(
                    json!({"id": id, "result": {"turn": {"id": turn, "status": "inProgress", "items": []}}}),
                );
                let text = msg["params"]["input"][0]["text"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string();
                unread = text.ends_with(", unread");
                if !play(&mut lines, &turn, &text, code_mode_host(args, dir)) {
                    return 9;
                }
            }
            _ => {}
        }
    }
    0
}

/// Whether Codex's code-mode host runs, as Codex 0.166 decides: on by default, off when the
/// account's `config.toml` turns it off, the command line's last word on it deciding.
fn code_mode_host(args: &[String], dir: &Path) -> bool {
    let said = args.windows(2).rev().find_map(|w| match w[0].as_str() {
        "--enable" if w[1] == "code_mode_host" => Some(true),
        "--disable" if w[1] == "code_mode_host" => Some(false),
        _ => None,
    });
    said.unwrap_or_else(|| {
        !std::fs::read_to_string(dir.join("config.toml"))
            .is_ok_and(|c| c.contains("code_mode_host = false"))
    })
}

/// Plays a turn (`host`: Codex's code-mode host runs); false: the input closed before it could.
fn play(lines: &mut Lines<StdinLock<'static>>, turn: &str, text: &str, host: bool) -> bool {
    match text {
        "hang" => std::thread::sleep(Duration::from_secs(600)),
        "approve" | "approve-hang" => {
            let item = json!({"id": "cmd-1", "type": "commandExecution", "command": COMMAND, "cwd": cwd(), "commandActions": [], "status": "inProgress"});
            note(
                "item/started",
                json!({"threadId": "th-1", "turnId": turn, "item": item}),
            );
            out(
                json!({"id": "srv-1", "method": "item/commandExecution/requestApproval", "params": {"threadId": "th-1", "turnId": turn, "itemId": "cmd-1", "command": COMMAND, "reason": "It runs outside the sandbox.", "startedAtMs": 0}}),
            );
            if text == "approve-hang" {
                std::thread::sleep(Duration::from_secs(600));
            }
            let decision = loop {
                let Some(m) = next(lines) else { return false };
                if m["id"] == "srv-1" {
                    break m["result"]["decision"]
                        .as_str()
                        .unwrap_or_default()
                        .to_string();
                }
            };
            let mut done = item;
            if decision.starts_with("accept") {
                done["status"] = json!("completed");
                done["exitCode"] = json!(0);
                done["aggregatedOutput"] = json!(PRINTED);
            } else {
                done["status"] = json!("declined");
            }
            note(
                "item/completed",
                json!({"threadId": "th-1", "turnId": turn, "item": done}),
            );
            codex_reply(turn, &format!("codex reply ({decision})"));
        }
        "question" => {
            // request_user_input: answered by each question's id, said back in the reply.
            out(
                json!({"id": "srv-q", "method": "item/tool/requestUserInput", "params": {"threadId": "th-1", "turnId": turn, "itemId": "q-1", "isBlocking": true, "questions": [{"id": "db", "header": "Database", "question": "Which database?", "isOther": true, "isSecret": false, "options": [{"label": "Postgres", "description": "A server"}, {"label": "SQLite (Recommended)", "description": "One file"}]}]}}),
            );
            let answers = loop {
                let Some(m) = next(lines) else { return false };
                if m["id"] == "srv-q" {
                    break m["result"]["answers"].clone();
                }
            };
            codex_reply(turn, &format!("codex reply {answers}"));
        }
        "steer" => {
            let steer = loop {
                let Some(m) = next(lines) else { return false };
                if m["method"] == "turn/steer" {
                    break m;
                }
            };
            if steer["params"]["expectedTurnId"] != turn {
                return false;
            }
            out(json!({"id": steer["id"], "result": {"turnId": turn}}));
            let said = steer["params"]["input"][0]["text"]
                .as_str()
                .unwrap_or_default()
                .to_string();
            codex_reply(turn, &format!("steered: {said}"));
        }
        "steer-late" => {
            // The turn ends before the steer is answered, then the steer is refused: the message
            // must go on in a next turn, never be lost.
            let steer = loop {
                let Some(m) = next(lines) else { return false };
                if m["method"] == "turn/steer" {
                    break m;
                }
            };
            codex_reply(turn, "codex reply");
            out(
                json!({"id": steer["id"], "error": {"code": -32600, "message": "no active turn to steer"}}),
            );
        }
        "two" => {
            // Two approvals at once; the second is resolved elsewhere: the first one's answer
            // must still come.
            let command = json!({"id": "cmd-1", "type": "commandExecution", "command": COMMAND, "cwd": cwd(), "commandActions": [], "status": "inProgress"});
            let files = json!({"id": "f-1", "type": "fileChange", "status": "inProgress", "changes": [{"path": "a.rs", "kind": {"type": "update"}, "diff": "-a\n+b"}]});
            for item in [&command, &files] {
                note(
                    "item/started",
                    json!({"threadId": "th-1", "turnId": turn, "item": item}),
                );
            }
            out(
                json!({"id": "srv-a", "method": "item/commandExecution/requestApproval", "params": {"threadId": "th-1", "turnId": turn, "itemId": "cmd-1", "command": COMMAND, "startedAtMs": 0}}),
            );
            out(
                json!({"id": "srv-b", "method": "item/fileChange/requestApproval", "params": {"threadId": "th-1", "turnId": turn, "itemId": "f-1", "startedAtMs": 0}}),
            );
            std::thread::sleep(Duration::from_millis(100));
            note(
                "serverRequest/resolved",
                json!({"threadId": "th-1", "requestId": "srv-b"}),
            );
            let decision = loop {
                let Some(m) = next(lines) else { return false };
                if m["id"] == "srv-a" {
                    break m["result"]["decision"]
                        .as_str()
                        .unwrap_or_default()
                        .to_string();
                }
            };
            codex_reply(turn, &format!("codex reply ({decision})"));
        }
        "again" => {
            // Two commands in a row: one allowed for the turn covers the next.
            let mut said = Vec::new();
            for n in 1..=2 {
                let item = format!("cmd-{n}");
                let id = format!("srv-{n}");
                note(
                    "item/started",
                    json!({"threadId": "th-1", "turnId": turn, "item": {"id": item, "type": "commandExecution", "command": COMMAND, "cwd": cwd(), "commandActions": [], "status": "inProgress"}}),
                );
                out(
                    json!({"id": id, "method": "item/commandExecution/requestApproval", "params": {"threadId": "th-1", "turnId": turn, "itemId": item, "command": COMMAND, "startedAtMs": 0}}),
                );
                let decision = loop {
                    let Some(m) = next(lines) else { return false };
                    if m["id"] == id.as_str() {
                        break m["result"]["decision"]
                            .as_str()
                            .unwrap_or_default()
                            .to_string();
                    }
                };
                note(
                    "item/completed",
                    json!({"threadId": "th-1", "turnId": turn, "item": {"id": item, "type": "commandExecution", "command": COMMAND, "cwd": cwd(), "commandActions": [], "status": "completed", "exitCode": 0, "aggregatedOutput": PRINTED}}),
                );
                said.push(decision);
            }
            codex_reply(turn, &format!("codex reply ({})", said.join(", ")));
        }
        "model limit, unread" => note(
            "turn/completed",
            json!({"threadId": "th-1", "turn": {"id": turn, "status": "failed", "items": [], "error": {"message": model_limit("gpt-6.1-sol"), "codexErrorInfo": "usageLimitExceeded"}}}),
        ),
        "limit" | "limit, unread" => note(
            "turn/completed",
            json!({"threadId": "th-1", "turn": {"id": turn, "status": "failed", "items": [], "error": {"message": usage_limit(), "codexErrorInfo": "usageLimitExceeded"}}}),
        ),
        // A chat's call of our tool, as a model Codex 0.166 lists as `code_mode_only` makes it: a
        // function inside the code mode's `exec`, whose call fails without the code-mode host,
        // Codex warning so; the model then answers without the tool.
        t if t.ends_with("tools") && !host => {
            note(
                "warning",
                json!({"threadId": "th-1", "message": "Code Mode is unavailable because the code-mode host is disabled. Code mode will fail closed; enable `features.code_mode_host` and install `codex-code-mode-host`."}),
            );
            codex_reply(turn, "codex reply");
        }
        // With the host, its call goes through our MCP server.
        t if t.ends_with("tools") => {
            let item = json!({"id": "mcp-1", "type": "mcpToolCall", "server": "a1pa", "tool": "lookup", "arguments": {"id": 0, "n": 2}, "status": "inProgress"});
            note(
                "item/started",
                json!({"threadId": "th-1", "turnId": turn, "item": item}),
            );
            let done = json!({"id": "mcp-1", "type": "mcpToolCall", "server": "a1pa", "tool": "lookup", "arguments": {"id": 0, "n": 2}, "status": "completed", "result": {"content": [{"type": "text", "text": "0+1|hello"}]}});
            note(
                "item/completed",
                json!({"threadId": "th-1", "turnId": turn, "item": done}),
            );
            codex_reply(turn, "codex reply");
        }
        "capacity" => note(
            "turn/completed",
            json!({"threadId": "th-1", "turn": {"id": turn, "status": "failed", "items": [], "error": {"message": "unexpected status 400 Bad Request: Selected model is at capacity. Please try a different model."}}}),
        ),
        "reject" => note(
            "turn/completed",
            json!({"threadId": "th-1", "turn": {"id": turn, "status": "failed", "items": [], "error": {"message": "unexpected status 400 Bad Request: {\"detail\":\"The 'gpt-9' model is not supported when using Codex with a ChatGPT account.\"}"}}}),
        ),
        "login-words" => codex_reply(turn, LOGIN_WORDS),
        // Its own logs on its output and its error output, quoting the prompt; then it ends
        // without an answer.
        t if t.ends_with("chatty") => {
            println!("note: the user wrote {t}");
            eprintln!("trace: the user wrote {t}");
            std::process::exit(3);
        }
        // Credit, though Codex tags it as a usage limit: the words decide, as for every path.
        "credit" => note(
            "turn/completed",
            json!({"threadId": "th-1", "turn": {"id": turn, "status": "failed", "items": [], "error": {"message": "Your workspace is out of credits.", "codexErrorInfo": "usageLimitExceeded"}}}),
        ),
        // Codex's own sub-agent, started on the turn's thread, then the turn's reply.
        "sub-agent" => {
            let item = json!({"type": "subAgentActivity", "id": "call_1", "kind": "started",
                "agentThreadId": "th-sub", "agentPath": "/root/look_around"});
            note(
                "item/started",
                json!({"threadId": "th-1", "turnId": turn, "item": item}),
            );
            codex_reply(turn, "codex reply");
        }
        _ => codex_reply(turn, "codex reply"),
    }
    true
}
