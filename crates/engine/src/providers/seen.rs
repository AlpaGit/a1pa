//! What a1pa sees of a connector's program, for when it shows "Not installed" or does not work
//! (a provider's diagnostic): where the program was found, or where it was looked for; what it
//! answers to `--version`, run as the connector's calls run it; the PATH a1pa looks in (the
//! login shell's, `login_env`, when it was read). Read on a gesture (the diagnostic asked, or
//! copied), never at rest: `--version` starts the program, though it opens no session, and what
//! it started ends with the answer.

use std::future::Future;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use alpaa_connectors::{ClaudeCodeCli, CodexCli};
use serde::{Deserialize, Serialize};

use crate::Engine;
use crate::config::{AgentProtocol, ConnectorConfig, ConnectorKind, Paths};

/// How long a program has to answer, looked at alone (its row's diagnostic).
pub const LOOK: Duration = Duration::from_secs(10);
/// How long each has, in the diagnostic copied for every connector at once.
pub const COPIED: Duration = Duration::from_secs(2);

/// What the program answered to `--version`. Sent to a terminal by the host, kept by each
/// interface for the rows that show it: plain words, moved, never copied.
#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Answer {
    /// Its first line that says something, as it said it.
    Said(String),
    /// It ended having said nothing.
    Empty,
    /// It did not start: the system's words.
    Failed(String),
    /// Nothing came within this many seconds.
    TimedOut(u64),
}

/// What a1pa sees of a connector's program. Display words only (a path that is not Unicode is
/// shown as near as it can be): sent to a terminal by the host, kept by each interface.
#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Seen {
    /// The program as the connector names it: its name, or the path the user gave.
    pub program: String,
    /// Where it was found; None: not found.
    pub at: Option<String>,
    /// A path the user gave, made whole (from a1pa's working folder): where it was looked for.
    /// None: a name, looked for on the PATH.
    pub tried: Option<String>,
    /// On Windows, the script npm installs for an account's CLI, found where its program was
    /// not: a1pa never starts it (`platform::program`).
    pub script: Option<String>,
    /// The package a runner (`npx`, `uvx`) starts, as its arguments name it: the answer to
    /// `--version` is the runner's.
    pub runs: Option<String>,
    /// Its answer to `--version`; None: not found, so not asked.
    pub answer: Option<Answer>,
    /// The folders of the PATH a1pa looks in, in their order.
    pub path: Vec<String>,
}

/// A path as words.
fn shown(path: &Path) -> String {
    // Owned: the reading keeps it, and a path that is not Unicode travels as near as it can.
    path.to_string_lossy().into_owned()
}

/// Where the program connector `c` runs is, and how: as the connector names it, where it was
/// found, where a path given was looked for, an account's npm script, a runner's package. None:
/// a connector with no program of its own (a key, a server, an agent reached at an address).
pub fn program(c: &ConnectorConfig, paths: &Paths) -> Option<Seen> {
    if !has_program(c) {
        return None;
    }
    let (named, at, runs) = match c.kind {
        ConnectorKind::AnthropicAccount | ConnectorKind::ChatgptAccount => {
            let config = crate::connect::cli_config(c, paths);
            let named = config.bin.as_deref().map(shown).unwrap_or_else(|| {
                // Owned: the name said.
                match c.kind {
                    ConnectorKind::AnthropicAccount => "claude",
                    _ => "codex",
                }
                .to_string()
            });
            let at = match c.kind {
                ConnectorKind::AnthropicAccount => ClaudeCodeCli::new(config).installed(),
                _ => CodexCli::new(config).installed(),
            };
            (named, at, None)
        }
        ConnectorKind::GoogleAccount => {
            // Owned: the name said, as the settings give it or agy's own.
            let named = c
                .cli
                .as_ref()
                .and_then(|s| s.program.as_deref())
                .map(str::trim)
                .filter(|p| !p.is_empty())
                .unwrap_or(alpaa_connectors::antigravity::PROGRAM)
                .to_string();
            (named, crate::google::program(c), None)
        }
        ConnectorKind::Agent => {
            let agent = c.agent.as_ref()?;
            // Owned: the name said.
            let named = agent.command.trim().to_string();
            let at = alpaa_connectors::find_program(&named);
            let runs = runner_package(&named, &agent.args);
            (named, at, runs)
        }
        _ => return None,
    };
    let as_path = Path::new(&named);
    let given = as_path.is_absolute() || as_path.components().count() > 1;
    let tried = given.then(|| {
        std::env::current_dir()
            .map(|d| shown(&d.join(as_path)))
            // The working folder unread: the path as given, said as such.
            .unwrap_or_else(|_| named.clone())
    });
    // An account's CLI installed by npm on Windows: a script a1pa does not start.
    let script = (at.is_none() && !given && cfg!(windows) && c.kind.is_account())
        .then(|| alpaa_connectors::find_program(&named))
        .flatten()
        .map(|p| shown(&p));
    Some(Seen {
        program: named,
        at: at.as_deref().map(shown),
        tried,
        script,
        runs,
        answer: None,
        path: Vec::new(),
    })
}

/// Whether connector `c` runs a program of its own: an account's CLI, an agent's command (not
/// one reached at an address).
pub fn has_program(c: &ConnectorConfig) -> bool {
    match c.kind {
        ConnectorKind::AnthropicAccount
        | ConnectorKind::ChatgptAccount
        | ConnectorKind::GoogleAccount => true,
        ConnectorKind::Agent => c
            .agent
            .as_ref()
            .is_some_and(|a| a.protocol != Some(AgentProtocol::OpenCode)),
        _ => false,
    }
}

/// The package a runner (`npx`, `uvx`, `bunx`, `pnpx`) starts: the first of its arguments that
/// is not an option. None: the program is no runner.
fn runner_package(command: &str, args: &[String]) -> Option<String> {
    let stem = Path::new(command)
        .file_stem()?
        .to_string_lossy()
        .to_lowercase();
    if !matches!(stem.as_str(), "npx" | "uvx" | "bunx" | "pnpx") {
        return None;
    }
    // Owned: the words said.
    args.iter().find(|a| !a.starts_with('-')).cloned()
}

/// The environment connector `c`'s program runs in: the app's with the account's variables, or
/// the agent's, over it, as its calls have it.
fn env_of(c: &ConnectorConfig, paths: &Paths) -> Vec<(std::ffi::OsString, std::ffi::OsString)> {
    match &c.agent {
        Some(agent) if c.kind == ConnectorKind::Agent => {
            let mut env = alpaa_connectors::env_vars();
            for (k, v) in &agent.env {
                env.retain(|(n, _)| {
                    let n = n.to_string_lossy();
                    if cfg!(windows) {
                        !n.eq_ignore_ascii_case(k)
                    } else {
                        n != k.as_str()
                    }
                });
                // Owned: the child's environment owns its variables.
                env.push((k.into(), v.into()));
            }
            env
        }
        _ => crate::connect::cli_config(c, paths).users_env(),
    }
}

/// Whether connector `v`'s program was not found when a1pa last started it or looked for it:
/// an account's CLI not installed, an agent's command missing. Its diagnostic then shows by
/// itself (nothing is started to read it).
pub fn missing(v: &crate::ConnectorView) -> bool {
    v.link == crate::Link::Missing || v.listing == Some(crate::servers::Listing::Missing)
}

/// The folders of `path`, a PATH's value, in their order.
pub fn folders(path: Option<std::ffi::OsString>) -> Vec<String> {
    path.map(|p| std::env::split_paths(&p).map(|d| shown(&d)).collect())
        .unwrap_or_default()
}

/// What a1pa sees of connector `c`'s program on this machine (its answer within `limit`), or on
/// the one a scenario pretends (nothing of the user's started then); None: it has none.
pub(crate) async fn seen_here(
    inner: &crate::Inner,
    c: &ConnectorConfig,
    limit: Duration,
) -> Option<Seen> {
    match inner.pretend.get() {
        Some(machine) => machine.seen(c),
        None => seen(c, &inner.paths, limit).await,
    }
}

/// What a1pa sees of connector `c`'s program, read now; None: it has none.
pub(crate) async fn seen(c: &ConnectorConfig, paths: &Paths, limit: Duration) -> Option<Seen> {
    // A program installed by nvm or asdf is on the login shell's PATH only.
    crate::login_env::ready().await;
    let mut seen = program(c, paths)?;
    if let Some(at) = &seen.at {
        let answer = alpaa_connectors::version_answer(Path::new(at), env_of(c, paths), limit).await;
        seen.answer = Some(match answer {
            alpaa_connectors::Answer::Said(said) => Answer::Said(said),
            alpaa_connectors::Answer::Empty => Answer::Empty,
            alpaa_connectors::Answer::Failed(why) => Answer::Failed(why),
            alpaa_connectors::Answer::TimedOut(s) => Answer::TimedOut(s),
        });
    }
    seen.path = folders(alpaa_connectors::env_var("PATH"));
    Some(seen)
}

impl Engine {
    /// What a1pa sees of connector `id`'s program (its diagnostic), read on the engine's runtime;
    /// None: no such connector, or none with a program. The answer comes through the future.
    pub fn program_seen(&self, id: &str) -> impl Future<Output = Option<Seen>> + Send + 'static {
        // Shared with the task; the connector's settings copied for it (read after the lock).
        let inner = Arc::clone(&self.inner);
        let c = self.inner.config.read().connector(id).cloned();
        let read = self
            .inner
            .rt
            .spawn(async move { seen_here(&inner, &c?, LOOK).await });
        async move { read.await.ok().flatten() }
    }
}

/// The name a program goes by in a sentence: its file's, without its extension.
fn name_of(seen: &Seen) -> String {
    let at = seen.at.as_deref().unwrap_or(&seen.program);
    // Owned: a short name, once per reading drawn.
    Path::new(at).file_stem().map_or_else(
        || seen.program.clone(),
        |n| n.to_string_lossy().into_owned(),
    )
}

/// What `seen` says, a line each (the interface's language): where the program is, what it
/// answered (empty when it was not asked), the PATH whole. One reading for every interface.
pub fn lines(seen: &Seen) -> [String; 3] {
    use super::said;
    // Allocated: three short lines, once per reading drawn.
    let program = match (&seen.at, &seen.runs) {
        (Some(at), Some(package)) => said::seen_runs()
            .replace("{at}", at)
            .replace("{package}", package),
        (Some(at), None) => said::seen_found().replace("{at}", at),
        (None, _) => match (&seen.tried, &seen.script) {
            (Some(tried), _) => said::seen_not_there().replace("{at}", tried),
            (None, Some(script)) => said::seen_script()
                .replace("{program}", &seen.program)
                .replace("{script}", script),
            (None, None) => said::seen_not_found().replace("{program}", &seen.program),
        },
    };
    let name = name_of(seen);
    let answer = match &seen.answer {
        Some(Answer::Said(words)) => said::seen_said()
            .replace("{name}", &name)
            .replace("{said}", &crate::words::plain(words)),
        Some(Answer::Empty) => said::seen_empty().replace("{name}", &name),
        Some(Answer::Failed(why)) => said::seen_failed()
            .replace("{name}", &name)
            .replace("{why}", &crate::words::plain(why)),
        Some(Answer::TimedOut(s)) => said::seen_timed_out()
            .replace("{name}", &name)
            .replace("{s}", &s.to_string()),
        None => String::new(),
    };
    let path = if seen.path.is_empty() {
        said::seen_path_empty().to_string()
    } else {
        said::seen_path().replace("{path}", &seen.path.join(PATH_SEP))
    };
    [program, answer, path]
}

/// What separates the PATH's folders on this system.
pub const PATH_SEP: &str = if cfg!(windows) { ";" } else { ":" };

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    use crate::config::{AgentSettings, CliSettings};

    fn conn(kind: ConnectorKind) -> ConnectorConfig {
        ConnectorConfig {
            id: "c".into(),
            kind,
            name: "C".into(),
            key: None,
            base_url: None,
            config_dir: None,
            server: None,
            agent: None,
            cli: None,
            own_models: None,
        }
    }

    /// A script that answers `--version` with `words` (nothing: it prints nothing), or with the
    /// variable `A1PA_TEST_WORDS` when `words` is `$`.
    fn script(dir: &Path, words: &str) -> PathBuf {
        if cfg!(windows) {
            let p = dir.join("tool.cmd");
            let body = match words {
                "" => "@exit /b 0\r\n".to_string(),
                "$" => "@echo %A1PA_TEST_WORDS%\r\n".to_string(),
                w => format!("@echo {w}\r\n"),
            };
            std::fs::write(&p, body).unwrap();
            p
        } else {
            let p = dir.join("tool");
            let body = match words {
                "$" => "#!/bin/sh\nprintf '%s\\n' \"$A1PA_TEST_WORDS\"\n".to_string(),
                w => format!("#!/bin/sh\nprintf '%s' '{w}'\n"),
            };
            std::fs::write(&p, body).unwrap();
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
            }
            p
        }
    }

    /// An account's program the user named, found where it is, its answer read in the
    /// account's own variables; an agent's, given as a path that is not there, said looked for
    /// there and not run; an agent at an address has no program.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_program_is_found_or_said_missing() {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::in_dir(dir.path());
        let tool = script(dir.path(), "$");
        let mut account = conn(ConnectorKind::AnthropicAccount);
        account.cli = Some(CliSettings {
            program: Some(tool.display().to_string()),
            env: [("A1PA_TEST_WORDS".to_string(), "tool 3.4.5".to_string())].into(),
            ..Default::default()
        });
        let s = seen(&account, &paths, LOOK).await.unwrap();
        assert_eq!(s.at.as_deref(), Some(tool.to_string_lossy().as_ref()));
        assert_eq!(s.answer, Some(Answer::Said("tool 3.4.5".into())));

        let mut agent = conn(ConnectorKind::Agent);
        agent.agent = Some(AgentSettings {
            command: dir.path().join("nowhere").display().to_string(),
            ..Default::default()
        });
        let s = seen(&agent, &paths, LOOK).await.unwrap();
        assert_eq!((&s.at, &s.answer), (&None, &None));
        let [program, answer, _] = lines(&s);
        assert!(program.contains("nowhere"), "{program}");
        assert!(answer.is_empty());

        let mut far = agent.clone();
        if let Some(a) = far.agent.as_mut() {
            a.protocol = Some(AgentProtocol::OpenCode);
        }
        assert_eq!(seen(&far, &paths, LOOK).await, None);
        assert_eq!(
            seen(&conn(ConnectorKind::AnthropicApi), &paths, LOOK).await,
            None
        );
    }

    /// A program that answers without saying anything says so; a runner's answer is named as
    /// the runner's, with the package it starts; the PATH is said whole, never "empty" when it
    /// holds folders.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn an_answer_is_said_as_it_came() {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::in_dir(dir.path());
        let mut agent = conn(ConnectorKind::Agent);
        agent.agent = Some(AgentSettings {
            command: script(dir.path(), "").display().to_string(),
            ..Default::default()
        });
        let s = seen(&agent, &paths, LOOK).await.unwrap();
        assert_eq!(s.answer, Some(Answer::Empty));

        let runner = Seen {
            program: "npx".into(),
            at: Some("/usr/bin/npx".into()),
            tried: None,
            script: None,
            runs: runner_package("npx", &["-y".into(), "@acme/agent@1.2.0".into()]),
            answer: Some(Answer::Said("10.9.2".into())),
            path: vec!["/usr/bin".into(), "/bin".into()],
        };
        let [program, answer, path] = lines(&runner);
        assert!(program.contains("@acme/agent@1.2.0"), "{program}");
        assert!(
            answer.contains("npx") && answer.contains("10.9.2"),
            "{answer}"
        );
        assert!(path.contains(&format!("/usr/bin{PATH_SEP}/bin")), "{path}");
    }
}
