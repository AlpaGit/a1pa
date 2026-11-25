//! The machine a scenario runs on, as it pretends it to be: which account CLIs are installed and
//! signed in. A capture or a demo never starts the user's own CLIs (their status commands, plan
//! reads, logins, version checks, turns) and never probes the servers of this machine: what the
//! screens show is the scenario's, the same on every machine, and the user's accounts are never
//! touched by it.

use alpaa_connectors::AccountStatus;

use crate::config::ConnectorKind;

/// What a CLI is on the pretended machine (a tag: copied freely).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Cli {
    SignedIn,
    SignedOut,
    Missing,
}

/// The pretended machine (three tags and a flag: copied freely).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Machine {
    claude: Cli,
    codex: Cli,
    /// agy, a Google account's CLI.
    agy: Cli,
    /// Its editors do not start (`editor:broken`): an opening says so, in the system's own
    /// words for a program that is not there.
    pub(crate) editor_broken: bool,
}

impl Machine {
    /// As `A1PA_CLIS` says (`claude:in,codex:missing`; each `in`, `out` or `missing`). A CLI it
    /// does not name is installed and signed out: what a throwaway data folder holds.
    pub fn from_env() -> Machine {
        Machine::parse(std::env::var("A1PA_CLIS").ok().as_deref().unwrap_or(""))
    }

    pub(crate) fn parse(said: &str) -> Machine {
        let mut machine = Machine {
            claude: Cli::SignedOut,
            codex: Cli::SignedOut,
            agy: Cli::SignedOut,
            editor_broken: false,
        };
        for part in said.split(',').map(str::trim).filter(|p| !p.is_empty()) {
            if part == "editor:broken" {
                machine.editor_broken = true;
                continue;
            }
            let cli = part.split_once(':').and_then(|(name, state)| {
                let state = match state.trim() {
                    "in" => Cli::SignedIn,
                    "out" => Cli::SignedOut,
                    "missing" => Cli::Missing,
                    _ => return None,
                };
                Some((name.trim(), state))
            });
            match cli {
                Some(("claude", state)) => machine.claude = state,
                Some(("codex", state)) => machine.codex = state,
                Some(("agy", state)) => machine.agy = state,
                _ => {
                    tracing::warn!("A1PA_CLIS: {part:?} is not `claude|codex|agy:in|out|missing`")
                }
            }
        }
        machine
    }

    /// What a kind's CLI says of its account here, as its status command would.
    pub(crate) fn status(self, kind: ConnectorKind) -> AccountStatus {
        let cli = match kind {
            ConnectorKind::AnthropicAccount => self.claude,
            ConnectorKind::ChatgptAccount => self.codex,
            ConnectorKind::GoogleAccount => self.agy,
            _ => Cli::Missing,
        };
        match cli {
            Cli::SignedIn => AccountStatus::SignedIn { plan: None },
            Cli::SignedOut => AccountStatus::SignedOut,
            Cli::Missing => AccountStatus::Missing,
        }
    }

    /// What a1pa sees of connector `c`'s program here (`providers::seen`), the same on every
    /// machine: an account's CLI where its installer puts it, or not found; an agent's command
    /// is not found, and one reached at an address has none. Nothing started.
    pub fn seen(&self, c: &crate::config::ConnectorConfig) -> Option<crate::providers::seen::Seen> {
        use crate::providers::seen::{Answer, Seen};
        let agent = c.agent.as_ref();
        let (cli, name, version) = match c.kind {
            ConnectorKind::AnthropicAccount => (self.claude, "claude", "2.1.322 (Claude Code)"),
            ConnectorKind::ChatgptAccount => (self.codex, "codex", "codex-cli 0.166.0"),
            ConnectorKind::Agent
                if agent.is_some_and(|a| {
                    a.protocol != Some(crate::config::AgentProtocol::OpenCode)
                }) =>
            {
                (Cli::Missing, agent.map_or("", |a| a.command.trim()), "")
            }
            _ => return None,
        };
        // Owned: a demo's few words, made once per look.
        let home = std::path::PathBuf::from(if cfg!(windows) {
            r"C:\Users\demo"
        } else {
            "/home/demo"
        });
        let bin = home.join(".local").join("bin");
        let shown = |p: &std::path::Path| p.to_string_lossy().into_owned();
        // Owned: the reading's words, a few, made once per look.
        let path = if cfg!(windows) {
            vec![
                shown(&bin),
                r"C:\Windows\system32".into(),
                r"C:\Windows".into(),
            ]
        } else {
            vec![shown(&bin), "/usr/local/bin".into(), "/usr/bin".into()]
        };
        let found = cli != Cli::Missing;
        Some(Seen {
            program: name.to_string(),
            at: found.then(|| {
                shown(&bin.join(if cfg!(windows) {
                    format!("{name}.exe")
                } else {
                    name.to_string()
                }))
            }),
            tried: None,
            script: None,
            runs: None,
            answer: found.then(|| Answer::Said(version.to_string())),
            path,
        })
    }
}
