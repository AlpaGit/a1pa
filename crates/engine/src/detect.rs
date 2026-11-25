//! The account CLIs already on the machine, for a first launch with no connector (AGENTS.md §3:
//! an empty state teaches): each one installed or not, signed in or not, in its own folder,
//! the one the first account of its kind uses (`connect::default_account_dir`). A status
//! command each, no model call, nothing of the user's started (docs/CONNECTORS.md §1.2).

use std::future::Future;
use std::path::PathBuf;

use alpaa_connectors::{AccountStatus, ClaudeCodeCli, CliConfig, CodexCli};
use serde::{Deserialize, Serialize};

use crate::Engine;
use crate::config::ConnectorKind;
use crate::connect::default_account_dir;
use crate::demo::machine::Machine;

/// The kinds of account that run through a CLI, in the order they are offered.
pub const KINDS: [ConnectorKind; 3] = [
    ConnectorKind::AnthropicAccount,
    ConnectorKind::ChatgptAccount,
    ConnectorKind::GoogleAccount,
];

/// What was found of a kind's CLI (a tag: copied freely; sent to a terminal by the host).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Found {
    /// Installed and signed in with the subscription: adding the account is one gesture.
    SignedIn,
    /// Installed, not signed in (or signed in with an API key, which an account does not run
    /// on, or a status it could not tell): adding it runs its login.
    SignedOut,
    /// Not installed: the command that installs it, ready to copy.
    Missing,
}

/// A kind's CLI, as found (two tags: copied freely; sent to a terminal by the host).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cli {
    pub kind: ConnectorKind,
    pub found: Found,
}

/// The command that installs a kind's CLI, as its makers document it, where the account's
/// connector then finds it; None for a kind without one. Claude Code: its native installer, the
/// one it recommends (code.claude.com/docs/en/setup, read 2026-11-08), PowerShell's on Windows;
/// it puts `claude` in `~/.local/bin`. Codex: npm, whose layout the connector reads for its
/// native binary.
pub fn install_command(kind: ConnectorKind) -> Option<&'static str> {
    match kind {
        ConnectorKind::AnthropicAccount if cfg!(windows) => {
            Some("irm https://claude.ai/install.ps1 | iex")
        }
        ConnectorKind::AnthropicAccount => Some("curl -fsSL https://claude.ai/install.sh | bash"),
        ConnectorKind::ChatgptAccount => Some("npm install -g @openai/codex"),
        // Google's own installer for agy (`alpaa_connectors::antigravity::INSTALL`).
        ConnectorKind::GoogleAccount => Some(alpaa_connectors::antigravity::INSTALL),
        _ => None,
    }
}

impl Engine {
    /// The account CLIs on the machine, for each kind no connector has yet; read on the
    /// engine's runtime, never blocking the caller. Empty once every kind has a connector.
    pub fn found_clis(&self) -> impl Future<Output = Vec<Cli>> + Send + 'static {
        let (tx, rx) = tokio::sync::oneshot::channel();
        // The kinds already set up are only read here (a few, copied out of the lock).
        let set_up: Vec<ConnectorKind> = self
            .inner
            .config
            .read()
            .connectors
            .iter()
            .map(|c| c.kind)
            .collect();
        let pretend = self.inner.pretend.get().copied();
        // Owned: the read runs on the engine's runtime (a Google account's opens a session in
        // a1pa's folder).
        let paths = self.inner.paths.clone();
        self.inner.rt.spawn(async move {
            // The CLIs are looked for on the PATH of the user's login shell.
            crate::login_env::ready().await;
            let list = match pretend {
                // A scenario's machine, as it pretends to be: no CLI started.
                Some(machine) => {
                    found(&set_up, |kind| std::future::ready(machine.status(kind))).await
                }
                None => found(&set_up, |kind| status(kind, &paths)).await,
            };
            let _ = tx.send(list);
        });
        // A runtime gone before it answered found nothing to offer.
        async move { rx.await.unwrap_or_default() }
    }

    /// From now on, the machine is the one a scenario pretends (`demo::seed`): no account CLI
    /// of the user's starts (status, plan, login, version, turn) and no server of the machine
    /// is probed. Told once; what is told after is left. Its home too: the sessions an import
    /// finds are the scenario's (`A1PA_IMPORT_HOME`, for a demo that shows some), else none,
    /// never the user's.
    pub fn pretend(&self, machine: Machine) {
        let _ = self.inner.pretend.set(machine);
        // Owned by the importer, which keeps it.
        let home = std::env::var_os("A1PA_IMPORT_HOME")
            .filter(|h| !h.is_empty())
            .map_or_else(
                || self.inner.paths.data.join(crate::user_mcp::PRETEND_HOME),
                PathBuf::from,
            );
        self.set_import_home(home);
    }
}

/// A kind's CLI in its own folder, through its status command; agy (a Google account), through
/// a session opened in a1pa's folder, no prompt sent: it has no status command.
async fn status(kind: ConnectorKind, paths: &crate::config::Paths) -> AccountStatus {
    if kind == ConnectorKind::GoogleAccount {
        return crate::google::found(paths).await;
    }
    let Some(dir) = default_account_dir(kind, paths) else {
        return AccountStatus::Unknown("no home folder".into());
    };
    match kind {
        ConnectorKind::AnthropicAccount => ClaudeCodeCli::new(CliConfig::new(dir)).status().await,
        ConnectorKind::ChatgptAccount => CodexCli::new(CliConfig::new(dir)).status().await,
        _ => AccountStatus::Missing,
    }
}

/// Each kind of `KINDS` that `set_up` lacks, as `status` reads it; the reads run together.
async fn found<F, R>(set_up: &[ConnectorKind], status: F) -> Vec<Cli>
where
    F: Fn(ConnectorKind) -> R,
    R: Future<Output = AccountStatus>,
{
    let kinds = KINDS.into_iter().filter(|k| !set_up.contains(k));
    // One read per kind, at once: at most two CLIs started. Each read borrows the reader.
    let status = &status;
    let reads = kinds.map(|kind| async move {
        let found = match status(kind).await {
            AccountStatus::SignedIn { .. } => Found::SignedIn,
            AccountStatus::Missing => Found::Missing,
            AccountStatus::SignedOut | AccountStatus::ApiKey | AccountStatus::Unknown(_) => {
                Found::SignedOut
            }
        };
        Cli { kind, found }
    });
    futures::future::join_all(reads).await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(
        claude: AccountStatus,
        codex: AccountStatus,
    ) -> impl Fn(ConnectorKind) -> std::future::Ready<AccountStatus> {
        move |kind| {
            std::future::ready(match kind {
                ConnectorKind::AnthropicAccount => claude.clone(),
                _ => codex.clone(),
            })
        }
    }

    #[tokio::test]
    async fn a_first_launch_offers_what_is_on_the_machine() {
        let signed_in = AccountStatus::SignedIn {
            plan: Some("max".into()),
        };
        let got = found(&[], read(signed_in.clone(), AccountStatus::Missing)).await;
        assert_eq!(
            got,
            [
                Cli {
                    kind: ConnectorKind::AnthropicAccount,
                    found: Found::SignedIn
                },
                Cli {
                    kind: ConnectorKind::ChatgptAccount,
                    found: Found::Missing
                },
                // Read as Codex is, by this fake reader.
                Cli {
                    kind: ConnectorKind::GoogleAccount,
                    found: Found::Missing
                },
            ]
        );
        let api_key = found(&[], read(AccountStatus::ApiKey, AccountStatus::SignedOut)).await;
        assert!(
            api_key.iter().all(|c| c.found == Found::SignedOut),
            "an API key login is no subscription: its login is offered: {api_key:?}"
        );
    }

    /// A scenario's machine is the one it tells, whatever this machine holds: a capture never
    /// starts the user's CLIs, nor probes its servers.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_scenario_finds_the_clis_it_pretends_and_probes_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let (engine, _rx) = crate::Engine::start_on(
            tokio::runtime::Handle::current(),
            crate::Options {
                paths: crate::config::Paths::in_dir(dir.path()),
                factory: std::sync::Arc::new(|_, _| None),
                pricer: std::sync::Arc::new(|_, _| 0),
                features: Default::default(),
            },
        );
        engine.pretend(Machine::parse("claude:in, codex:missing"));
        // Nor reads the user's sessions for an import: its home is in its own folder (or the
        // one a demo names).
        let home = engine.inner.import.home.read().clone();
        let named = std::env::var_os("A1PA_IMPORT_HOME").map(std::path::PathBuf::from);
        assert!(
            home.starts_with(dir.path()) || Some(&home) == named.as_ref(),
            "{home:?}"
        );
        let got = engine.found_clis().await;
        assert_eq!(
            got,
            [
                Cli {
                    kind: ConnectorKind::AnthropicAccount,
                    found: Found::SignedIn
                },
                Cli {
                    kind: ConnectorKind::ChatgptAccount,
                    found: Found::Missing
                },
                // Not named by the scenario: installed, signed out.
                Cli {
                    kind: ConnectorKind::GoogleAccount,
                    found: Found::SignedOut
                },
            ]
        );
        assert!(engine.local_servers().await.is_empty());
        // A CLI it does not name is what a throwaway folder holds: installed, signed out.
        assert_eq!(
            Machine::parse("").status(ConnectorKind::ChatgptAccount),
            AccountStatus::SignedOut
        );
    }

    #[tokio::test]
    async fn a_kind_already_set_up_is_not_offered_again() {
        let got = found(
            &[ConnectorKind::AnthropicAccount, ConnectorKind::OpenaiApi],
            read(AccountStatus::SignedOut, AccountStatus::SignedOut),
        )
        .await;
        assert_eq!(
            got,
            [
                Cli {
                    kind: ConnectorKind::ChatgptAccount,
                    found: Found::SignedOut
                },
                // Read as Codex is, by this fake reader.
                Cli {
                    kind: ConnectorKind::GoogleAccount,
                    found: Found::SignedOut
                },
            ]
        );
    }
}
