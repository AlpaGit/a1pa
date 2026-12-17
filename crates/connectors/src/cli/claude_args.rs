//! How Claude Code is started: its arguments, the environment it gets, its status's JSON.
//!
//! Flags (verified with `claude --help`, 2.1.319): `-p` with `stream-json` in and out, partial
//! messages, our MCP server (`--mcp-config`). An auxiliary call starts a fresh session with
//! `--no-session-persistence` and uses its own prompt (`--system-prompt-file`).
//!
//! A chat (no folder): `--tools ""` (none of its own), our MCP server only
//! (`--strict-mcp-config`), `--permission-mode dontAsk` with only our tools allowed,
//! `--setting-sources ""` (no user settings), and no hook at all (`disableAllHooks`, which also
//! holds for hooks of settings that still load). `ENABLE_CLAUDEAI_MCP_SERVERS=false` keeps out
//! the connectors of the user's claude.ai account, which `--strict-mcp-config` does not cover.
//!
//! A conversation linked to folders runs Claude Code as a coding agent: its own tools, in the
//! first folder (the working directory) and the others (`--add-dir`), with the user's own setup
//! (settings, CLAUDE.md, hooks, MCP servers, claude.ai connectors), its task list on every
//! model (a rule naming `TaskCreate`), the mode's
//! `--permission-mode`, and every prompt sent to us (`--permission-prompt-tool stdio`,
//! `claude_ask`), `AskUserQuestion` too: its questions show as the conversation's question cards,
//! and their answers go back in its input.
//!
//! A turn goes on the conversation's own session
//! (`native_args`): saved, a new one under an id of ours (`--session-id`) or the one before
//! resumed (`--resume`), Claude Code's own system prompt with the user's instructions after it
//! (`--append-system-prompt-file`), and its own auto-compaction, which asks nothing.

use std::path::Path;

use alpaa_core::{Ask, Mode, Native, Work};
use serde_json::{Value, json};

use super::claude_stream::PREFIX;
use super::{AccountStatus, SERVER};

/// Settings of our own, over whatever settings still load: no hook runs.
const SETTINGS: &str = r#"{"disableAllHooks":true}"#;

/// The task tool a coding call's rules name, which gives it Claude Code's task list on every
/// model (`with_head`).
const TASKS: &str = "TaskCreate";

/// Enforce the selected execution surface after account arguments. Project instructions still
/// load from the actual working directory; their hooks and MCP servers do not become tools.
pub(crate) fn python_only(line: &mut Vec<String>, mcp: Option<&str>) {
    const FLAGS: &[&str] = &[
        "--tools",
        "--setting-sources",
        "--settings",
        "--allowedTools",
        "--allowed-tools",
        "--permission-mode",
        "--permission-prompt-tool",
        "--plugin-dir",
        "--strict-mcp-config",
        "--mcp-config",
    ];
    let mut at = 0;
    while at < line.len() {
        let flag = line[at]
            .split_once('=')
            .map_or(line[at].as_str(), |(f, _)| f);
        if FLAGS.contains(&flag) {
            let value = flag != "--strict-mcp-config" && !line[at].contains('=');
            line.remove(at);
            if value && at < line.len() {
                line.remove(at);
            }
        } else {
            at += 1;
        }
    }
    // Owned fixed arguments form this call's command line, rather than editing user settings.
    line.extend([
        "--tools".into(),
        String::new(),
        "--strict-mcp-config".into(),
        "--mcp-config".into(),
        json!({"mcpServers":{SERVER:{"type":"http","url":mcp,"alwaysLoad":true}}}).to_string(),
        "--setting-sources".into(),
        "user,project,local".into(),
        "--settings".into(),
        SETTINGS.into(),
        "--permission-mode".into(),
        "dontAsk".into(),
        "--allowedTools".into(),
        format!("{PREFIX}{}", "python"),
    ]);
}

/// Enforces Full access after custom account arguments, including the equals form.
pub(crate) fn full_access(line: &mut Vec<String>) {
    let mut at = 0;
    while at < line.len() {
        if line[at] == "--permission-mode" {
            line.remove(at);
            if at < line.len() {
                line.remove(at);
            }
        } else if line[at].starts_with("--permission-mode=") {
            line.remove(at);
        } else {
            at += 1;
        }
    }
    line.extend(["--permission-mode".into(), "bypassPermissions".into()]);
}

/// Claude Code's permission mode for a mode: `plan` reads and proposes, changing nothing (its
/// plan mode, code.claude.com, Permission modes); Manual asks before edits,
/// commands and the network (reads in the folders go); `acceptEdits` lets edits and common file
/// commands in the folders go; `auto` lets its classifier approve the rest (an ask rule, or
/// repeated blocks, still asks); `bypassPermissions` asks nothing, but what Claude Code still
/// asks then (an ask rule of the user's, a setting that turns bypass off) comes to us.
pub(crate) fn permission_mode(mode: Mode) -> &'static str {
    match mode {
        Mode::Plan => "plan",
        Mode::Supervised => "default",
        Mode::Edits => "acceptEdits",
        Mode::Auto => "auto",
        Mode::Full => "bypassPermissions",
    }
}

/// The arguments of a read of the account's state through the control protocol: no model, no
/// tool, no MCP server, no setting of the user's, no hook, nothing saved. It waits for control
/// requests on its input and ends when the input closes.
pub(crate) fn probe() -> Vec<String> {
    let mut out = PROBE.map(String::from).to_vec();
    out.extend(["--setting-sources".into(), String::new()]);
    out
}

/// What every read of Claude Code's state starts with: the control protocol, no tool, no MCP
/// server, no hook, nothing saved.
const PROBE: [&str; 14] = [
    "-p",
    "--input-format",
    "stream-json",
    "--output-format",
    "stream-json",
    "--verbose",
    "--no-session-persistence",
    "--tools",
    "",
    "--strict-mcp-config",
    "--mcp-config",
    r#"{"mcpServers":{}}"#,
    "--settings",
    SETTINGS,
];

/// The arguments of a read of the commands Claude Code announces in a conversation's folders,
/// started in the first (`extra`: the others, as a call adds them): the user's settings and the
/// folders' own load, as in a coding conversation's call, so its commands are the user's and
/// the folders' too; still no model, no tool, no MCP server, no hook, nothing saved.
pub(crate) fn probe_in(extra: &[std::path::PathBuf]) -> Vec<String> {
    // Allocated: the command line, once per read. No `--setting-sources`: every source loads.
    let mut out = PROBE.map(String::from).to_vec();
    for dir in extra {
        out.extend(["--add-dir".into(), dir.display().to_string()]);
    }
    out
}

/// The arguments of one call; `work`: a conversation linked to folders, where Claude Code's own
/// tools work beside ours.
pub(crate) fn args(
    model: &str,
    effort: Option<&str>,
    prompt: &Path,
    mcp: Option<&str>,
    work: Option<&Work>,
) -> Vec<String> {
    with_head(head(model, effort, prompt), mcp, work)
}

/// The arguments of one call: on the conversation's own session
/// (`native`: the one to resume, or a new one under an id drawn here), else a fresh session
/// with our system prompt in `prompt`.
pub(crate) fn call_args(
    ask: &Ask,
    native: Option<&Native>,
    prompt: &Path,
    mcp: Option<&str>,
    work: Option<&Work>,
) -> Vec<String> {
    let (model, effort) = (ask.pick.model.as_str(), ask.pick.effort.as_deref());
    let Some(native) = native else {
        return args(model, effort, prompt, mcp, work);
    };
    // A resumed session lends its id. Only a new session needs a UUID string.
    let generated;
    let id = match native.resume.as_deref() {
        Some(id) => id,
        None => {
            generated = super::claude_session::new_id();
            &generated
        }
    };
    // A fork goes on a copy of the session under an id of its own (`--fork-session`).
    let forked = (native.fork && native.resume.is_some()).then(super::claude_session::new_id);
    let own = Own {
        id,
        resume: native.resume.is_some(),
        fork: forked.as_deref(),
        append: (!ask.system.trim().is_empty()).then_some(prompt),
    };
    native_args(model, effort, &own, mcp, work)
}

/// The conversation's own session a call goes on with.
pub(crate) struct Own<'a> {
    pub id: &'a str,
    /// The session is resumed (else a new one starts under `id`).
    pub resume: bool,
    /// Resumed as a copy under this new id, the session `id` left as it is.
    pub fork: Option<&'a str>,
    /// The user's instructions, after Claude Code's own prompt.
    pub append: Option<&'a Path>,
}

/// The arguments of a call on the conversation's own session (`Own`); the
/// rest as `args`.
pub(crate) fn native_args(
    model: &str,
    effort: Option<&str>,
    own: &Own<'_>,
    mcp: Option<&str>,
    work: Option<&Work>,
) -> Vec<String> {
    let mut head: Vec<String> = STREAM.map(String::from).to_vec();
    let session = if own.resume {
        "--resume"
    } else {
        "--session-id"
    };
    head.extend([session.into(), own.id.into()]);
    // Claude Code takes a new session's id beside `--resume` only with `--fork-session`.
    if let (true, Some(new)) = (own.resume, own.fork) {
        head.extend(["--fork-session".into(), "--session-id".into(), new.into()]);
    }
    if let Some(append) = own.append {
        head.extend([
            "--append-system-prompt-file".into(),
            append.display().to_string(),
        ]);
    }
    model_and_effort(&mut head, model, effort);
    with_head(head, mcp, work)
}

/// Whether Claude Code's words say the session to resume is not there (another account's, its
/// files gone).
pub(crate) fn session_gone(said: &str) -> bool {
    said.contains("No conversation found with session ID")
}

/// The rest of a call's arguments after `out`, its head.
fn with_head(mut out: Vec<String>, mcp: Option<&str>, work: Option<&Work>) -> Vec<String> {
    // Loaded upfront: with its own tools, ToolSearch among them, Claude Code defers every MCP
    // tool behind it (the model sees its name alone) unless its server is marked `alwaysLoad`,
    // which also makes the call wait for the server's tools before the first prompt
    // (code.claude.com/docs/en/mcp, "Exempt a server from deferral", read 2026-11-09). Ours are
    // few, fixed, and needed on every turn: journal recall, the goal, the skills.
    let servers = match mcp {
        Some(url) => {
            json!({"mcpServers": {SERVER: {"type": "http", "url": url, "alwaysLoad": true}}})
        }
        None => json!({"mcpServers": {}}),
    };
    let allowed = if mcp.is_some() {
        format!("{PREFIX}*")
    } else {
        String::new()
    };
    let Some(work) = work else {
        out.extend([
            "--tools".into(),
            String::new(),
            "--strict-mcp-config".into(),
            "--mcp-config".into(),
            servers.to_string(),
        ]);
        out.extend([
            "--permission-mode".into(),
            "dontAsk".into(),
            "--allowedTools".into(),
            allowed,
            "--setting-sources".into(),
            String::new(),
            "--settings".into(),
            SETTINGS.into(),
        ]);
        return out;
    };
    // Its own tools (the default set), the user's MCP servers beside ours, the user's settings.
    out.extend(["--mcp-config".into(), servers.to_string()]);
    // Its task list (docs/CONNECTORS.md §6.17): from 2.1.268 on, Claude Code leaves its task
    // tools out on the models newer than those its docs list, unless a rule names one of them
    // (code.claude.com/docs/en/tools-reference, "Task tool availability", read 2026-11-12). They
    // never ask, so the rule changes no permission, and a deny rule of the user's still wins.
    // Owned: the arguments the process is spawned with, two short words once per call.
    out.extend(["--allowedTools".into(), TASKS.into()]);
    // Never asked about: ours only read the memory, and the files a message names are read
    // where a1pa keeps them, outside the conversation's folders.
    out.extend(mcp.is_some().then_some(allowed));
    out.extend(work.kept().map(read_rule));
    // The server of a1pa's conversations, if the user tied Claude Code to it: none of its tools
    // in a1pa's own calls (they would read other conversations, and write in their own).
    out.extend([
        "--disallowedTools".into(),
        format!("mcp__{}", super::OUTSIDE),
    ]);
    let mode = permission_mode(work.mode);
    out.extend(["--permission-mode".into(), mode.into()]);
    if work.mode == Mode::Full {
        out.push("--allow-dangerously-skip-permissions".into());
    }
    out.extend(["--permission-prompt-tool".into(), "stdio".into()]);
    // a1pa's skills, a plugin for this call only: nothing is written in the user's settings.
    if let Some(skills) = work.skills() {
        out.extend(["--plugin-dir".into(), skills.display().to_string()]);
    }
    for dir in work.extra() {
        out.extend(["--add-dir".into(), dir.display().to_string()]);
    }
    // A stranger's code not let run yet: the user's own settings only, never the hooks the
    // folders' settings would run.
    if work.stranger() {
        out.extend(["--setting-sources".into(), "user".into()]);
    }
    out
}

/// The rule that lets Claude Code's own tools read in `dir` without asking: an absolute path,
/// written with two slashes and in its POSIX form (code.claude.com, permissions, read
/// 2026-11-09: Windows's `C:\Users\alice` is matched as `/c/Users/alice`). Allocated: an
/// argument of the command line.
fn read_rule(dir: &Path) -> String {
    let path = dir.display().to_string().replace('\\', "/");
    let posix = match path.as_bytes() {
        [drive, b':', ..] if drive.is_ascii_alphabetic() => {
            format!("/{}{}", drive.to_ascii_lowercase() as char, &path[2..])
        }
        _ => path,
    };
    format!("Read(/{}/**)", posix.trim_end_matches('/'))
}

/// Settings of ours added to a coding agent's (hooks join those of the user's settings, never
/// replace them): a `PreToolUse` hook on `Bash` that repairs a long command (docs/CONNECTORS.md
/// §6.10), `program` run by Git Bash with `HOOK_ARG`.
pub(crate) fn hook_settings(program: &Path) -> [String; 2] {
    // Git Bash reads a Windows path with forward slashes; a quote in it is closed and reopened.
    let path = program
        .display()
        .to_string()
        .replace('\\', "/")
        .replace('\'', r"'\''");
    let command = format!("'{path}' {}", super::HOOK_ARG);
    let settings = json!({"hooks": {"PreToolUse": [{
        "matcher": "Bash",
        "hooks": [{"type": "command", "command": command, "shell": "bash"}],
    }]}});
    ["--settings".into(), settings.to_string()]
}

/// The conversation's speed, in the settings of the call's own (`fastMode`, flag settings: above
/// the user's, so a fast mode the user turned on in Claude Code does not run a conversation that
/// chose the normal speed, and the opt-in that `-p` needs, code.claude.com/docs/en/fast-mode,
/// read 2026-11-09). Joined to the call's settings when it has some: one `--settings` only.
pub(crate) fn fast_mode(line: &mut Vec<String>, speed: Option<&str>) {
    let fast = speed == Some(alpaa_core::FAST);
    let at = line.iter().rposition(|a| a == "--settings").map(|k| k + 1);
    let mut settings = at
        .and_then(|k| line.get(k))
        .and_then(|s| serde_json::from_str::<Value>(s).ok())
        .filter(Value::is_object)
        .unwrap_or_else(|| json!({}));
    settings["fastMode"] = json!(fast);
    // Allocated: the call's command line owns its arguments (one short JSON object).
    match at.filter(|&k| k < line.len()) {
        Some(k) => line[k] = settings.to_string(),
        None => line.extend(["--settings".into(), settings.to_string()]),
    }
}

/// The stream every call reads and writes.
const STREAM: [&str; 7] = [
    "-p",
    "--input-format",
    "stream-json",
    "--output-format",
    "stream-json",
    "--verbose",
    "--include-partial-messages",
];

/// What an auxiliary call starts with: the stream, a fresh session, our system prompt,
/// the model.
fn head(model: &str, effort: Option<&str>, prompt: &Path) -> Vec<String> {
    // Allocated: the command line, once per call.
    let mut out: Vec<String> = STREAM.map(String::from).to_vec();
    out.extend([
        "--no-session-persistence".into(),
        "--system-prompt-file".into(),
        prompt.display().to_string(),
    ]);
    model_and_effort(&mut out, model, effort);
    out
}

fn model_and_effort(out: &mut Vec<String>, model: &str, effort: Option<&str>) {
    out.extend(["--model".into(), model.to_string()]);
    if let Some(effort) = effort {
        out.extend(["--effort".into(), effort.to_string()]);
    }
}

/// What `claude auth status --json` says; `None`: not that JSON.
///
/// `ApiKey` stops the account's calls, so it is said only of a method that names a key (a
/// Console login, a key or its helper); a method this does not know, with no plan, is
/// `Unknown` and the account runs: a newer CLI must never lock its owner out.
pub(crate) fn status(stdout: &str) -> Option<AccountStatus> {
    let v: Value = serde_json::from_str(stdout.trim()).ok()?;
    let logged_in = v["loggedIn"].as_bool()?;
    let method = v["authMethod"].as_str().unwrap_or("none");
    let plan = v["subscriptionType"].as_str().map(str::to_string);
    let lower = method.to_ascii_lowercase();
    Some(match (logged_in, method) {
        (false, _) | (_, "none") => AccountStatus::SignedOut,
        (true, "claude.ai" | "oauth-token") => AccountStatus::SignedIn { plan },
        _ if ["console", "api", "key"].iter().any(|w| lower.contains(w)) => AccountStatus::ApiKey,
        _ if plan.is_some() => AccountStatus::SignedIn { plan },
        _ => AccountStatus::Unknown(format!("signed in by {method}")),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The hook runs a1pa's binary through Git Bash: its path with forward slashes, quoted, a
    /// quote in it closed and reopened.
    #[test]
    fn the_long_command_hook_names_a1pa_for_git_bash() {
        let [flag, json] = hook_settings(Path::new(r"C:\Users\O'Neil\a1pa\a1pa.exe"));
        assert_eq!(flag, "--settings");
        let v: Value = serde_json::from_str(&json).unwrap();
        let entry = &v["hooks"]["PreToolUse"][0];
        assert_eq!(entry["matcher"], "Bash");
        let hook = &entry["hooks"][0];
        assert_eq!(hook["type"], "command");
        assert_eq!(hook["shell"], "bash");
        assert_eq!(
            hook["command"],
            format!(
                r"'C:/Users/O'\''Neil/a1pa/a1pa.exe' {}",
                super::super::HOOK_ARG
            )
        );
    }

    /// The conversation's speed goes in the call's own settings, joined to those it has (a
    /// chat's, the hook's), else in settings of its own; normal says so, over the user's.
    #[test]
    fn fast_mode_joins_the_calls_settings() {
        let settings = |line: &[String]| -> Vec<Value> {
            line.windows(2)
                .filter(|w| w[0] == "--settings")
                .map(|w| serde_json::from_str(&w[1]).unwrap())
                .collect()
        };
        let mut chat = args("opus", None, Path::new("s"), None, None);
        fast_mode(&mut chat, Some(alpaa_core::FAST));
        assert_eq!(
            settings(&chat),
            [json!({"disableAllHooks": true, "fastMode": true})]
        );
        let mut coding = args("opus", None, Path::new("s"), None, Some(&work(Mode::Full)));
        fast_mode(&mut coding, None);
        assert_eq!(settings(&coding), [json!({"fastMode": false})]);
        let mut hooked = coding.clone();
        hooked.truncate(hooked.len() - 2);
        hooked.extend(hook_settings(Path::new("a1pa.exe")));
        fast_mode(&mut hooked, Some(alpaa_core::FAST));
        let one = settings(&hooked);
        assert_eq!(one.len(), 1, "one --settings: {hooked:?}");
        assert_eq!(one[0]["fastMode"], true);
        assert_eq!(one[0]["hooks"]["PreToolUse"][0]["matcher"], "Bash");
    }

    #[test]
    fn statuses() {
        let out = r#"{"loggedIn": true, "authMethod": "claude.ai", "apiProvider": "firstParty", "subscriptionType": "max", "planTier": "max_20x"}"#;
        assert_eq!(
            status(out),
            Some(AccountStatus::SignedIn {
                plan: Some("max".into())
            })
        );
        assert_eq!(
            status(r#"{"loggedIn": false, "authMethod": "none"}"#),
            Some(AccountStatus::SignedOut)
        );
        assert_eq!(
            status(r#"{"loggedIn": true, "authMethod": "console"}"#),
            Some(AccountStatus::ApiKey)
        );
        assert_eq!(
            status(r#"{"loggedIn": true, "authMethod": "apiKeyHelper"}"#),
            Some(AccountStatus::ApiKey)
        );
        assert_eq!(
            status(
                r#"{"loggedIn": true, "authMethod": "claude-subscription", "subscriptionType": "pro"}"#
            ),
            Some(AccountStatus::SignedIn {
                plan: Some("pro".into())
            }),
            "a method it does not know, with a plan"
        );
        assert!(
            matches!(
                status(r#"{"loggedIn": true, "authMethod": "sso"}"#),
                Some(AccountStatus::Unknown(_))
            ),
            "nor a plan: unknown, and the account runs"
        );
        assert_eq!(status("error"), None);
    }

    #[test]
    fn arguments() {
        let a = args(
            "opus",
            Some("high"),
            Path::new("sys.txt"),
            Some("http://127.0.0.1:9/mcp"),
            None,
        );
        let at = |flag: &str| a[a.iter().position(|x| x == flag).unwrap() + 1].clone();
        assert_eq!(at("--system-prompt-file"), "sys.txt");
        assert_eq!(at("--effort"), "high");
        assert_eq!(at("--tools"), "");
        assert_eq!(at("--allowedTools"), "mcp__a1pa__*");
        let servers: Value = serde_json::from_str(&at("--mcp-config")).unwrap();
        assert_eq!(
            servers["mcpServers"]["a1pa"]["url"],
            "http://127.0.0.1:9/mcp"
        );
        assert!(a.contains(&"--no-session-persistence".to_string()));
        assert_eq!(at("--setting-sources"), "");
        let settings: Value = serde_json::from_str(&at("--settings")).unwrap();
        assert_eq!(settings["disableAllHooks"], true, "no hook runs");
        assert!(
            !a.iter().any(|x| x == "--permission-prompt-tool"),
            "a chat asks nothing"
        );
        let none = args("haiku", None, Path::new("s"), None, None);
        assert!(!none.contains(&"--effort".to_string()));
        assert_eq!(
            none[none.iter().position(|x| x == "--allowedTools").unwrap() + 1],
            ""
        );
        assert_eq!(PREFIX, format!("mcp__{SERVER}__"));
    }

    fn work(mode: Mode) -> Work {
        Work::new(
            vec!["D:/proj".into(), "D:/lib".into(), "D:/docs".into()],
            mode,
        )
        .unwrap()
    }

    /// a1pa's skills reach a coding agent as a plugin for the call; a chat gets none.
    #[test]
    fn a_coding_agent_loads_a1pas_skills_for_the_call() {
        let skilled = work(Mode::Full).with_skills(r"D:\a1pa\skills\0f\a1pa".into());
        let a = args("opus", None, Path::new("p"), None, Some(&skilled));
        let at = a
            .iter()
            .position(|x| x == "--plugin-dir")
            .expect("the plugin");
        assert_eq!(a[at + 1], r"D:\a1pa\skills\0f\a1pa");
        let plain = args("opus", None, Path::new("p"), None, Some(&work(Mode::Full)));
        assert!(!plain.iter().any(|x| x == "--plugin-dir"));
    }

    #[test]
    fn a_coding_agent_reads_the_files_a1pa_keeps_without_asking() {
        let kept = work(Mode::Supervised).reading(r"D:\a1pa\files".into());
        let a = args(
            "opus",
            None,
            Path::new("s"),
            Some("http://x/mcp"),
            Some(&kept),
        );
        let at = a.iter().position(|x| x == "--allowedTools").unwrap();
        assert_eq!(a[at + 1], TASKS);
        assert_eq!(a[at + 2], "mcp__a1pa__*");
        assert_eq!(a[at + 3], "Read(//d/a1pa/files/**)");
        assert!(
            a[at + 4].starts_with("--"),
            "the rules end at the next flag"
        );
        assert_eq!(
            read_rule(Path::new("/home/u/.local/share/a1pa/files/")),
            "Read(//home/u/.local/share/a1pa/files/**)"
        );
    }

    #[test]
    fn a_conversation_in_folders_works_with_its_own_tools() {
        let a = args(
            "opus",
            None,
            Path::new("sys.txt"),
            Some("http://127.0.0.1:9/mcp"),
            Some(&work(Mode::Full)),
        );
        let at = |flag: &str| a[a.iter().position(|x| x == flag).unwrap() + 1].clone();
        let has = |flag: &str| a.iter().any(|x| x == flag);
        assert_eq!(
            at("--system-prompt-file"),
            "sys.txt",
            "our prompt, word for word"
        );
        assert!(has("--no-session-persistence"), "a fresh session each turn");
        assert!(!has("--tools"), "its own tools, the default set");
        assert!(!has("--strict-mcp-config"), "the user's MCP servers too");
        assert!(!has("--setting-sources"), "the user's settings, CLAUDE.md");
        assert!(!has("--settings"), "the user's hooks");
        let servers: Value = serde_json::from_str(&at("--mcp-config")).unwrap();
        assert_eq!(
            servers["mcpServers"]["a1pa"]["url"],
            "http://127.0.0.1:9/mcp"
        );
        let rules = a.iter().position(|x| x == "--allowedTools").unwrap();
        assert_eq!(
            a[rules + 1..rules + 3],
            [TASKS, "mcp__a1pa__*"],
            "its task list on every model, and ours never ask"
        );
        assert_eq!(
            at("--disallowedTools"),
            format!("mcp__{}", super::super::OUTSIDE),
            "its questions come to the cards, a1pa's own conversations' server never"
        );
        assert_eq!(at("--permission-mode"), "bypassPermissions");
        assert!(has("--allow-dangerously-skip-permissions"));
        assert_eq!(at("--permission-prompt-tool"), "stdio");
        let dirs: Vec<&str> = a
            .windows(2)
            .filter(|w| w[0] == "--add-dir")
            .map(|w| w[1].as_str())
            .collect();
        assert_eq!(dirs, ["D:/lib", "D:/docs"], "the first folder is the cwd");
    }

    #[test]
    fn each_mode_has_its_permission_mode() {
        let modes: Vec<(String, bool)> = Mode::ALL
            .iter()
            .map(|m| {
                let a = args("opus", None, Path::new("s"), None, Some(&work(*m)));
                let at = |flag: &str| a[a.iter().position(|x| x == flag).unwrap() + 1].clone();
                assert_eq!(
                    at("--permission-prompt-tool"),
                    "stdio",
                    "every mode's prompts come to us"
                );
                let rules = a.iter().position(|x| x == "--allowedTools").unwrap();
                assert_eq!(
                    a[rules + 1..rules + 3],
                    [TASKS, "--disallowedTools"],
                    "no server of ours: only the rule that gives it its task list"
                );
                let bypass = a
                    .iter()
                    .any(|x| x == "--allow-dangerously-skip-permissions");
                (at("--permission-mode"), bypass)
            })
            .collect();
        let modes: Vec<(&str, bool)> = modes.iter().map(|(m, b)| (m.as_str(), *b)).collect();
        assert_eq!(
            modes,
            [
                ("plan", false),
                ("default", false),
                ("acceptEdits", false),
                ("auto", false),
                ("bypassPermissions", true)
            ]
        );
    }

    #[test]
    fn a_probe_starts_nothing_of_the_users() {
        let p = probe();
        let at = |flag: &str| p[p.iter().position(|x| x == flag).unwrap() + 1].clone();
        assert_eq!(at("--input-format"), "stream-json");
        assert_eq!(at("--tools"), "");
        assert!(p.contains(&"--strict-mcp-config".to_string()));
        let servers: Value = serde_json::from_str(&at("--mcp-config")).unwrap();
        assert_eq!(servers, json!({"mcpServers": {}}));
        assert_eq!(at("--setting-sources"), "");
        let settings: Value = serde_json::from_str(&at("--settings")).unwrap();
        assert_eq!(settings["disableAllHooks"], true);
        assert!(p.contains(&"--no-session-persistence".to_string()));
        assert!(
            !p.iter()
                .any(|a| a == "--model" || a == "--system-prompt-file"),
            "no model to call"
        );
    }
}
