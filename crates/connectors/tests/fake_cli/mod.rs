//! The fake CLIs: this test binary, run again by the connectors as `claude` or `codex`. They
//! check what they are given (no key inherited, our system prompt, our MCP server) and answer
//! as the real ones do, from canned lines picked by the prompt. A coding conversation's fakes
//! (Claude Code asking through its control protocol, Codex's app server): `work`.

pub mod acp;
pub mod agy;
pub mod image;
mod monitor;
pub mod native;
pub mod pi;
pub mod work;

use std::io::{BufRead, Write};
use std::path::PathBuf;
use std::time::Duration;

use serde_json::{Value, json};

/// Set in the environment the fakes inherit: the binary runs as a fake.
pub const ROLE: &str = "A1PA_FAKE_CLI";

pub const SYSTEM: &str = "You are a1pa.";

/// A reply that speaks of logging in: the model's words, never a sign of a lost session.
pub const LOGIN_WORDS: &str =
    "Your refresh_token expired? Run /login, or claude auth login: you are not logged in.";

/// How long a child the fake CLI leaves behind holds its error output when the test never
/// releases it: past a call's own bound (`call`), so a call that waited on it fails there.
const GRANDCHILD: Duration = Duration::from_secs(40);

/// Runs as the fake CLI `args` call for; its exit code.
pub fn run(args: &[String]) -> i32 {
    match args.first().map(String::as_str) {
        Some("hold") => {
            hold(args.get(1).map(PathBuf::from).unwrap_or_default());
            0
        }
        Some("acp") if args.iter().any(|a| a == "--gemini-dir") => agy::run(args),
        Some("--gemini_dir") => agy::usage(args),
        Some("acp") => acp::run(args.get(1).is_some_and(|a| a == "modern")),
        Some("--mode") => pi::run(args),
        Some("login" | "app-server") => codex(args),
        _ => claude(args),
    }
}

/// Holds on (its error output with it) until `release` exists or its folder is gone (the bench
/// sweeps it at its end), `GRANDCHILD` at most; says so in its folder (`holding`).
fn hold(release: PathBuf) {
    let start = std::time::Instant::now();
    let folder = release.parent().map(PathBuf::from).unwrap_or_default();
    let _ = std::fs::write(folder.join("holding"), "");
    while !release.exists() && folder.exists() && start.elapsed() < GRANDCHILD {
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn out(v: Value) {
    let mut o = std::io::stdout().lock();
    let _ = writeln!(o, "{v}");
    let _ = o.flush();
}

fn after<'a>(args: &'a [String], flag: &str) -> Option<&'a str> {
    args.iter()
        .position(|a| a == flag)
        .and_then(|i| args.get(i + 1))
        .map(String::as_str)
}

/// How the account in `dir` is signed in, as its `auth` file says (a test writes it).
fn auth_of(var: &str, default: &str) -> (PathBuf, String) {
    let dir = PathBuf::from(std::env::var_os(var).unwrap_or_default());
    let auth = std::fs::read_to_string(dir.join("auth")).unwrap_or_else(|_| default.into());
    (dir, auth.trim().to_string())
}

/// A fake reply, streamed as Claude Code streams one.
fn claude_reply(answer: &str) {
    out(
        json!({"type": "stream_event", "event": {"type": "message_start", "message": {"usage": {"input_tokens": 4, "cache_read_input_tokens": 100, "output_tokens": 1}}}, "parent_tool_use_id": null}),
    );
    out(
        json!({"type": "stream_event", "event": {"type": "content_block_delta", "index": 0, "delta": {"type": "text_delta", "text": answer}}, "parent_tool_use_id": null}),
    );
    out(
        json!({"type": "assistant", "message": {"content": [{"type": "text", "text": answer}]}, "parent_tool_use_id": null}),
    );
    out(
        json!({"type": "stream_event", "event": {"type": "message_delta", "delta": {"stop_reason": "end_turn"}, "usage": {"output_tokens": 3}}, "parent_tool_use_id": null}),
    );
    out(
        json!({"type": "stream_event", "event": {"type": "message_stop"}, "parent_tool_use_id": null}),
    );
}

fn claude(args: &[String]) -> i32 {
    if std::env::var_os("ANTHROPIC_API_KEY").is_some()
        || std::env::var_os("CLAUDE_CODE_OAUTH_TOKEN").is_some()
        || std::env::var_os("CLAUDE_CONFIG_DIR").is_none()
    {
        return 3;
    }
    let (dir, auth) = auth_of("CLAUDE_CONFIG_DIR", "claude.ai");
    if args.first().map(String::as_str) == Some("auth") {
        out(json!({"loggedIn": true, "authMethod": auth, "apiProvider": "firstParty"}));
        return 0;
    }
    if args.iter().any(|a| a == "--session-id" || a == "--resume") {
        return native::claude(args, &dir);
    }
    if !args.iter().any(|a| a == "--system-prompt-file") {
        return claude_probe(args, &dir);
    }
    if auth != "claude.ai" {
        let _ = std::fs::write(dir.join("launched"), "");
        return 6;
    }
    // Running: a test stops it only now (`Stopped::once_running`).
    let _ = std::fs::write(dir.join("running"), "");
    if dir.join("deaf").exists() {
        // Stuck before reading its input: nothing written to it may hold the call.
        std::thread::sleep(Duration::from_secs(600));
    }
    if args.iter().any(|a| a == "--permission-prompt-tool") {
        return work::claude(args, &dir);
    }
    let prompt = after(args, "--system-prompt-file").and_then(|p| std::fs::read_to_string(p).ok());
    if prompt.as_deref() != Some(SYSTEM)
        || after(args, "--tools") != Some("")
        || !args.iter().any(|a| a == "--no-session-persistence")
    {
        return 4;
    }
    let mcp: Value = after(args, "--mcp-config")
        .and_then(|m| serde_json::from_str(m).ok())
        .unwrap_or_default();
    let connected = if mcp["mcpServers"]["a1pa"]["url"].is_string() {
        "connected"
    } else {
        "missing"
    };
    // The mode it was started in, as Claude Code says it (a chat and Python alone: `dontAsk`).
    let mode = after(args, "--permission-mode").unwrap_or("default");
    out(
        json!({"type": "system", "subtype": "init", "permissionMode": mode, "mcp_servers": [{"name": "a1pa", "status": connected}]}),
    );
    let mut turn = 0;
    for line in std::io::stdin().lock().lines() {
        let Ok(line) = line else { break };
        let msg: Value = serde_json::from_str(&line).unwrap_or_default();
        let text = msg["message"]["content"][0]["text"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        match text.as_str() {
            "hang" => std::thread::sleep(Duration::from_secs(600)),
            "malformed" => {
                println!("not-json");
                continue;
            }
            "limit" => {
                // A subagent at work when the limit comes: the process ends without its result.
                out(
                    json!({"type": "assistant", "message": {"content": [{"type": "tool_use", "id": "toolu_cut", "name": "Agent", "input": {"description": "Rewrite the parser", "subagent_type": "general-purpose", "prompt": "Rewrite it."}}]}, "parent_tool_use_id": null}),
                );
                out(
                    json!({"type": "system", "subtype": "task_started", "task_id": "t_cut", "tool_use_id": "toolu_cut", "task_type": "local_agent"}),
                );
                out(
                    json!({"type": "rate_limit_event", "rate_limit_info": {"status": "rejected", "resetsAt": 4102444800u64, "rateLimitType": "five_hour", "utilization": 1.0}}),
                );
                out(
                    json!({"type": "result", "subtype": "success", "is_error": true, "result": "Claude AI usage limit reached|4102444800"}),
                );
                continue;
            }
            "login-words" => {
                // Answered, then a slow, failed exit: the answer stands.
                claude_reply(LOGIN_WORDS);
                out(
                    json!({"type": "result", "subtype": "success", "is_error": false, "result": LOGIN_WORDS}),
                );
                std::thread::sleep(Duration::from_millis(300));
                return 1;
            }
            "login-words, then fail" => {
                claude_reply(LOGIN_WORDS);
                out(
                    json!({"type": "result", "subtype": "error_during_execution", "is_error": true, "errors": ["API Error: 500 Internal server error"]}),
                );
                continue;
            }
            "grandchild" => {
                // A child of the CLI that outlives it and holds its error output, until the test
                // releases it.
                let me = std::env::current_exe().unwrap_or_default();
                let _ = std::process::Command::new(me)
                    .arg("hold")
                    .arg(dir.join("release"))
                    .stdin(std::process::Stdio::null())
                    .stdout(std::process::Stdio::null())
                    .stderr(std::process::Stdio::inherit())
                    .spawn();
            }
            "tools" => {
                out(
                    json!({"type": "assistant", "message": {"content": [{"type": "tool_use", "id": "t1", "name": "mcp__a1pa__lookup", "input": {"id": 0, "n": 2}}]}, "parent_tool_use_id": null}),
                );
                out(
                    json!({"type": "user", "message": {"content": [{"type": "tool_result", "tool_use_id": "t1", "content": [{"type": "text", "text": "0+1|hello"}]}]}, "parent_tool_use_id": null}),
                );
            }
            "queued" => std::thread::sleep(Duration::from_millis(400)),
            "replayed" => {
                // At a resume, the notification of work that ended runs first as a turn of its
                // own that asks nothing (its line kept in the transcript only), as Claude Code
                // 2.1.331 does: its empty result comes before this input's answer.
                out(
                    json!({"type": "user", "message": {"role": "user", "content": "<task-notification>done</task-notification>"}, "origin": {"kind": "task-notification"}, "parent_tool_use_id": null}),
                );
                out(
                    json!({"type": "result", "subtype": "success", "is_error": false, "num_turns": 0, "result": "", "duration_api_ms": 0}),
                );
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

/// Claude Code read through its control protocol: it answers `initialize` and `get_usage`,
/// only when started with nothing of the user's (no MCP server, setting or hook), in a folder
/// of its own; a user message would call a model, and is marked.
fn claude_probe(args: &[String], dir: &std::path::Path) -> i32 {
    let settings: Value = after(args, "--settings")
        .and_then(|s| serde_json::from_str(s).ok())
        .unwrap_or_default();
    let isolated = after(args, "--input-format") == Some("stream-json")
        && after(args, "--tools") == Some("")
        && args.iter().any(|a| a == "--strict-mcp-config")
        && after(args, "--mcp-config") == Some(r#"{"mcpServers":{}}"#)
        && settings["disableAllHooks"] == true
        && !args.iter().any(|a| a == "--model")
        && std::env::var("ENABLE_CLAUDEAI_MCP_SERVERS").as_deref() == Ok("false");
    let cwd = std::env::current_dir().unwrap_or_default();
    let own_folder = cwd.to_string_lossy().contains("a1pa-probe");
    // A read of the commands in a conversation's folder: every source of settings loads there.
    let in_folder = !own_folder && after(args, "--setting-sources").is_none();
    if !isolated || !(in_folder || own_folder && after(args, "--setting-sources") == Some("")) {
        return 4;
    }
    if in_folder {
        let _ = std::fs::write(dir.join("commands-args.json"), json!(args).to_string());
    }
    let answer = |id: &Value, response: Value| {
        out(
            json!({"type": "control_response", "response": {"subtype": "success", "request_id": id, "response": response}}),
        );
    };
    for line in std::io::stdin().lock().lines() {
        let Ok(line) = line else { break };
        let msg: Value = serde_json::from_str(&line).unwrap_or_default();
        if msg["type"] == "user" {
            let _ = std::fs::write(dir.join("model-called"), "");
            return 7;
        }
        let id = &msg["request_id"];
        match msg["request"]["subtype"].as_str() {
            Some("initialize") if in_folder => answer(id, folder_init(&cwd)),
            Some("initialize") => answer(
                id,
                json!({"commands": [], "account": {"subscriptionType": "max", "tokenSource": "claude.ai"}}),
            ),
            Some("get_usage") if msg["request"]["skip_behaviors"] == true => answer(
                id,
                json!({"subscription_type": "max", "rate_limits_available": true, "rate_limits": {
                    "five_hour": {"utilization": 94, "resets_at": "2100-01-01T00:00:00+00:00"},
                    "seven_day": {"utilization": 71, "resets_at": "2100-01-02T00:00:00Z"},
                    "seven_day_opus": null
                }, "behaviors": null}),
            ),
            _ => {}
        }
    }
    0
}

/// Claude Code's answer to `initialize` in folder `cwd` with the user's settings, as 2.1.319
/// gave it (its lines copied, a description cut short): built-in commands, one with another name,
/// and each command file of the folder (`.claude/commands/<name>.md`), named by its file and
/// described by its front matter with "(project)" after it.
fn folder_init(cwd: &std::path::Path) -> Value {
    let mut commands = vec![
        json!({"name": "code-review", "description": "Review the current diff, or a PR number/branch/path target, for correctness bugs", "argumentHint": "[low|medium|high|xhigh|max|ultra] [--fix] [--comment] [<pr#>|<branch>|<path>] [--max-findings <n>|all]", "aliases": ["review"], "builtin": true}),
        json!({"name": "context", "description": "Show current context usage", "argumentHint": "", "builtin": true}),
    ];
    let files = std::fs::read_dir(cwd.join(".claude").join("commands"))
        .into_iter()
        .flatten();
    for file in files.flatten() {
        let path = file.path();
        let (Some(name), Ok(text)) = (path.file_stem(), std::fs::read_to_string(&path)) else {
            continue;
        };
        let about = text
            .lines()
            .find_map(|l| l.strip_prefix("description:"))
            .map_or(String::new(), |d| d.trim().to_string());
        commands.push(
            json!({"name": name.to_string_lossy(), "description": format!("{about} (project)"), "argumentHint": ""}),
        );
    }
    json!({"commands": commands, "account": {"subscriptionType": "max", "tokenSource": "claude.ai"}})
}

/// How long a usage limit the fake Codex hits lasts: 2 h 05 min.
pub const LIMIT_SECS: u64 = 7_500;

/// Codex's own words for a usage limit, as it prints them: the time it lifts, in the machine's
/// local time, to the minute ("8:30 PM").
pub fn usage_limit() -> String {
    let at = chrono::Local::now() + chrono::Duration::seconds(LIMIT_SECS as i64);
    format!(
        "You've hit your usage limit. Visit https://chatgpt.com/codex/settings/usage to purchase \
         more credits or try again at {}.",
        at.format("%-I:%M %p")
    )
}

/// Codex's words for a limit of one model's own, as `usage_limit`.
pub fn model_limit(model: &str) -> String {
    usage_limit().replace("usage limit.", &format!("usage limit for {model}."))
}

/// The plan windows Codex's app server answers (0.166's `GetAccountRateLimitsResponse`): its
/// banked resets counted when the test wrote how many (`resets`), the windows back at zero once
/// one was spent (`was-reset`).
fn rate_limits(id: &Value, dir: &std::path::Path) -> Value {
    let used = if dir.join("was-reset").exists() {
        0
    } else {
        42
    };
    let credits = std::fs::read_to_string(dir.join("resets"))
        .ok()
        .and_then(|n| n.trim().parse::<u64>().ok())
        .map_or(
            Value::Null,
            |n| json!({"availableCount": n, "credits": null}),
        );
    json!({"id": id, "result": {"ordinaryUsageAllowed": true, "rateLimits": {
        "limitId": "codex", "limitName": null,
        "primary": {"usedPercent": used, "windowDurationMins": 300, "resetsAt": 4_102_444_800u64},
        "secondary": {"usedPercent": 7, "windowDurationMins": 10080, "resetsAt": 4_102_444_800u64},
        "planType": "pro"
    }, "rateLimitsByLimitId": null, "rateLimitResetCredits": credits, "accountId": null,
    "rateLimitUpsell": null}})
}

/// `account/rateLimitResetCredit/consume`, as Codex 0.166 answers it: the outcome the test
/// wrote (`reset-outcome`: `reset` by default, or an `error`), each key recorded (`consumed`);
/// a reset spends one from the reserve and brings the windows back to zero.
fn consume(id: &Value, msg: &Value, dir: &std::path::Path) -> Value {
    let key = msg["params"]["idempotencyKey"].as_str().unwrap_or_default();
    let mut keys = std::fs::read_to_string(dir.join("consumed")).unwrap_or_default();
    keys.push_str(key);
    keys.push('\n');
    let _ = std::fs::write(dir.join("consumed"), keys);
    let outcome = std::fs::read_to_string(dir.join("reset-outcome"))
        .map(|o| o.trim().to_string())
        .unwrap_or_else(|_| "reset".into());
    if outcome == "error" {
        return json!({"id": id, "error": {"code": -32603,
            "message": "failed to consume rate limit reset: backend unavailable"}});
    }
    if outcome == "reset" {
        let left = std::fs::read_to_string(dir.join("resets"))
            .ok()
            .and_then(|n| n.trim().parse::<u64>().ok())
            .unwrap_or(0);
        let _ = std::fs::write(dir.join("resets"), left.saturating_sub(1).to_string());
        let _ = std::fs::write(dir.join("was-reset"), "");
    }
    json!({"id": id, "result": {"outcome": outcome}})
}

fn codex(args: &[String]) -> i32 {
    if std::env::var_os("OPENAI_API_KEY").is_some()
        || std::env::var_os("CODEX_API_KEY").is_some()
        || std::env::var_os("CODEX_HOME").is_none()
    {
        return 3;
    }
    let (dir, auth) = auth_of("CODEX_HOME", "chatgpt");
    match args.first().map(String::as_str) {
        Some("login") => {
            if auth == "chatgpt" {
                eprintln!("Logged in using ChatGPT");
            } else {
                eprintln!("Logged in using an API key - sk-proj-***ABCD");
            }
            0
        }
        // An account on an API key is never run.
        Some("app-server") if auth != "chatgpt" => {
            let _ = std::fs::write(dir.join("launched"), "");
            6
        }
        Some("app-server") if image::wanted(args) => image::app_server(&dir),
        Some("app-server") => work::app_server(args, &dir),
        _ => 2,
    }
}
