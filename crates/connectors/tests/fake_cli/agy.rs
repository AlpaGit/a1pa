//! A fake of Google's Antigravity CLI (`agy acp`), answering with the lines agy 1.5.13 wrote
//! on 2026-11-21 for a Google AI Pro account (shortened to what a1pa reads). It checks what a
//! Google account's call gives it (a1pa's Gemini folder, a1pa's agent, our system prompt in
//! Antigravity's own field), keeps each session in the folder as agy does, and says its quota
//! out as agy does, in the reply, when its environment says so (`FAKE_AGY_QUOTA`), or its plan's
//! limit as the ACP server of Antigravity's IDE extension does (`FAKE_AGY_LIMIT`). Run in print
//! mode, it tells its usage (`usage`).

use std::io::{BufRead, Write};
use std::path::PathBuf;

use serde_json::{Value, json};

use super::SYSTEM;

/// The session id agy gave that day: the folder's first; the next ones count from it.
const SESSION: &str = "d05d5b63-4b50-4ac3-811b-4b027b8af0c0";

/// Where agy keeps session `id` (here, the number of prompts it took).
fn kept(dir: &std::path::Path, id: &str) -> PathBuf {
    dir.join("antigravity-cli")
        .join("conversations")
        .join(format!("{id}.db"))
}

/// A new session's id: the first one, else one that no session of the folder has.
fn fresh(dir: &std::path::Path) -> String {
    (0..)
        .map(|n: u64| match n {
            0 => SESSION.to_string(),
            n => format!("d05d5b63-4b50-4ac3-811b-{:012x}", 0x4b02_7b8a_f0c0 + n),
        })
        .find(|id| !kept(dir, id).exists())
        .unwrap_or_default()
}

fn out(v: Value) {
    let mut o = std::io::stdout().lock();
    let _ = writeln!(o, "{v}");
    let _ = o.flush();
}

fn say(text: &str) {
    out(
        json!({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": SESSION,
        "update": {"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": text}}}}),
    );
}

fn tool(update: Value) {
    out(json!({"jsonrpc": "2.0", "method": "session/update",
        "params": {"sessionId": SESSION, "update": update}}));
}

fn options(model: &str) -> Value {
    json!([{"id": "model", "name": "Model", "category": "model", "type": "select",
        "currentValue": model, "options": [
        {"value": "gemini-4-neon", "name": "Gemini 4 Neon"},
        {"value": "gemini-4-hydrogen", "name": "Gemini 4 Hydrogen"},
        {"value": "gemini-3.8-flash", "name": "Gemini 3.8 Flash"},
        {"value": "claude-opus-5-5", "name": "Claude Opus 5.5"}]},
        {"id": "thought_level", "name": "Thinking Level", "category": "thought_level",
        "type": "select", "currentValue": "high", "options": [
        {"value": "low", "name": "Low"}, {"value": "medium", "name": "Medium"},
        {"value": "high", "name": "High"}, {"value": "xhigh", "name": "Extra"}]},
        {"id": "mode", "name": "Mode", "category": "mode", "type": "select",
        "currentValue": "default", "options": [{"value": "default", "name": "Default"},
        {"value": "accept-edits", "name": "Accept edits"}, {"value": "plan", "name": "Plan"}]}])
}

/// The MCP servers of the folder's `config/mcp_config.json` that `agent`'s file names, but
/// a1pa's own (which comes with the session): those agy offers the agent's model.
fn reached(dir: &std::path::Path, agent: Option<&str>) -> Vec<String> {
    let config = std::fs::read(dir.join("config").join("mcp_config.json"))
        .ok()
        .and_then(|t| serde_json::from_slice::<Value>(&t).ok())
        .unwrap_or_default();
    let file = agent
        .and_then(|a| {
            std::fs::read_to_string(dir.join("config").join("agents").join(format!("{a}.md"))).ok()
        })
        .unwrap_or_default();
    let named: Vec<&str> = file
        .lines()
        .filter_map(|l| l.strip_prefix("  - name: "))
        .filter(|n| *n != "a1pa")
        .collect();
    config["mcpServers"]
        .as_object()
        .into_iter()
        .flat_map(|s| s.keys())
        .filter(|k| named.contains(&k.as_str()))
        .cloned()
        .collect()
}

/// Runs as `agy --gemini_dir <dir> -p /usage --output-format json`: its usage as agy 1.5.17 told
/// it, only when the command came as it is (through a shell, `/usage` would be a path, and agy
/// would run it as a prompt). Its exit code.
pub fn usage(args: &[String]) -> i32 {
    if args.first().map(String::as_str) != Some("--gemini_dir") {
        eprintln!(
            "flags provided but not defined: {}",
            args.first().map(String::as_str).unwrap_or_default()
        );
        return 2;
    }
    let Some(dir) = args.get(1).map(PathBuf::from) else {
        return 2;
    };
    let storage =
        std::env::var(alpaa_connectors::antigravity::FILE_TOKEN_STORAGE_ENV).unwrap_or_default();
    let _ = std::fs::write(dir.join("usage-storage"), storage);
    let headless = std::env::var("AGY_CLI_NONINTERACTIVE_HEADLESS").unwrap_or_default();
    let _ = std::fs::write(dir.join("usage-headless"), headless);
    // Unsigned-in account: prints the auth prompt to stderr and blocks waiting on stdin, as real
    // agy 1.5.17 does (60 s); `read_quota` must fail fast instead of waiting.
    if std::env::var_os("FAKE_AGY_AUTH_REQUIRED").is_some() {
        let mut e = std::io::stderr().lock();
        let _ = writeln!(
            e,
            "Authentication required. Please visit the URL to log in:\n  \
             https://accounts.google.com/o/oauth2/auth?state=secret\n\n\
             Waiting for authentication (timeout 60s)...\n\
             Or, paste the authorization code here and press Enter:"
        );
        let _ = e.flush();
        std::thread::sleep(std::time::Duration::from_secs(60));
        return 1;
    }
    // Fast-exiting unsigned-in `/usage`: closes stdout right away while writing the auth prompt to
    // stderr, exercising the stdout-EOF vs stderr race without leaking the OAuth URL.
    if std::env::var_os("FAKE_AGY_AUTH_FAST").is_some() {
        let mut e = std::io::stderr().lock();
        let _ = writeln!(
            e,
            "Authentication required. Please visit the URL to log in:\n  \
             https://accounts.google.com/o/oauth2/auth?state=secret"
        );
        let _ = e.flush();
        return 1;
    }
    // Signed in with a Gemini API key: no plan quota, as agy 1.5.17 says it.
    if std::env::var_os("FAKE_AGY_KEY").is_some() {
        eprintln!(
            "/usage isn't available with a Gemini API key; see the key's usage in AI Studio."
        );
        return 2;
    }
    let rest: Vec<&str> = args.iter().skip(2).map(String::as_str).collect();
    if rest != ["-p", "/usage", "--output-format", "json"] {
        return 2;
    }
    let mut o = std::io::stdout().lock();
    let _ = o.write_all(include_str!("agy_usage.json").as_bytes());
    let _ = o.flush();
    0
}

/// Runs as `agy acp --gemini-dir <dir> [--agent <name>]`; its exit code.
pub fn run(args: &[String]) -> i32 {
    let after = |flag: &str| {
        args.iter()
            .position(|a| a == flag)
            .and_then(|k| args.get(k + 1))
    };
    let Some(dir) = after("--gemini-dir").map(PathBuf::from) else {
        return 2;
    };
    // What it was started with, and its token storage env var, for the test to read.
    let _ = std::fs::write(dir.join("started-with"), args.join(" "));
    let storage =
        std::env::var(alpaa_connectors::antigravity::FILE_TOKEN_STORAGE_ENV).unwrap_or_default();
    let _ = std::fs::write(dir.join("token-storage"), storage);
    let agent = after("--agent").cloned();
    let stdin = std::io::stdin();
    let mut lines = stdin.lock().lines();
    let mut session = SESSION.to_string();
    let mut steered = false;
    while let Some(Ok(line)) = lines.next() {
        let Ok(msg) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        let id = msg["id"].clone();
        let p = &msg["params"];
        match msg["method"].as_str().unwrap_or_default() {
            "initialize" => out(json!({"jsonrpc": "2.0", "id": id, "result": {
                "protocolVersion": 1,
                "agentCapabilities": {"loadSession": true,
                    "promptCapabilities": {"image": true, "audio": false, "embeddedContext": true},
                    "sessionCapabilities": {"resume": {}, "load": {}, "list": {},
                        "additionalDirectories": {}},
                    "_meta": {"antigravity": {"tier": true, "systemPrompt": {"append": true}}}},
                "agentInfo": {"name": "Antigravity ACP Server", "version": "1.5.13"},
                "authMethods": [{"id": "oauth-personal", "name": "Log in with Google"}]}})),
            "session/new" => {
                if agent.is_some() {
                    assert_eq!(
                        p["_meta"]["antigravity"]["systemPrompt"]["append"], SYSTEM,
                        "our system prompt, in Antigravity's own field"
                    );
                }
                let servers = p["mcpServers"].as_array().cloned().unwrap_or_default();
                let named = servers
                    .first()
                    .is_some_and(|s| s["type"] == "http" && s["name"] == "a1pa");
                assert_eq!(
                    named,
                    agent.as_deref() == Some("a1pa"),
                    "our MCP server goes with a turn's agent only: {servers:?}"
                );
                // agy keeps each session in its folder.
                session = fresh(&dir);
                let app = dir.join("antigravity-cli");
                let _ = std::fs::create_dir_all(app.join("conversations"));
                let _ = std::fs::create_dir_all(app.join("brain").join(&session));
                let _ = std::fs::write(kept(&dir, &session), "0");
                out(
                    json!({"jsonrpc": "2.0", "id": id, "result": {"sessionId": session,
                    "configOptions": options("gemini-4-neon"),
                    "_meta": {"antigravity": {"tier": {"name": "Google AI Pro",
                        "id": "g1-pro-tier", "upgradeUri": "https://antigravity.google/g1-upgrade"}}}}}),
                );
            }
            // A session of the folder goes on; one it no longer has is not found.
            "session/resume" => {
                let asked = p["sessionId"].as_str().unwrap_or_default();
                if kept(&dir, asked).is_file() {
                    session = asked.to_string();
                    out(json!({"jsonrpc": "2.0", "id": id, "result": {
                        "configOptions": options("gemini-4-neon")}}));
                } else {
                    out(json!({"jsonrpc": "2.0", "id": id,
                        "error": {"code": -32002, "message": "Session not found"}}));
                }
            }
            // Told to hold here: it says so, then never answers (the call is stopped).
            "session/set_config_option" if std::env::var_os("FAKE_AGY_HOLD").is_some() => {
                let _ = std::fs::write(dir.join("holding"), "");
            }
            "session/set_config_option" => {
                let model = match p["configId"].as_str() {
                    Some("model") => p["value"].as_str().unwrap_or("gemini-4-neon"),
                    _ => "gemini-3.8-flash",
                };
                out(
                    json!({"jsonrpc": "2.0", "id": id, "result": {"configOptions": options(model)}}),
                );
            }
            // A turn told a message sent now: it reads a file until the test sent the message
            // (its witness file `sent`), then waits for the cancel a1pa sends once the read ended,
            // and ends as cancelled.
            "session/prompt" if std::env::var_os("FAKE_AGY_STEER").is_some() && !steered => {
                steered = true;
                say("Looking.");
                tool(
                    json!({"sessionUpdate": "tool_call", "toolCallId": "t1", "title": "Read",
                    "kind": "read", "status": "in_progress"}),
                );
                let _ = std::fs::write(dir.join("prompting"), "");
                let start = std::time::Instant::now();
                while !dir.join("sent").exists() && start.elapsed().as_secs() < 20 {
                    std::thread::sleep(std::time::Duration::from_millis(2));
                }
                tool(
                    json!({"sessionUpdate": "tool_call_update", "toolCallId": "t1",
                    "status": "completed", "content": [{"type": "content",
                    "content": {"type": "text", "text": "notes"}}]}),
                );
                say("Found it.");
                let cancelled = lines
                    .by_ref()
                    .map_while(Result::ok)
                    .any(|l| l.contains("session/cancel"));
                if !cancelled {
                    return 0;
                }
                out(json!({"jsonrpc": "2.0", "id": id, "result": {"stopReason": "cancelled"}}));
            }
            "session/prompt" => {
                // The plan's limit as the ACP server of Antigravity's IDE extension words it,
                // the whole reply of a turn it ends well, in two pieces.
                if std::env::var_os("FAKE_AGY_LIMIT").is_some() {
                    say("Usage Limit ");
                    say(
                        "Reached\n\nYou have reached your current quota for this period. Your \
                         limit will reset in 5 days, 6 hours.",
                    );
                    out(json!({"jsonrpc": "2.0", "id": id, "result": {"stopReason": "end_turn"}}));
                    continue;
                }
                if std::env::var_os("FAKE_AGY_QUOTA").is_some() {
                    // agy's warning sign, U+26A0, before its words.
                    let sign = char::from_u32(0x26a0).unwrap_or('!');
                    say(&format!(
                        "\n{sign} You have exhausted your quota on this model.\n"
                    ));
                    out(json!({"jsonrpc": "2.0", "id": id, "result": {"stopReason": "end_turn"}}));
                    continue;
                }
                // What it got, for the test to read; the session's prompts, counted.
                let text: Vec<&str> = p["prompt"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|b| b["text"].as_str())
                    .collect();
                let _ = std::fs::write(dir.join("last-prompt"), text.join("\n"));
                let count = std::fs::read_to_string(kept(&dir, &session))
                    .ok()
                    .and_then(|n| n.trim().parse::<u32>().ok())
                    .unwrap_or(0)
                    + 1;
                let _ = std::fs::write(kept(&dir, &session), count.to_string());
                // As agy does, the servers of its `mcp_config.json` the agent names.
                let reached = reached(&dir, agent.as_deref());
                if std::env::var_os("FAKE_AGY_COUNT").is_some() {
                    say(&format!("OK {count}"));
                } else if reached.is_empty() {
                    say("OK");
                } else {
                    say(&format!("OK, with {}", reached.join(", ")));
                }
                out(
                    json!({"jsonrpc": "2.0", "id": id, "result": {"stopReason": "end_turn",
                    "usage": {"inputTokens": 3218, "outputTokens": 6, "cachedReadTokens": 4440,
                    "cachedWriteTokens": 0, "thoughtTokens": 0, "totalTokens": 7664}}}),
                );
            }
            _ if !id.is_null() => out(json!({"jsonrpc": "2.0", "id": id,
                "error": {"code": -32601, "message": "Method not found"}})),
            _ => {}
        }
    }
    0
}
