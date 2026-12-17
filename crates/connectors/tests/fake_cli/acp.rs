//! A fake agent of the Agent Client Protocol: JSON-RPC lines on stdio, as the protocol's schema
//! says them. It checks what the client gives (its capabilities, our MCP server, our system
//! prompt first) and answers each prompt by the word its last block ends with. Run as
//! `acp modern`, it is an agent of the protocol's current version: it takes the client's system
//! prompt in place of its own, offers its models as an option, and goes on with a session
//! without replaying it.

use std::io::{BufRead, Write};

use serde_json::{Value, json};

use super::SYSTEM;

fn out(v: Value) {
    let mut o = std::io::stdout().lock();
    let _ = writeln!(o, "{v}");
    let _ = o.flush();
}

fn update(session: &str, u: Value) {
    out(
        json!({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": session, "update": u}}),
    );
}

fn say(session: &str, text: &str) {
    update(
        session,
        json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": text}}),
    );
}

fn result(id: &Value, r: Value) {
    out(json!({"jsonrpc": "2.0", "id": id, "result": r}));
}

/// The next message of the client's (None: its input closed).
fn next(lines: &mut impl Iterator<Item = std::io::Result<String>>) -> Option<Value> {
    loop {
        let line = lines.next()?.ok()?;
        if let Ok(v) = serde_json::from_str::<Value>(&line) {
            return Some(v);
        }
    }
}

/// The session's options with `current` running in `profile`: its efforts only while the model
/// that takes them (`m2`) runs.
fn options(current: &str, profile: &str) -> Value {
    let mut all = json!([{"id": "mode", "name": "Agent", "category": "mode", "type": "select",
            "currentValue": profile, "options": [{"value": "default", "name": "Default"},
            {"value": "spec", "name": "Spec", "description": "Plans before it builds."},
            {"value": "broken", "name": "Broken"}]},
            {"id": "model", "name": "Model", "category": "model", "type": "select",
            "currentValue": current, "options": [{"value": "m1", "name": "Model One"},
            {"group": "more", "name": "More", "options": [{"value": "m2", "name": "Model Two"}]}]}]);
    if current == "m2" {
        all.as_array_mut()
            .expect("a list")
            .push(json!({"id": "effortLevel", "name": "Effort",
            "category": "thought_level", "type": "select", "currentValue": "medium",
            "options": [{"value": "low", "name": "Low"}, {"value": "medium", "name": "Medium"},
            {"value": "high", "name": "High"}]}));
    }
    all
}

/// Runs as the agent (`modern`: of the protocol's current version); its exit code.
pub fn run(modern: bool) -> i32 {
    let stdin = std::io::stdin();
    let mut lines = stdin.lock().lines();
    let mut model = "m1".to_string();
    let mut effort: Option<String> = None;
    let mut profile = "default".to_string();
    let mut prompts = 0;
    // The system prompt the session took in place of the agent's own.
    let mut replaced = false;
    while let Some(msg) = next(&mut lines) {
        let id = msg["id"].clone();
        let p = &msg["params"];
        match msg["method"].as_str().unwrap_or_default() {
            "initialize" => {
                let fs = &p["clientCapabilities"]["fs"];
                assert_eq!(
                    fs["writeTextFile"], false,
                    "the agent works with its own tools"
                );
                assert_eq!(p["protocolVersion"], 1);
                let mut caps = json!({
                    "loadSession": true,
                    "promptCapabilities": {"image": true},
                    "mcpCapabilities": {"http": true},
                });
                if modern {
                    caps["sessionCapabilities"] = json!({"resume": {}, "fork": {}, "systemPrompt": {"mode": {"override": {}}}});
                }
                if std::env::var_os("FAKE_ACP_CLOSE").is_some() {
                    caps["sessionCapabilities"]["close"] = json!({});
                }
                // An agent of another version, when its environment says so.
                let version: u64 = std::env::var("FAKE_ACP_VERSION")
                    .ok()
                    .and_then(|v| v.parse().ok())
                    .unwrap_or(1);
                // The ways it signs in, when its environment says it has some.
                let auth = match std::env::var_os("FAKE_ACP_AUTH") {
                    Some(_) => json!([{"id": "oauth-personal", "name": "Log in with Google"},
                        {"id": "gemini-api-key", "name": "Gemini API key"}]),
                    None => json!([]),
                };
                result(
                    &id,
                    json!({"protocolVersion": version, "agentCapabilities": caps, "authMethods": auth}),
                );
            }
            "session/close" => {
                let path = std::env::var_os("FAKE_ACP_CLOSE").expect("close negotiated");
                std::fs::write(path, p["sessionId"].as_str().expect("the active session")).unwrap();
                if std::env::var_os("FAKE_ACP_CLOSE_WAIT").is_some() {
                    continue;
                }
                if std::env::var("FAKE_ACP_CLOSE_GONE").as_deref() == Ok("true") {
                    out(json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32002,
                        "message": "Session already closed"}}));
                } else {
                    result(&id, json!({}));
                }
            }
            "session/new" => {
                let cwd = p["cwd"].as_str().unwrap_or_default();
                if cwd.contains("needs-login") || std::env::var_os("FAKE_ACP_LOGIN").is_some() {
                    out(
                        json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32000, "message": "Authentication required"}}),
                    );
                    continue;
                }
                let servers = p["mcpServers"].as_array().cloned().unwrap_or_default();
                assert!(
                    servers.is_empty()
                        || servers[0]["type"] == "http" && servers[0]["name"] == "a1pa",
                    "our MCP server, over HTTP"
                );
                if modern {
                    let system = &p["systemPrompt"];
                    replaced =
                        system["mode"] == "override" && system["content"][0]["text"] == SYSTEM;
                    result(
                        &id,
                        json!({"sessionId": "s1", "configOptions": options("m1", &profile)}),
                    );
                    continue;
                }
                result(
                    &id,
                    json!({"sessionId": "s1", "models": {"currentModelId": "m1", "availableModels": [
                        {"modelId": "m1", "name": "Model One"}, {"modelId": "m2", "name": "Model Two"}]},
                        "modes": {"currentModeId": "default", "availableModes": [
                        {"id": "default", "name": "Default"}, {"id": "yolo", "name": "YOLO"}]}}),
                );
            }
            // Its sign-in: the address for a person, then the answer once the user signed in,
            // which they do on the page the address opened (the test marks it opened, in the
            // file its environment names): never before, however late the address is read.
            "authenticate" => {
                eprintln!(
                    "Open the following link to authenticate: https://sign.in/{}.",
                    p["methodId"].as_str().unwrap_or_default()
                );
                let opened =
                    std::path::PathBuf::from(std::env::var_os("FAKE_ACP_AUTH").unwrap_or_default());
                let start = std::time::Instant::now();
                while !opened.exists() && start.elapsed() < std::time::Duration::from_secs(20) {
                    std::thread::sleep(std::time::Duration::from_millis(10));
                }
                result(&id, json!({}));
            }
            "session/resume" => result(&id, json!({"configOptions": options("m1", &profile)})),
            // A new session from another's history, under an id of its own.
            "session/fork" => {
                let from = p["sessionId"].as_str().unwrap_or_default();
                result(
                    &id,
                    json!({"sessionId": format!("{from}-fork"), "configOptions": options("m1", &profile)}),
                );
            }
            "session/set_config_option" if p["value"] == "broken" => {
                out(
                    json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32603, "message": "No such agent"}}),
                );
            }
            "session/set_config_option" => {
                let value = p["value"].as_str().unwrap_or_default().to_string();
                match p["configId"].as_str() {
                    Some("effortLevel") => effort = Some(value),
                    // A profile brings its own model, as Kiro's agents do.
                    Some("mode") => {
                        model = if value == "spec" { "m2" } else { "m1" }.to_string();
                        profile = value;
                    }
                    _ => model = value,
                }
                result(&id, json!({"configOptions": options(&model, &profile)}));
            }
            "session/set_mode" => {
                profile = p["modeId"].as_str().unwrap_or_default().to_string();
                // A profile of its own model, told to nobody (the older way says nothing).
                if profile == "yolo" {
                    model = "m2".to_string();
                }
                result(&id, json!({}));
            }
            "session/load" => {
                // Its history comes again first: the client keeps none of it.
                let session = p["sessionId"].as_str().unwrap_or_default().to_string();
                update(
                    &session,
                    json!({"sessionUpdate": "user_message_chunk", "content": {"type": "text", "text": "old"}}),
                );
                say(&session, "an old reply");
                result(&id, json!({}));
            }
            "session/set_model" => {
                model = p["modelId"].as_str().unwrap_or_default().to_string();
                result(&id, json!({}));
            }
            "session/prompt" => {
                prompts += 1;
                let session = p["sessionId"].as_str().unwrap_or_default().to_string();
                let blocks = p["prompt"].as_array().cloned().unwrap_or_default();
                let texts: Vec<&str> = blocks.iter().filter_map(|b| b["text"].as_str()).collect();
                let last = texts.last().copied().unwrap_or_default();
                let first = texts.first().copied().unwrap_or_default();
                if last.ends_with("slow") {
                    // Until the client cancels.
                    say(&session, "Thinking it over");
                    while let Some(m) = next(&mut lines) {
                        if m["method"] == "session/cancel" {
                            break;
                        }
                    }
                    result(&id, json!({"stopReason": "cancelled"}));
                    continue;
                }
                if last.ends_with("tools") || last.ends_with("tools by message") {
                    say(&session, "Let me look.");
                    update(
                        &session,
                        json!({"sessionUpdate": "tool_call", "toolCallId": "c1", "title": "List files",
                               "kind": "execute", "status": "pending", "rawInput": {"command": "ls"}}),
                    );
                    out(
                        json!({"jsonrpc": "2.0", "id": 100, "method": "session/request_permission", "params": {
                        "sessionId": session,
                        "toolCall": {"toolCallId": "c1", "title": "List files", "rawInput": {"command": "ls"}},
                        "options": [
                            {"optionId": "yes", "name": "Allow", "kind": "allow_once"},
                            {"optionId": "always", "name": "Always", "kind": "allow_always"},
                            {"optionId": "no", "name": "Reject", "kind": "reject_once"}]}}),
                    );
                    // A cancel may come first: a message sent now before the request.
                    let mut cancelled = false;
                    let answer = std::iter::from_fn(|| next(&mut lines))
                        .inspect(|m| cancelled |= m["method"] == "session/cancel")
                        .find(|m| m["id"] == 100)
                        .unwrap_or_default();
                    let picked = answer["result"]["outcome"]["optionId"].as_str() == Some("yes");
                    // Declined by the user's message: the client cancels the prompt, which ends
                    // `cancelled`, as an agent ends a cancelled one.
                    if !picked && last.ends_with("by message") {
                        update(
                            &session,
                            json!({"sessionUpdate": "tool_call_update", "toolCallId": "c1", "status": "failed"}),
                        );
                        while !cancelled {
                            match next(&mut lines) {
                                Some(m) => cancelled = m["method"] == "session/cancel",
                                None => break,
                            }
                        }
                        result(&id, json!({"stopReason": "cancelled"}));
                        continue;
                    }
                    let status = if picked { "completed" } else { "failed" };
                    update(
                        &session,
                        json!({"sessionUpdate": "tool_call_update", "toolCallId": "c1", "status": status,
                               "content": [{"type": "content", "content": {"type": "text", "text": "a.rs"}}]}),
                    );
                    say(&session, "Done.");
                    result(
                        &id,
                        json!({"stopReason": "end_turn", "usage": {"inputTokens": 50, "cachedReadTokens": 40, "outputTokens": 3, "totalTokens": 53}}),
                    );
                    continue;
                }
                if last.ends_with("chatty") {
                    // Its own logs on its output and its error output, quoting the prompt; then
                    // it ends without an answer.
                    println!("note: the user wrote {last}");
                    eprintln!("trace: the user wrote {last}");
                    std::process::exit(3);
                }
                if last.ends_with("twice") {
                    // Long enough for the client to hand a message meanwhile.
                    std::thread::sleep(std::time::Duration::from_millis(300));
                }
                let system = if first == SYSTEM {
                    "system first"
                } else if replaced {
                    "system replaced"
                } else {
                    "no system"
                };
                let mut runs = match &effort {
                    Some(e) => format!("{model} {e}"),
                    None => model.clone(),
                };
                if profile != "default" {
                    runs = format!("{runs} as {profile}");
                }
                let reply = format!("prompt {prompts}, {runs}, {system}: {last}");
                say(&session, &reply);
                result(&id, json!({"stopReason": "end_turn"}));
            }
            "session/cancel" => {}
            _ if !id.is_null() => {
                out(
                    json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32601, "message": "Method not found"}}),
                );
            }
            _ => {}
        }
    }
    0
}
