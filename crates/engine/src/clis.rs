//! The account CLIs against the versions a1pa cannot work with (`alpaa_connectors::Manifest`):
//! read at each check of the accounts (`--version`, no session, no network), and updated on the
//! user's click by the manager that installed them (docs/CONNECTORS.md §1.2). Nothing shows while
//! the version works: a connector's view carries this only for a broken version, an update under
//! way, or one that failed.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use alpaa_connectors::{ClaudeCodeCli, Cli, CodexCli, Manifest, Update};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};

use crate::config::{ConnectorConfig, ConnectorKind};
use crate::{Engine, Inner};

mod said;
pub use said::said;

/// A connector's CLI that needs the user, as its card shows it (copied into each view of the
/// connectors: a few words, broken versions only).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CliView {
    /// "Claude Code", "Codex".
    pub name: String,
    pub version: String,
    /// The update, as typed in a terminal; None: its manager is not one a click can run.
    pub update: Option<String>,
    pub state: CliState,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CliState {
    Broken,
    Updating,
    /// The update's own last words.
    Failed(String),
}

pub(crate) struct Clis {
    manifest: Manifest,
    /// By connector: what its card shows, and the update a click runs.
    seen: Mutex<HashMap<String, (CliView, Option<Update>)>>,
}

impl Clis {
    /// The built-in list, or the one `A1PA_CLI_MANIFEST` names (a broken version simulated for
    /// a test or a capture).
    pub(crate) fn load() -> Clis {
        let path = std::env::var_os("A1PA_CLI_MANIFEST").map(PathBuf::from);
        Clis {
            manifest: Manifest::load(path.as_deref()),
            seen: Mutex::new(HashMap::new()),
        }
    }

    pub(crate) fn view(&self, connector: &str) -> Option<CliView> {
        // Copied: the view of the connectors owns it (broken versions only).
        self.seen.lock().get(connector).map(|(v, _)| v.clone())
    }

    /// The update of `connector`'s CLI, marked under way; None: none to run, or one runs (a
    /// second click, another interface). Looked at and marked under one lock.
    fn start(&self, connector: &str) -> Option<(CliView, Update)> {
        let mut seen = self.seen.lock();
        let (view, update) = seen.get_mut(connector)?;
        if view.state == CliState::Updating {
            return None;
        }
        let update = update.clone()?;
        view.state = CliState::Updating;
        // Copied: the task keeps them to say how the update ended.
        Some((view.clone(), update))
    }

    /// Sets what `connector`'s card shows, unless an update runs and `ending` is false (a check
    /// that read the version before it began); whether it changed.
    fn set(&self, connector: &str, now: Option<(CliView, Option<Update>)>, ending: bool) -> bool {
        let mut seen = self.seen.lock();
        let was = seen.get(connector).map(|(v, _)| v);
        if !ending && was.is_some_and(|v| v.state == CliState::Updating) {
            return false;
        }
        if was == now.as_ref().map(|(v, _)| v) {
            return false;
        }
        match now {
            // Owned: kept until the next check.
            Some(now) => seen.insert(connector.to_string(), now),
            None => seen.remove(connector),
        };
        true
    }
}

/// Which CLI a connector runs on, and where it is; None: not an account, or not installed.
fn cli_of(c: &ConnectorConfig, inner: &Inner) -> Option<(Cli, &'static str, PathBuf)> {
    let config = crate::connect::cli_config(c, &inner.paths);
    match c.kind {
        ConnectorKind::AnthropicAccount => ClaudeCodeCli::new(config)
            .installed()
            .map(|b| (Cli::ClaudeCode, "Claude Code", b)),
        ConnectorKind::ChatgptAccount => CodexCli::new(config)
            .installed()
            .map(|b| (Cli::Codex, "Codex", b)),
        _ => None,
    }
}

/// Reads `c`'s CLI version and tells its card whether it is broken. An update under way is left
/// as it is: its end checks again.
pub(crate) async fn check(inner: &Arc<Inner>, c: &ConnectorConfig) {
    if matches!(
        inner.clis.view(&c.id),
        Some(CliView {
            state: CliState::Updating,
            ..
        })
    ) {
        return;
    }
    let found = match cli_of(c, inner) {
        Some((cli, name, bin)) => alpaa_connectors::manifest::version(&bin)
            .await
            .filter(|&v| inner.clis.manifest.broken(cli, v))
            .map(|v| {
                let update = alpaa_connectors::manifest::update_of(cli, &bin);
                let view = CliView {
                    name: name.to_string(),
                    version: v.to_string(),
                    update: update.as_ref().map(Update::line),
                    state: CliState::Broken,
                };
                (view, update)
            }),
        None => None,
    };
    if inner.clis.set(&c.id, found, false) {
        inner.emit_connectors();
    }
}

impl Engine {
    /// Updates the connector's CLI by the manager that installed it (the user's click: the
    /// network is theirs to use), then checks its version again. Never blocks.
    pub fn update_cli(&self, connector: &str) {
        let inner = Arc::clone(&self.inner);
        let Some((mut view, update)) = inner.clis.start(connector) else {
            return;
        };
        inner.emit_connectors();
        // Copied for the task, which outlives this call.
        let id = connector.to_string();
        self.inner.rt.spawn(async move {
            // Its manager (npm, Homebrew) is looked for on the login shell's PATH.
            crate::login_env::ready().await;
            let done = alpaa_connectors::manifest::run(&update).await;
            match done {
                Ok(()) => {
                    // Checked again from scratch, with every account of its kind (they may run
                    // the same CLI): fixed, they show nothing more.
                    inner.clis.set(&id, None, true);
                    let kind = inner.config.read().connector(&id).map(|c| c.kind);
                    // Copied out of the settings' lock: the checks wait on the CLI.
                    let same: Vec<ConnectorConfig> = inner
                        .config
                        .read()
                        .connectors
                        .iter()
                        .filter(|c| Some(c.kind) == kind)
                        .cloned()
                        .collect();
                    for c in &same {
                        check(&inner, c).await;
                    }
                }
                Err(why) => {
                    view.state = CliState::Failed(why);
                    inner.clis.set(&id, Some((view, Some(update))), true);
                }
            }
            inner.emit_connectors();
        });
    }
}
