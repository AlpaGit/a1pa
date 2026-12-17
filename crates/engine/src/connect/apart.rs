//! An account apart from its CLI's own sign-in (docs/CONNECTORS.md §1.2 and §3): whether its
//! folder is the CLI's own, and its login run again in a folder of its own: "Separate" for one
//! that follows the CLI's sign-in on this computer, "Sign in again" for one signed in as another
//! account's identity. One login apart per account at a time (`Aparts`), and a login takes only
//! what it signed in itself: its CLI's login ended well, then its folder said signed in, while it
//! was still the account's turn.

use std::collections::HashMap;
use std::path::Path;
use std::process::Child;
use std::sync::Arc;
use std::time::Duration;

use alpaa_connectors::{ClaudeCodeCli, CodexCli};
use parking_lot::Mutex;

use super::{LOGIN_FOR, LOGIN_POLL, cli_config, default_account_dir, own_console, status};
use crate::config::{ConnectorConfig, ConnectorKind, Paths};
use crate::{Engine, Inner, Link};

mod folders;
#[cfg(test)]
mod tests;

use folders::{discard, fresh_folder, taken};

/// Whether account `c`'s folder is its CLI's own, in the home folder `paths` reach: it follows
/// the CLI's sign-in on this computer, and a sign-in made in a terminal changes who it is
/// (docs/CONNECTORS.md §1.2). The interfaces read it in `ConnectorView::follows_cli`.
pub fn follows_cli(c: &ConnectorConfig, paths: &Paths) -> bool {
    match (c.config_dir.as_deref(), default_account_dir(c.kind, paths)) {
        (Some(dir), Some(cli)) => same_folder(dir, &cli),
        _ => false,
    }
}

/// Whether two folders are one, as their paths say (a trailing separator aside; letters of
/// either case on Windows, where the file system takes them as one).
fn same_folder(a: &Path, b: &Path) -> bool {
    let (mut x, mut y) = (a.components(), b.components());
    loop {
        match (x.next(), y.next()) {
            (None, None) => return true,
            (Some(p), Some(q)) => {
                let (p, q) = (p.as_os_str(), q.as_os_str());
                let one = if cfg!(windows) {
                    p.eq_ignore_ascii_case(q)
                } else {
                    p == q
                };
                if !one {
                    return false;
                }
            }
            _ => return false,
        }
    }
}

/// How a login apart ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Ended {
    /// Its CLI's login ended well, then its folder said signed in.
    SignedIn,
    /// It could not start, failed, was closed, or ended with its folder signed out.
    NotSignedIn,
    /// Still running when a1pa stopped waiting (`LOGIN_FOR`), or its end unknown: its folder is
    /// left to it.
    Running,
}

/// A test's login in place of the CLI's: no CLI is started.
#[cfg(test)]
pub(crate) type FakeLogin =
    Arc<dyn Fn(ConnectorConfig) -> futures::future::BoxFuture<'static, Ended> + Send + Sync>;

/// The logins apart under way, one per account at most, each with its generation: a gesture
/// while one runs starts nothing, and a login whose turn passed (its account removed meanwhile,
/// `forget`) takes nothing and leaves nothing.
#[derive(Default)]
pub(crate) struct Aparts {
    under_way: Mutex<UnderWay>,
    #[cfg(test)]
    pub(crate) fake: std::sync::OnceLock<FakeLogin>,
}

#[derive(Default)]
struct UnderWay {
    /// Each account's login under way, by its generation.
    by: HashMap<String, u64>,
    /// The next login's generation: never one an earlier login had.
    next: u64,
}

impl Aparts {
    /// A login apart of account `id` begins: its generation; None while another runs.
    fn begin(&self, id: &str) -> Option<u64> {
        let mut u = self.under_way.lock();
        if u.by.contains_key(id) {
            return None;
        }
        let generation = u.next;
        u.next += 1;
        // Owned: the map keeps the id while its login runs.
        u.by.insert(id.to_string(), generation);
        Some(generation)
    }

    /// Whether login `generation` of account `id` still has its turn.
    fn current(&self, id: &str, generation: u64) -> bool {
        self.under_way.lock().by.get(id) == Some(&generation)
    }

    /// Login `generation` of account `id` ended: another may begin (a later one's turn stays).
    fn end(&self, id: &str, generation: u64) {
        let mut u = self.under_way.lock();
        if u.by.get(id) == Some(&generation) {
            u.by.remove(id);
        }
    }

    /// Account `id` removed: its login under way takes nothing, and an account given its id
    /// later begins its own.
    pub(crate) fn forget(&self, id: &str) {
        self.under_way.lock().by.remove(id);
    }

    /// A scenario's account shown signing in apart, without a login (`demo`).
    pub(crate) fn pretend_under_way(&self, id: &str) {
        // A generation no login holds: nothing ends it but the account's removal.
        let _ = self.begin(id);
    }

    /// Whether a login apart of account `id` runs: its button says so in every interface.
    pub(crate) fn runs(&self, id: &str) -> bool {
        self.under_way.lock().by.contains_key(id)
    }
}

impl Engine {
    /// Signs account `id` in again (docs/CONNECTORS.md §1.2, §3 and §5.3): one that follows its
    /// CLI's sign-in on this computer (`follows_cli`) signs in in a folder made for it and moves
    /// there; another signs in again in its own (signed out, or signed in as another account's
    /// identity). It keeps answering meanwhile; a login left unfinished changes nothing; once
    /// signed in, who it is is read at once. One per account: a gesture while it runs starts
    /// nothing. Never blocks.
    pub fn sign_in_apart(&self, id: &str) {
        // Copied out of the settings' lock: the login outlives it (one connector's settings).
        let Some(c) = self
            .inner
            .config
            .read()
            .connector(id)
            .filter(|c| {
                matches!(
                    c.kind,
                    ConnectorKind::AnthropicAccount | ConnectorKind::ChatgptAccount
                )
            })
            .cloned()
        else {
            return;
        };
        // A scenario's machine logs in nothing: no console opens for a capture.
        if self.inner.pretend.get().is_some() {
            tracing::info!("connector {id}: a scenario starts no login");
            return;
        }
        let Some(generation) = self.inner.aparts.begin(id) else {
            return;
        };
        // Its button says it runs, in every interface.
        self.inner.emit_connectors();
        let inner = Arc::clone(&self.inner);
        self.inner.rt.spawn(async move {
            inner.apart(&c, generation).await;
            inner.aparts.end(&c.id, generation);
            inner.emit_connectors();
        });
    }
}

impl Inner {
    /// Login `generation` of account `c` apart, from its start to what it changes.
    async fn apart(self: &Arc<Self>, c: &ConnectorConfig, generation: u64) {
        crate::login_env::ready().await;
        let moves = follows_cli(c, &self.paths);
        // Where the login runs: for one that moves, a folder made for it; else its own.
        let there = if moves {
            // Owned: the folder is made on a blocking thread.
            let (accounts, id) = (self.paths.accounts(), c.id.clone());
            match tokio::task::spawn_blocking(move || fresh_folder(&accounts, &id)).await {
                Ok(Ok(dir)) => ConnectorConfig {
                    config_dir: Some(dir),
                    // Copied: the account as it will be, beside the account as it is.
                    ..c.clone()
                },
                Ok(Err(e)) => {
                    tracing::warn!("connector {}: a folder for its login: {e}", c.id);
                    return;
                }
                Err(e) => {
                    tracing::warn!("connector {}: a folder for its login: {e}", c.id);
                    return;
                }
            }
        } else {
            // Copied: the login keeps the account's settings.
            c.clone()
        };
        let ended = self.login_in(&there).await;
        let took = ended == Ended::SignedIn && self.adopt(c, &there, generation).await;
        // A folder made for a login that nobody takes goes; one still running keeps it.
        if moves && !took && ended != Ended::Running {
            discard(&there).await;
        }
    }

    /// Runs account `there`'s official login in its own console (the browser opens) and waits
    /// for its end: signed in once the login ended well and then its folder says so. Its folder
    /// signed in while the login runs proves nothing: an earlier sign-in may be there.
    async fn login_in(&self, there: &ConnectorConfig) -> Ended {
        #[cfg(test)]
        if let Some(fake) = self.aparts.fake.get() {
            return fake(there.clone()).await;
        }
        let config = cli_config(there, &self.paths);
        let kind = there.kind;
        let started = tokio::task::spawn_blocking(move || -> Result<Child, String> {
            std::fs::create_dir_all(&config.config_dir).map_err(|e| e.to_string())?;
            let cmd = match kind {
                ConnectorKind::AnthropicAccount => ClaudeCodeCli::new(config).login_command(),
                _ => CodexCli::new(config).login_command(),
            }
            .map_err(|e| e.to_string())?;
            let mut command = cmd.command();
            own_console(&mut command);
            command.spawn().map_err(|e| e.to_string())
        })
        .await;
        let mut child = match started {
            Ok(Ok(child)) => child,
            Ok(Err(e)) => {
                tracing::warn!("starting a login apart: {e}");
                return Ended::NotSignedIn;
            }
            Err(e) => {
                tracing::warn!("starting a login apart: {e}");
                return Ended::NotSignedIn;
            }
        };
        let start = tokio::time::Instant::now();
        let succeeded = loop {
            if start.elapsed() >= LOGIN_FOR {
                return Ended::Running;
            }
            tokio::time::sleep(LOGIN_POLL).await;
            match child.try_wait() {
                Ok(None) => {}
                Ok(Some(exit)) => break exit.success(),
                Err(e) => {
                    tracing::warn!("a login apart: {e}");
                    return Ended::Running;
                }
            }
        };
        match succeeded && status(there, &self.paths, None).await == Some(Link::Connected) {
            true => Ended::SignedIn,
            false => Ended::NotSignedIn,
        }
    }

    /// Login `generation` of account `c` signed in `there`: the account takes it, unless its
    /// turn passed (removed meanwhile) or its folder changed since it began. What was read of
    /// its sign-in before tells nothing of this one from now on (`UsageBook::signed_in_elsewhere`,
    /// its reads' pace with it), and who it is now is read at once. Answers whether it took it.
    async fn adopt(
        self: &Arc<Self>,
        c: &ConnectorConfig,
        there: &ConnectorConfig,
        generation: u64,
    ) -> bool {
        let unchanged = |k: &ConnectorConfig| k.config_dir == c.config_dir;
        let mut took = false;
        if there.config_dir == c.config_dir {
            let cfg = self.config.read();
            if self.aparts.current(&c.id, generation) && cfg.connector(&c.id).is_some_and(unchanged)
            {
                self.usage.lock().signed_in_elsewhere(&c.id);
                took = true;
            }
        } else {
            self.set_config(|cfg| {
                if !self.aparts.current(&c.id, generation) {
                    return;
                }
                if let Some(k) = cfg.connectors.iter_mut().find(|k| k.id == c.id)
                    && unchanged(k)
                {
                    // Copied: the settings keep the folder it signed in.
                    k.config_dir = there.config_dir.clone();
                    // Under the settings' lock: no read takes its folder and an era apart.
                    self.usage.lock().signed_in_elsewhere(&c.id);
                    took = true;
                }
            });
        }
        if !took {
            tracing::info!("connector {}: its login apart came too late", c.id);
            return false;
        }
        // Its folder an account's now: no longer one to remove at the start.
        if there.config_dir != c.config_dir {
            taken(there).await;
        }
        // Its reads' pace was its earlier sign-in's (a failed read waits longer): this one is
        // read now.
        self.cadence.forget(&c.id);
        self.reconnected(&c.id);
        // Copied out of the settings' lock: the read outlives it.
        let now = self.config.read().connector(&c.id).cloned();
        if let Some(now) = now {
            self.read_plan(&now, Duration::ZERO).await;
        }
        true
    }
}
