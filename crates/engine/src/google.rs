//! A Google account (docs/CONNECTORS.md §1.7): Google's own Antigravity CLI (`agy`), driven over
//! the Agent Client Protocol (`alpaa_connectors::antigravity`). It is an account among the
//! accounts: how it starts lives with them (`ConnectorConfig::cli`: its program, arguments,
//! variables), what it offers with the agents' (`ConnectorConfig::agent`: its models and their
//! efforts, read from a session). Its plan comes with each read.
//!
//! Each Google account gets its own Gemini folder (`account_dir`), never the user's `~/.gemini`,
//! with `AGY_CLI_FORCE_FILE_TOKEN_STORAGE=1` so agy keeps each account's OAuth token inside its
//! folder instead of the OS keyring: multiple independent Google accounts work concurrently.

use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use alpaa_connectors::{AccountStatus, AcpConfig, AgentFacts, ReadFailure, antigravity};

use crate::config::{AgentSettings, ConnectorConfig, ConnectorKind, Paths};

use crate::{Inner, Link};
pub use alpaa_connectors::antigravity::{INSTALL, PROGRAM};

/// How often the account is read again when the app comes back in front: each read starts agy
/// (about two seconds), as an account's catalog is read at most every three minutes.
const AGAIN: Duration = Duration::from_secs(180);

/// What the process knows of each account's reads, by connector id (a handful of entries, one
/// id owned per account for the process): when one was last made on a check, and the number of
/// the latest one asked, the only one heeded, whichever ends last.
struct Reads {
    id: String,
    checked: Option<Instant>,
    latest: u64,
}

static READS: Mutex<Vec<Reads>> = Mutex::new(Vec::new());
static NUMBER: AtomicU64 = AtomicU64::new(1);

/// Account `id`'s entry, made on first use.
fn entry<'a>(reads: &'a mut Vec<Reads>, id: &str) -> &'a mut Reads {
    let at = match reads.iter().position(|r| r.id == id) {
        Some(at) => at,
        None => {
            reads.push(Reads {
                // Owned: kept for the process, one per account.
                id: id.to_string(),
                checked: None,
                latest: 0,
            });
            reads.len() - 1
        }
    };
    &mut reads[at]
}

/// Whether account `id` is due a read on a check, and if so, notes it read now.
pub(crate) fn due(id: &str) -> bool {
    let Ok(mut reads) = READS.lock() else {
        return true;
    };
    let now = Instant::now();
    let e = entry(&mut reads, id);
    if e.checked.is_some_and(|at| now.duration_since(at) < AGAIN) {
        return false;
    }
    e.checked = Some(now);
    true
}

/// A new read of account `id`: its number, the latest from now on.
fn begin(id: &str) -> u64 {
    let n = NUMBER.fetch_add(1, Ordering::Relaxed);
    if let Ok(mut reads) = READS.lock() {
        entry(&mut reads, id).latest = n;
    }
    n
}

/// Whether read `n` of account `id` is still the latest asked.
fn latest(id: &str, n: u64) -> bool {
    READS
        .lock()
        .map_or(true, |r| r.iter().any(|e| e.id == id && e.latest == n))
}

/// Invalidates in-flight reads and the 3-minute check cadence for account `id` when its folder or
/// start settings change.
pub(crate) fn forget(id: &str) {
    let n = NUMBER.fetch_add(1, Ordering::Relaxed);
    if let Ok(mut reads) = READS.lock() {
        let e = entry(&mut reads, id);
        e.checked = None;
        e.latest = n;
    }
}

/// Account `c`'s Gemini folder for agy: its configured folder, else `antigravity` in the
/// machine's data folder for the first account (`"google"`, keeping existing sessions in place),
/// else `antigravity-accounts/<id>` beside it (never nested, never roamed with the profile).
pub fn account_dir(c: &ConnectorConfig, paths: &Paths) -> PathBuf {
    if let Some(dir) = &c.config_dir {
        // Cloned: the connector's settings keep their own path, once per load or edit.
        return dir.clone();
    }
    // Allocated: the connector's settings keep it, built once per change.
    let base = crate::own_git::steps::place(&paths.data);
    if c.id == "google" {
        base.join("antigravity")
    } else {
        base.join("antigravity-accounts").join(&c.id)
    }
}

/// The program the account runs: the one its settings name, else agy on the PATH, else where
/// its installer puts it. None: not on this machine.
pub fn program(c: &ConnectorConfig) -> Option<PathBuf> {
    match configured(c) {
        Some(p) => alpaa_connectors::find_program(p),
        None => {
            alpaa_connectors::find_program(antigravity::PROGRAM).or_else(antigravity::installed)
        }
    }
}

fn configured(c: &ConnectorConfig) -> Option<&str> {
    c.cli
        .as_ref()
        .and_then(|s| s.program.as_deref())
        .map(str::trim)
        .filter(|p| !p.is_empty())
}

/// What the connector needs: agy, with the account's own arguments and variables, in the account's
/// Gemini folder.
pub fn config(c: &ConnectorConfig, paths: &Paths) -> AcpConfig {
    let s = c.cli.as_ref();
    // Owned, as every field below: the connector keeps its own copy of the settings, built once
    // per change of them, and lives on the runtime past this borrow. A program not found keeps
    // the name asked for: the call then says it is not installed.
    let command = program(c).map_or_else(
        || configured(c).unwrap_or(antigravity::PROGRAM).to_string(),
        |p| p.to_string_lossy().into_owned(),
    );
    AcpConfig {
        name: c.name.clone(),
        command,
        args: s.map(|s| s.args.clone()).unwrap_or_default(),
        env: s
            .iter()
            .flat_map(|s| &s.env)
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect(),
        // agy takes images (its `initialize`); a read says it again.
        images: c.agent.as_ref().and_then(|a| a.images).unwrap_or(true),
        antigravity: Some(antigravity::Antigravity {
            dir: account_dir(c, paths),
            // The user's own Gemini folder, whose setup the account shares; read, never written.
            user: paths.home().map(|home| home.join(".gemini")),
        }),
    }
}

/// What a read of the account says of its sign-in, as an account's status says it.
pub fn status_of(read: &Result<AgentFacts, ReadFailure>) -> AccountStatus {
    match read {
        // Owned: the plan's name, kept by the usage book.
        Ok(facts) => AccountStatus::SignedIn {
            plan: facts.plan.clone(),
        },
        Err(ReadFailure::Missing) => AccountStatus::Missing,
        Err(ReadFailure::SignIn(_)) => AccountStatus::SignedOut,
        // Owned: the words, for the log.
        Err(other) => AccountStatus::Unknown(format!("{other:?}")),
    }
}

/// The account as the machine has it, before any connector (a first launch): agy found or not,
/// signed in or not. A session opened in the first Google account's folder, no prompt sent.
pub async fn found(paths: &Paths) -> AccountStatus {
    let c = account(&[]);
    status_of(&alpaa_connectors::read_agent(&config(&c, paths)).await)
}

/// A new Google account, with an id `existing` leaves free: each gets its own Gemini folder
/// (`account_dir`) and independent file-based sign-in.
pub fn account(existing: &[ConnectorConfig]) -> ConnectorConfig {
    crate::adding::new_connector(ConnectorKind::GoogleAccount, existing, None, "Google")
}

impl Inner {
    /// Reads the account (`read_agent`, in the account's Gemini folder): its sign-in, its plan, its
    /// models and their efforts. `n`: the number of the listing a refresh shows (0: none).
    pub(crate) fn read_google(self: &Arc<Self>, c: ConnectorConfig, n: u64) {
        // Shared: the read runs on the engine's runtime, past this call.
        let inner = Arc::clone(self);
        let generation = begin(&c.id);
        self.rt.spawn(async move {
            // agy is looked for on the PATH of the user's login shell.
            crate::login_env::ready().await;
            let read = alpaa_connectors::read_agent(&config(&c, &inner.paths)).await;
            inner.google_read(&c, n, generation, read);
        });
    }

    /// What read `generation` of the account says, into its settings, its link and its plan:
    /// nothing once a later read was asked, or the connector removed. `n`: the listing's number
    /// a refresh shows (`servers`), let go when it is this read's.
    pub(crate) fn google_read(
        self: &Arc<Self>,
        c: &ConnectorConfig,
        n: u64,
        generation: u64,
        read: Result<AgentFacts, ReadFailure>,
    ) {
        {
            let mut listings = self.servers.lock();
            if listings.get(&c.id).is_some_and(|(at, _)| *at == n) {
                listings.remove(&c.id);
            }
        }
        let there = self.config.read().connector(&c.id).is_some();
        if !there || !latest(&c.id, generation) {
            self.emit_connectors();
            return;
        }
        match read {
            Ok(mut facts) => {
                if let Some(plan) = facts.plan.take() {
                    self.usage.lock().plan(&c.id, plan);
                }
                // Its windows come with the accounts' reads at rest (`plans`, agy's `/usage`).
                // Copied: the facts move into the settings below, the model's id is kept apart.
                let current = facts
                    .current
                    .clone()
                    .filter(|m| facts.models.iter().any(|x| x.id == *m));
                self.set_config(|cfg| {
                    let Some(k) = cfg.connectors.iter_mut().find(|k| k.id == c.id) else {
                        return;
                    };
                    let settings = k.agent.get_or_insert_with(AgentSettings::default);
                    crate::agents::merge(settings, facts);
                    // The first connector: new conversations run on it, on agy's own default; so
                    // does the stand-in an account added before any read was given (`default`).
                    let stand_in = cfg.default_pick.as_ref().is_some_and(|p| {
                        p.connector == c.id && p.model == alpaa_connectors::AGENT_DEFAULT_MODEL
                    });
                    if (cfg.default_pick.is_none() || stand_in)
                        && let Some(model) =
                            current.or_else(|| settings.models.first().map(|m| m.id.clone()))
                    {
                        // Owned: the settings keep the pick.
                        cfg.default_pick = Some(alpaa_core::Pick {
                            connector: c.id.clone(),
                            model,
                            effort: None,
                            speed: None,
                        });
                    }
                });
                self.reconnected(&c.id);
                // Its windows, as the other accounts' after their check (agy's `/usage`).
                self.read_plan_if_due(c);
            }
            Err(ReadFailure::Missing) => self.link(&c.id, Link::Missing),
            Err(ReadFailure::SignIn(why)) => {
                tracing::info!("{}: Google account signed out: {why}", c.id);
                self.link(&c.id, Link::Disconnected);
            }
            Err(other) => {
                tracing::info!("{}: Google account not read: {other:?}", c.id);
                let known = self
                    .links
                    .lock()
                    .get(&c.id)
                    .is_some_and(|l| *l != Link::Unknown);
                if !known {
                    self.link(&c.id, Link::Unread);
                }
            }
        }
        self.emit_connectors();
    }

    /// agy's own sign-in in a console of its own (the browser opens; it exits once signed in),
    /// then the account read again: what waited on it goes.
    pub(crate) fn login_google(self: &Arc<Self>, c: ConnectorConfig) {
        // Shared: the sign-in runs on the engine's runtime, past this call.
        let inner = Arc::clone(self);
        self.rt.spawn(async move {
            crate::login_env::ready().await;
            let agy = config(&c, &inner.paths);
            let Some(bin) = agy.program() else {
                inner.link(&c.id, Link::Missing);
                return;
            };
            // Copied: the blocking task owns the folder it starts agy in.
            let Some(dir) = agy.antigravity.as_ref().map(|a| a.dir.clone()) else {
                return;
            };
            let signed = tokio::task::spawn_blocking(move || -> std::io::Result<()> {
                std::fs::create_dir_all(&dir)?;
                let mut command = std::process::Command::new(&bin);
                command
                    .args(antigravity::login_args(&dir))
                    .args(&agy.args)
                    // File-based token storage before user env so explicit overrides still win.
                    .env(antigravity::FILE_TOKEN_STORAGE_ENV, "1")
                    .envs(agy.env.iter().map(|(k, v)| (k, v)));
                crate::connect::own_console(&mut command);
                // Waited on: agy exits once the browser signed it in (or the console closed).
                command.spawn()?.wait().map(drop)
            })
            .await;
            match signed {
                Ok(Ok(())) => {}
                Ok(Err(e)) => tracing::warn!("{}: starting agy's sign-in: {e}", c.id),
                Err(e) => tracing::warn!("{}: starting agy's sign-in: {e}", c.id),
            }
            // Skip the read if the connector was removed or its folder/start settings changed
            // while the sign-in console was open.
            let unchanged = inner.config.read().connector(&c.id).is_some_and(|now| {
                now.kind == ConnectorKind::GoogleAccount
                    && now.config_dir == c.config_dir
                    && crate::config::same_start(now.cli.as_ref(), c.cli.as_ref())
            });
            if !unchanged {
                return;
            }
            let generation = begin(&c.id);
            let read = alpaa_connectors::read_agent(&config(&c, &inner.paths)).await;
            inner.google_read(&c, 0, generation, read);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::AgentModelSettings;
    use crate::connect::Offering;

    /// A Google account whose sessions list these models.
    fn listing(models: &[&str]) -> ConnectorConfig {
        let mut c = crate::connect::tests::of(ConnectorKind::GoogleAccount);
        c.agent = Some(AgentSettings {
            models: models
                .iter()
                .map(|id| AgentModelSettings {
                    id: id.to_string(),
                    name: None,
                    efforts: vec!["low".into(), "high".into()],
                })
                .collect(),
            ..AgentSettings::default()
        });
        c
    }

    /// Pro lists no Flash-Lite: its compactions run on 3.8 Flash, the cheapest it lists, as
    /// its middle tier does; a plan that lists Flash-Lite compacts on it.
    #[test]
    fn a_plans_tiers_are_googles_among_what_it_lists() {
        let pro = listing(&["gemini-4-neon", "gemini-3.8-flash", "claude-opus-5-5"]);
        let o = Offering::settings(&pro);
        assert_eq!(o.light_model(), Some("gemini-3.8-flash"));
        assert_eq!(o.middle_model(), Some("gemini-3.8-flash"));
        assert_eq!(o.default_model(), Some("gemini-4-neon"));
        assert_eq!(o.default_effort("gemini-4-neon"), Some("high"));
        let lite = listing(&["gemini-4-neon", "gemini-3.5-flash-lite", "gemini-3.8-flash"]);
        assert_eq!(
            Offering::settings(&lite).light_model(),
            Some("gemini-3.5-flash-lite")
        );
        assert_eq!(
            Offering::settings(&listing(&["gemini-4-neon"])).light_model(),
            None
        );
    }

    #[test]
    fn each_google_account_gets_its_own_gemini_folder() {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::in_dir(dir.path());
        let base = crate::own_git::steps::place(&paths.data);
        let first = account(&[]);
        assert_eq!(first.id, "google");
        let second = account(std::slice::from_ref(&first));
        assert_eq!(second.id, "google-2");
        let mut custom = second.clone();
        custom.config_dir = Some(dir.path().join("custom-agy"));

        assert_eq!(account_dir(&first, &paths), base.join("antigravity"));
        assert_eq!(
            account_dir(&second, &paths),
            base.join("antigravity-accounts").join("google-2")
        );
        assert_eq!(account_dir(&custom, &paths), dir.path().join("custom-agy"));
        assert_ne!(account_dir(&first, &paths), account_dir(&second, &paths));
        // `connect::account_dir` agrees on every Google account folder.
        for c in [&first, &second, &custom] {
            assert_eq!(
                crate::connect::account_dir(c, &paths),
                account_dir(c, &paths)
            );
        }
    }
}
