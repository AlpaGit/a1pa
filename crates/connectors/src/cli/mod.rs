//! Account connectors: the official CLIs, driven locally (docs/CONNECTORS.md §1.2).
//!
//! The CLI owns the login and its own agent loop; we never read or copy its credentials. Each
//! call is a fresh session, with our system prompt and our tools (through the local MCP server).
//! A chat runs in a scratch directory with only our tools; a conversation linked to folders runs
//! in its first folder with the CLI's own tools too, in its mode, and the CLI's approvals go to
//! the user (docs/CONNECTORS.md §6). Its environment is stripped of every API key and provider
//! variable, so an account never turns into API billing in silence, and points the CLI at the
//! account's own config dir, so several accounts of one kind live side by side. Before its
//! first call, an account's status is checked: one signed in with an API key does not run.

mod account;
pub mod answer;
pub(crate) mod asking;
pub(crate) mod claude;
mod claude_args;
mod claude_ask;
mod claude_env;
mod claude_jobs;
mod claude_limits;
mod claude_session;
mod claude_stream;
pub(crate) mod codex;
mod codex_app;
mod codex_app_stream;
mod codex_args;
mod codex_home;
pub(crate) mod codex_limits;
mod elicit;
pub mod manifest;
pub(crate) mod offer;
pub(crate) mod plan;
mod probe;
pub(crate) mod process;
mod question;
pub(crate) mod words;

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use alpaa_core::Work;
use serde_json::Value;

use crate::platform;

/// The name our MCP server goes by, for both CLIs (and so in the tool names they show models).
pub(crate) const SERVER: &str = "a1pa";

/// What the model is told of an action the user declined, and what the journal keeps of it:
/// the words coding agents give their models for it.
pub(crate) const DECLINED: &str = "User declined tool execution.";

/// What the model is told of an action the user declined, and the journal keeps, by how they
/// did: their button, or a message instead (`alpaa_core::ANSWERED`, its words after it where a
/// connector can say them).
pub(crate) fn refusal(decision: alpaa_core::Decision) -> &'static str {
    match decision {
        alpaa_core::Decision::Answered => alpaa_core::ANSWERED,
        _ => DECLINED,
    }
}

/// Why a work cannot start, naming the first of its folders that is not one (gone, renamed, a
/// drive not there); None: they all are. The call is an outage, asked again: a drive comes back,
/// and the user sees why it waits meanwhile.
pub(crate) async fn missing_folder(work: &Work) -> Option<String> {
    for folder in work.folders() {
        let there = tokio::fs::metadata(folder).await.is_ok_and(|m| m.is_dir());
        if !there {
            return Some(format!("The folder {} cannot be opened.", folder.display()));
        }
    }
    None
}

/// One account of a CLI connector.
#[derive(Clone, Debug)]
pub struct CliConfig {
    /// The CLI's executable, as the user set it (a path, or a name looked up on the PATH when
    /// the CLI starts); `None`: the CLI's own name, found on the PATH or where it installs.
    pub bin: Option<PathBuf>,
    /// Arguments of the user's own, after a call's (Claude Code's turn, Codex's app server).
    pub args: Vec<String>,
    /// Variables of the user's own, set last in every run of the CLI (a status, a login, a
    /// read of the plan, a call): they win over the app's and over a1pa's.
    pub env: Vec<(String, String)>,
    /// The account's own config dir (`CLAUDE_CONFIG_DIR`, `CODEX_HOME`): its login lives there.
    pub config_dir: PathBuf,
    /// The CLI's own folder, whose setup an account in a folder of its own shares (Codex:
    /// `codex_home`); None: it has none to share, or it is that folder.
    pub shared: Option<PathBuf>,
    /// The shell its coding agent runs commands in, on Windows (docs/CONNECTORS.md §6.10).
    pub shell: Shell,
}

/// The shell a coding agent runs its commands in, on Windows (docs/CONNECTORS.md §6.10): Bash
/// by default, PowerShell if the user picks it. Elsewhere the CLI's own shell.
// Clone: each account's config carries the one the settings say.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Shell {
    /// Git Bash, when the user keeps Bash and one is on the machine: the agent gets Bash alone.
    /// None: the CLI's own choice (PowerShell picked, or no Git Bash: it takes PowerShell).
    pub bash: Option<PathBuf>,
    /// The user picked PowerShell: Claude Code's PowerShell tool turned on.
    pub powershell: bool,
    /// The program that repairs long Bash commands (a `PreToolUse` hook): a1pa's own binary,
    /// run with `alpaa_engine::hook::ARG`. None: no hook.
    pub hook: Option<PathBuf>,
}

/// The first argument that makes a1pa's binary the hook that repairs long Bash commands.
pub const HOOK_ARG: &str = "--a1pa-bash-hook";
/// The folder that hook writes long commands to: one per call, removed when it ends.
pub const HOOK_DIR: &str = "A1PA_HOOK_DIR";

/// The MCP server of a1pa's conversations for agents started outside it (`alpaa_engine::outside`),
/// as the user ties a CLI to it: never one of a1pa's own calls' servers (they would read other
/// conversations, and write in their own).
pub const OUTSIDE: &str = "a1pa-conversations";

/// Set in the environment of every CLI a1pa runs: a server of the conversations a CLI of a1pa's
/// starts anyway (one that hands it its environment) offers it no tool.
pub const INSIDE: &str = "A1PA_INSIDE";

impl CliConfig {
    /// The app's environment with the user's own variables over it, as a call of this account
    /// has them: what its program's `--version` runs in (`answer`).
    pub fn users_env(&self) -> Vec<(OsString, OsString)> {
        self.with_users(platform::vars_os())
    }

    /// Its coding agent's shell (docs/CONNECTORS.md §6.10).
    pub fn with_shell(mut self, shell: Shell) -> CliConfig {
        self.shell = shell;
        self
    }

    pub fn new(config_dir: impl Into<PathBuf>) -> CliConfig {
        CliConfig {
            bin: None,
            args: Vec::new(),
            env: Vec::new(),
            config_dir: config_dir.into(),
            shared: None,
            shell: Shell::default(),
        }
    }

    /// How the user changed the CLI's start: its program (None: the CLI's own), arguments
    /// and variables of their own.
    pub fn launched(
        mut self,
        program: Option<PathBuf>,
        args: Vec<String>,
        env: Vec<(String, String)>,
    ) -> CliConfig {
        self.bin = program;
        self.args = args;
        self.env = env;
        self
    }

    /// The program the account runs, as the user named it, else the CLI's own `name`: what a
    /// turn that cannot find it says.
    pub(crate) fn program(&self, name: &str) -> String {
        // Owned: the turn's failure carries it.
        self.bin
            .as_ref()
            .map_or_else(|| name.to_string(), |p| p.display().to_string())
    }

    /// The user's variables over `env`, a run's own: last, so theirs win.
    pub(crate) fn with_users(
        &self,
        mut env: Vec<(OsString, OsString)>,
    ) -> Vec<(OsString, OsString)> {
        for (k, v) in &self.env {
            // Replaced in place (any case on Windows, where names are), else added.
            let same = |n: &OsString| {
                let n = n.to_string_lossy();
                if cfg!(windows) {
                    n.eq_ignore_ascii_case(k)
                } else {
                    n == k.as_str()
                }
            };
            env.retain(|(n, _)| !same(n));
            // Owned: the run's environment owns its variables.
            env.push((OsString::from(k), OsString::from(v)));
        }
        env
    }

    /// `status` as the user's own variables leave it: a key or an endpoint they set themselves
    /// (a name beginning with one of `strip`, what a1pa takes out of the app's) is their choice
    /// of billing, so an account signed in by such a key is not held back for it.
    pub(crate) fn chosen(&self, status: AccountStatus, strip: &[&str]) -> AccountStatus {
        let theirs = self.env.iter().any(|(k, _)| {
            let k = k.to_ascii_uppercase();
            strip.iter().any(|s| k.starts_with(s))
        });
        match status {
            AccountStatus::ApiKey if theirs => AccountStatus::SignedIn { plan: None },
            other => other,
        }
    }

    /// Shares `shared`'s setup (its config, instructions, rules), the login aside.
    pub fn sharing(mut self, shared: Option<PathBuf>) -> CliConfig {
        self.shared = shared;
        self
    }
}

/// Whether an account is signed in, as its CLI's status command says (no model call).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AccountStatus {
    /// Signed in with the subscription; its plan, when the CLI tells it.
    SignedIn {
        plan: Option<String>,
    },
    SignedOut,
    /// Signed in with an API key: calls would be billed to it, so the account does not run.
    ApiKey,
    /// The CLI is not installed (or not where the settings say).
    Missing,
    /// The status command failed: why.
    Unknown(String),
}

/// Why an account in this status must not run a call (`Stop::Auth`: only its owner can act);
/// `None`: it may. `name` is the account's kind as people say it.
pub(crate) fn blocked(status: &AccountStatus, name: &str) -> Option<String> {
    match status {
        AccountStatus::ApiKey => Some(format!(
            "This {name} account is signed in with an API key, so its calls would be billed to \
             that key and not to the subscription: sign in again with the subscription."
        )),
        AccountStatus::SignedOut => {
            Some(format!("This {name} account is signed out: sign in again."))
        }
        AccountStatus::SignedIn { .. } | AccountStatus::Missing | AccountStatus::Unknown(_) => None,
    }
}

/// The official login, to run in the account's config dir: it opens the browser; the engine
/// polls `status()` until it says signed in.
#[derive(Clone, Debug)]
pub struct LoginCommand {
    pub program: PathBuf,
    pub args: Vec<String>,
    /// The whole environment it runs with (keys and provider variables stripped).
    pub env: Vec<(OsString, OsString)>,
}

impl LoginCommand {
    pub fn command(&self) -> std::process::Command {
        let mut cmd = std::process::Command::new(&self.program);
        cmd.args(&self.args)
            .env_clear()
            .envs(self.env.iter().map(|(k, v)| (k, v)));
        cmd
    }
}

/// An environment (`vars`: the app's own) without the variables starting with `strip` (any
/// case: Windows names are case-insensitive), with `set` added in place of theirs.
pub(crate) fn env_from(
    vars: impl Iterator<Item = (OsString, OsString)>,
    strip: &[&str],
    set: &[(&str, &OsStr)],
) -> Vec<(OsString, OsString)> {
    let mut out: Vec<(OsString, OsString)> = vars
        .filter(|(k, _)| {
            let k = k.to_string_lossy().to_ascii_uppercase();
            !strip.iter().any(|s| k.starts_with(s)) && !set.iter().any(|(name, _)| k == *name)
        })
        .collect();
    out.extend(
        set.iter()
            .map(|(k, v)| (OsString::from(k), v.to_os_string())),
    );
    out
}

/// A scratch directory for one call, removed with it.
pub(crate) struct Scratch {
    pub path: PathBuf,
}

impl Scratch {
    pub(crate) async fn new(kind: &str) -> std::io::Result<Scratch> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("a1pa-{kind}-{}-{n}", std::process::id()));
        tokio::fs::create_dir_all(&path).await?;
        Ok(Scratch { path })
    }
}

/// The folder a chat of `kind` works in, the same for every call and kept: empty, outside any
/// project (no project's settings reach it), and steady, as the CLI may name its working
/// directory in what it puts before our text (a folder per call would change every prefix).
pub(crate) async fn steady(kind: &str) -> std::io::Result<PathBuf> {
    let path = std::env::temp_dir().join(format!("a1pa-{kind}-chat"));
    tokio::fs::create_dir_all(&path).await?;
    Ok(path)
}

/// How often, and how far apart, a scratch directory still held is tried again (a tenth as far
/// apart in tests, where the process holding it ends at once, as long in all).
const SCRATCH_TRIES: u32 = if cfg!(test) { 200 } else { 20 };
const SCRATCH_PAUSE: Duration = if cfg!(test) {
    Duration::from_millis(25)
} else {
    Duration::from_millis(250)
};

impl Drop for Scratch {
    fn drop(&mut self) {
        // A few small files; the CLI that used them has exited or been killed. On Windows a
        // process of its tree can hold the directory a moment longer (seen live after a Codex
        // probe): it is tried again for a while, apart, so no directory stays behind.
        if gone(&self.path) {
            return;
        }
        let path = std::mem::take(&mut self.path);
        let tried = std::thread::Builder::new()
            .name("a1pa-scratch".into())
            .spawn(move || {
                for _ in 0..SCRATCH_TRIES {
                    std::thread::sleep(SCRATCH_PAUSE);
                    if gone(&path) {
                        return;
                    }
                }
                tracing::debug!("could not remove {}", path.display());
            });
        if let Err(e) = tried {
            tracing::debug!("could not try a scratch directory again: {e}");
        }
    }
}

/// Removes `path`; whether it is gone.
fn gone(path: &Path) -> bool {
    match std::fs::remove_dir_all(path) {
        Ok(()) => true,
        Err(e) => e.kind() == std::io::ErrorKind::NotFound,
    }
}

/// A tool result's content (a string, or MCP parts) as text.
pub(crate) fn show(content: &Value) -> String {
    match content {
        Value::String(s) => s.clone(),
        Value::Array(parts) => parts
            .iter()
            .map(|p| {
                p["text"].as_str().map_or_else(
                    || format!("[{}]", p["type"].as_str().unwrap_or("?")),
                    str::to_string,
                )
            })
            .collect::<Vec<_>>()
            .join("\n"),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

/// What a short command printed: exit code, stdout, stderr. An error: it could not run, or did
/// not end within `limit`.
pub(crate) async fn output(
    program: &Path,
    args: &[&str],
    env: Vec<(OsString, OsString)>,
    limit: Duration,
) -> Result<(Option<i32>, String, String), std::io::Error> {
    let mut cmd = platform::command(program);
    cmd.args(args)
        .env_clear()
        .envs(env)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let child = cmd.spawn()?;
    platform::guard(&child);
    match tokio::time::timeout(limit, child.wait_with_output()).await {
        Ok(out) => {
            let out = out?;
            Ok((
                out.status.code(),
                String::from_utf8_lossy(&out.stdout).into_owned(),
                String::from_utf8_lossy(&out.stderr).into_owned(),
            ))
        }
        Err(_) => Err(std::io::Error::new(
            std::io::ErrorKind::TimedOut,
            format!("no answer in {} s", limit.as_secs()),
        )),
    }
}

/// Quotes `text` as a TOML basic string (Codex's `-c key=value` reads values as TOML).
pub(crate) fn toml_str(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c.is_control() => out.push_str(&format!("\\u{:04X}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The user's variables win over a run's own, a name in another case included on Windows;
    /// a key of theirs keeps the account running.
    #[test]
    fn the_users_own_variables_come_last() {
        let env = vec![("HTTPS_PROXY".to_string(), "http://p".to_string())];
        let config = CliConfig::new("d").launched(None, Vec::new(), env);
        let run = vec![
            (OsString::from("https_proxy"), OsString::from("old")),
            (OsString::from("KEEP"), OsString::from("1")),
        ];
        let out = config.with_users(run);
        let proxy = out.iter().find(|(k, _)| k == "HTTPS_PROXY");
        assert_eq!(
            proxy.map(|(_, v)| v.as_os_str()),
            Some(OsStr::new("http://p"))
        );
        assert_eq!(out.len(), if cfg!(windows) { 2 } else { 3 });
        let keyed = CliConfig::new("d").launched(
            None,
            Vec::new(),
            vec![("anthropic_api_key".into(), "k".into())],
        );
        let signed = AccountStatus::SignedIn { plan: None };
        assert_eq!(keyed.chosen(AccountStatus::ApiKey, &["ANTHROPIC_"]), signed);
        assert_eq!(
            config.chosen(AccountStatus::ApiKey, &["ANTHROPIC_"]),
            AccountStatus::ApiKey
        );
    }

    #[test]
    fn env_is_stripped() {
        let vars = env_from(
            std::env::vars_os(),
            &["PATH"],
            &[("A1PA_TEST_DIR", OsStr::new("x"))],
        );
        assert!(
            vars.iter()
                .all(|(k, _)| !k.to_string_lossy().to_ascii_uppercase().starts_with("PATH"))
        );
        assert!(vars.iter().any(|(k, v)| k == "A1PA_TEST_DIR" && v == "x"));
        let from = [("a1pa_test_dir", "old"), ("Keep", "1")]
            .map(|(k, v)| (OsString::from(k), OsString::from(v)));
        let vars = env_from(
            from.into_iter(),
            &[],
            &[("A1PA_TEST_DIR", OsStr::new("new"))],
        );
        assert_eq!(
            vars,
            [("Keep", "1"), ("A1PA_TEST_DIR", "new")]
                .map(|(k, v)| (OsString::from(k), OsString::from(v)))
                .to_vec(),
            "a variable set replaces the one it had, whatever its case"
        );
    }

    #[test]
    fn who_may_not_run() {
        assert!(blocked(&AccountStatus::ApiKey, "Claude").is_some_and(|w| w.contains("API key")));
        assert!(blocked(&AccountStatus::SignedOut, "Claude").is_some());
        assert_eq!(
            blocked(&AccountStatus::SignedIn { plan: None }, "Claude"),
            None
        );
        assert_eq!(blocked(&AccountStatus::Unknown("?".into()), "Claude"), None);
    }

    #[test]
    fn toml_strings() {
        assert_eq!(toml_str(r"C:\Temp\a.md"), r#""C:\\Temp\\a.md""#);
        assert_eq!(toml_str("say \"hi\""), r#""say \"hi\"""#);
    }

    #[test]
    fn shown_content() {
        assert_eq!(show(&serde_json::json!("plain")), "plain");
        assert_eq!(
            show(&serde_json::json!([{"type": "text", "text": "a"}, {"type": "image"}])),
            "a\n[image]"
        );
    }

    #[tokio::test]
    async fn a_scratch_directory_goes_even_while_a_process_holds_it() {
        let scratch = Scratch::new("test").await.unwrap();
        let path = scratch.path.clone();
        std::fs::write(path.join("instructions.md"), "x").unwrap();
        // A process still working in it as its scratch is dropped (Windows refuses the removal
        // then): it says it runs, then waits on its input until it is ended.
        #[cfg(windows)]
        let mut held = std::process::Command::new("cmd");
        #[cfg(windows)]
        held.args(["/Q", "/C", "echo ready& pause >NUL"]);
        #[cfg(not(windows))]
        let mut held = std::process::Command::new("sh");
        #[cfg(not(windows))]
        held.args(["-c", "echo ready; exec cat"]);
        let mut held = held
            .current_dir(&path)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        let mut ready = String::new();
        std::io::BufRead::read_line(
            &mut std::io::BufReader::new(held.stdout.take().unwrap()),
            &mut ready,
        )
        .unwrap();
        assert_eq!(ready.trim(), "ready");
        drop(scratch);
        #[cfg(windows)]
        assert!(path.exists(), "the process held the directory");
        let _ = held.kill();
        let _ = held.wait();
        let mut waited = Duration::ZERO;
        while path.exists() && waited < SCRATCH_PAUSE * SCRATCH_TRIES {
            tokio::time::sleep(SCRATCH_PAUSE).await;
            waited += SCRATCH_PAUSE;
        }
        assert!(!path.exists(), "the scratch directory stayed behind");
    }
}
