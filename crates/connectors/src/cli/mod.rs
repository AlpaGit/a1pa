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
pub(crate) use account::windows_of;
pub mod answer;
pub(crate) mod asking;
pub(crate) mod claude;
mod claude_args;
mod claude_ask;
mod claude_env;
mod claude_jobs;
pub use claude_jobs::plain as plain_output;
mod claude_limits;
mod claude_run;
mod claude_session;
mod claude_stream;
mod claude_subagents;
mod claude_usage;
pub(crate) mod codex;
mod codex_app;
mod codex_app_stream;
mod codex_args;
mod codex_image;
pub(crate) mod codex_limits;
mod codex_reclaim;
mod elicit;
pub(crate) mod home;
pub use home::{Joined, erase_claude_sessions, join_claude_sessions};
pub mod manifest;
pub(crate) mod offer;
pub(crate) mod plan;
mod probe;
pub(crate) mod process;
mod question;
mod scratch;
pub(crate) use scratch::{Scratch, ScratchFor, steady};
pub use scratch::{scratch_settled, tidy_scratch};
pub(crate) mod words;

use std::borrow::Cow;
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use alpaa_core::{End, Stop, Work};
use serde_json::Value;
use tokio_util::sync::CancellationToken;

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

/// Ensures `work`'s folders can be entered before a local CLI or agent starts: any missing
/// folder is created when possible, and any that still cannot be opened or created (an unplugged
/// drive, a file at that path, no permission) is skipped so the agent keeps working instead of
/// failing. When none of `work`'s folders is usable, falls back to `steady(kind)`.
///
/// Borrows `work` without allocating when every folder exists (including when created in place).
pub(crate) async fn prepare_work<'a>(
    work: &'a Work,
    kind: &str,
    stop: &CancellationToken,
) -> Result<Cow<'a, Work>, End> {
    let Some(usable) = filter_usable_folders(work.folders(), stop).await? else {
        return Ok(Cow::Borrowed(work));
    };
    let folders = fallback_if_empty(usable, kind, stop).await?;
    // Cloned: only when the folder list changed, keeping the rest of `work` intact.
    // INVARIANT: `folders` is non-empty (either `usable` is non-empty or holds the fallback dir).
    let next = work
        .clone()
        .with_folders(folders)
        .expect("folders is non-empty");
    Ok(Cow::Owned(next))
}

/// Like `prepare_work`, consuming an already-owned `Work` without cloning it when filtering.
pub(crate) async fn prepare_work_owned(
    work: Work,
    kind: &str,
    stop: &CancellationToken,
) -> Result<Work, End> {
    let Some(usable) = filter_usable_folders(work.folders(), stop).await? else {
        return Ok(work);
    };
    let folders = fallback_if_empty(usable, kind, stop).await?;
    // INVARIANT: `folders` is non-empty (either `usable` is non-empty or holds the fallback dir).
    Ok(work.with_folders(folders).expect("folders is non-empty"))
}

async fn fallback_if_empty(
    usable: Vec<PathBuf>,
    kind: &str,
    stop: &CancellationToken,
) -> Result<Vec<PathBuf>, End> {
    if !usable.is_empty() {
        return Ok(usable);
    }
    let dir = tokio::select! {
        res = steady(kind) => res,
        _ = stop.cancelled() => return Err(End::failed(Stop::Lost, "Stopped.")),
    }
    .map_err(|e| {
        // Allocated: the failure's words, once on a broken temp folder.
        End::failed(Stop::Down, format!("Could not prepare {kind}: {e}"))
    })?;
    // Allocated: a single fallback working directory when no linked folder is usable.
    Ok(vec![dir])
}

/// Checks whether `folder` is a directory, creating it only when `metadata` reports `NotFound`
/// (never double-stalling on unreachable network shares or attempting creation over a regular
/// file); stops at once if `stop` is cancelled.
async fn ensure_folder(folder: &Path, stop: &CancellationToken) -> Result<bool, End> {
    let meta = tokio::select! {
        meta = tokio::fs::metadata(folder) => meta,
        _ = stop.cancelled() => return Err(End::failed(Stop::Lost, "Stopped.")),
    };
    match meta {
        Ok(m) if m.is_dir() => Ok(true),
        Ok(_) => {
            tracing::warn!(
                "work folder {} is not a directory; continuing without it",
                folder.display()
            );
            Ok(false)
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            let created = tokio::select! {
                res = tokio::fs::create_dir_all(folder) => res,
                _ = stop.cancelled() => return Err(End::failed(Stop::Lost, "Stopped.")),
            };
            match created {
                Ok(()) => {
                    tracing::info!("created missing work folder {}", folder.display());
                    Ok(true)
                }
                Err(e) => {
                    tracing::warn!(
                        "could not create work folder {}: {e}; continuing without it",
                        folder.display()
                    );
                    Ok(false)
                }
            }
        }
        Err(e) => {
            tracing::warn!(
                "could not access work folder {}: {e}; continuing without it",
                folder.display()
            );
            Ok(false)
        }
    }
}

/// Ensures each path in `folders` is a directory, creating missing ones when possible and
/// skipping any that cannot be opened or created; stops at once if `stop` is cancelled.
///
/// Returns `Ok(None)` when every folder in `folders` is usable (zero allocations on the common
/// path), or `Ok(Some(usable))` with only the usable subset (possibly empty).
pub(crate) async fn filter_usable_folders(
    folders: &[PathBuf],
    stop: &CancellationToken,
) -> Result<Option<Vec<PathBuf>>, End> {
    let mut usable: Option<Vec<PathBuf>> = None;
    for (idx, folder) in folders.iter().enumerate() {
        let ready = ensure_folder(folder, stop).await?;
        if ready {
            if let Some(list) = &mut usable {
                // Cloned: only after a previous folder was skipped, to build the filtered list.
                list.push(folder.clone());
            }
        } else if usable.is_none() {
            // Allocated: only when at least one folder could not be opened or created.
            let mut list = Vec::with_capacity(folders.len().saturating_sub(1));
            list.extend(folders[..idx].iter().cloned());
            usable = Some(list);
        }
    }
    Ok(usable)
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
    /// The CLI's own folder, whose setup an account in a folder of its own shares (`home`);
    /// None: it has none to share, or it is that folder.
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
}
