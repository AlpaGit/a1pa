//! A fake Pi in its RPC mode: one JSON object per line, the commands a1pa sends answered as Pi
//! answers them, a prompt answered by a reply that says how the call was set up (its model, its
//! level, how our system prompt was given, its session), a confirmation asked before `bash`
//! outside full access, as a1pa's extension asks.

use std::io::{BufRead, Write};

use serde_json::{Value, json};

use super::after;

fn out(v: Value) {
    let mut o = std::io::stdout().lock();
    let _ = writeln!(o, "{v}");
    let _ = o.flush();
}

fn ok(id: &Value, command: &str, data: Value) {
    out(json!({"type": "response", "id": id, "command": command, "success": true, "data": data}));
}

fn models() -> Value {
    json!([
        {"provider": "anthropic", "id": "sonnet", "name": "Sonnet", "reasoning": true,
            "input": ["text", "image"]},
        {"provider": "openrouter", "id": "qwen/qwen3", "name": "Qwen3", "reasoning": false,
            "input": ["text"]},
    ])
}

/// Runs as Pi (`args`: what a1pa started it with); its exit code.
pub fn run(args: &[String]) -> i32 {
    assert_eq!(after(args, "--mode"), Some("rpc"));
    // A call loads a1pa's extension; a read runs offline, in a session of no file.
    match after(args, "--extension") {
        Some(extension) => {
            let source = std::fs::read_to_string(extension).expect("the extension's file");
            assert!(source.contains("before_agent_start"), "a1pa's extension");
        }
        None => assert!(args.iter().any(|a| a == "--offline")),
    }
    let session = !args.iter().any(|a| a == "--no-session");
    let mode = std::env::var("A1PA_PI_MODE").unwrap_or_default();
    let system = std::env::var("A1PA_PI_SYSTEM_MODE").unwrap_or_default();
    let mut model = "anthropic/sonnet".to_string();
    let mut level = "medium".to_string();
    let mut file = session.then(|| "new.jsonl".to_string());
    let stdin = std::io::stdin();
    let mut lines = stdin.lock().lines();
    while let Some(Ok(line)) = lines.next() {
        let Ok(msg) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        let id = msg["id"].clone();
        match msg["type"].as_str().unwrap_or_default() {
            "get_available_models" => {
                let list = match std::env::var_os("FAKE_PI_NO_MODELS") {
                    Some(_) => json!([]),
                    None => models(),
                };
                ok(&id, "get_available_models", json!({"models": list}));
            }
            "get_state" => {
                let (provider, model_id) = model.split_once('/').unwrap_or(("", ""));
                ok(
                    &id,
                    "get_state",
                    json!({"model": {"provider": provider, "id": model_id}, "thinkingLevel": level,
                    "isStreaming": false, "isCompacting": false, "pendingMessageCount": 0,
                    "sessionFile": file}),
                );
            }
            "set_model" => {
                model = format!(
                    "{}/{}",
                    msg["provider"].as_str().unwrap_or_default(),
                    msg["modelId"].as_str().unwrap_or_default()
                );
                ok(&id, "set_model", json!({}));
            }
            "set_thinking_level" => {
                level = msg["level"].as_str().unwrap_or_default().to_string();
                ok(&id, "set_thinking_level", json!(null));
            }
            "switch_session" => {
                let path = msg["sessionPath"].as_str().unwrap_or_default();
                if path.contains("gone") {
                    out(
                        json!({"type": "response", "id": id, "command": "switch_session",
                        "success": false, "error": "Session file not found"}),
                    );
                } else {
                    file = Some(path.to_string());
                    ok(&id, "switch_session", json!({"cancelled": false}));
                }
            }
            // A message handed while Pi compacts: refused, the turn goes on.
            "prompt"
                if msg["message"]
                    .as_str()
                    .is_some_and(|t| t.contains("refuse me")) =>
            {
                out(
                    json!({"type": "response", "command": "prompt", "success": false,
                    "error": "Cannot queue a message while compacting"}),
                );
            }
            "prompt" => {
                out(
                    json!({"type": "response", "command": "prompt", "success": true,
                    "data": {"disposition": "started"}}),
                );
                let text = msg["message"].as_str().unwrap_or_default();
                out(json!({"type": "agent_start"}));
                if text.contains("run bash") {
                    let call = json!({"id": "c1", "tool": "bash", "input": {"command": "ls"}});
                    let mut allowed = mode == "full";
                    if !allowed {
                        out(
                            json!({"type": "extension_ui_request", "id": "u1", "method": "confirm",
                            "title": "a1pa", "message": call.to_string()}),
                        );
                        let Some(Ok(answer)) = lines.next() else {
                            return 1;
                        };
                        let answer: Value = serde_json::from_str(&answer).unwrap_or_default();
                        assert_eq!(answer["type"], "extension_ui_response");
                        assert_eq!(answer["id"], "u1");
                        allowed = answer["confirmed"] == true;
                    }
                    out(json!({"type": "tool_execution_start", "toolCallId": "c1",
                        "toolName": "bash", "args": {"command": "ls"}}));
                    let result = if allowed { "a.rs" } else { "declined" };
                    out(
                        json!({"type": "tool_execution_end", "toolCallId": "c1", "toolName": "bash",
                        "result": {"content": [{"type": "text", "text": result}]},
                        "isError": !allowed}),
                    );
                }
                if text.contains("fail") {
                    out(
                        json!({"type": "message_end", "message": {"role": "assistant",
                        "content": [], "stopReason": "error",
                        "errorMessage": r#"401: {"error":{"message":"invalid x-api-key"}}"#}}),
                    );
                } else {
                    let reply = format!(
                        "{model} {level} {system} {}",
                        file.as_deref().unwrap_or("no-session")
                    );
                    let (head, tail) = reply.split_at(reply.len() / 2);
                    for delta in [head, tail] {
                        out(json!({"type": "message_update", "assistantMessageEvent":
                            {"type": "text_delta", "contentIndex": 0, "delta": delta}}));
                    }
                    out(
                        json!({"type": "message_end", "message": {"role": "assistant",
                        "content": [{"type": "text", "text": reply}], "stopReason": "stop",
                        "usage": {"input": 10, "output": 5, "cacheRead": 2, "cacheWrite": 1}}}),
                    );
                }
                out(json!({"type": "agent_settled", "aborted": false}));
            }
            "abort" => ok(&id, "abort", json!(null)),
            _ => {}
        }
    }
    0
}
