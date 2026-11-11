//! What the machine says beside the connectors, for the provider rows (the empty state with no
//! connector, and the settings' connectors): the account CLIs found, installed or signed in, the
//! servers that answer on this machine (never used before the user's gesture), the CLIs being
//! installed on a gesture, and the logins running (docs/CONNECTORS.md §1.6).

use std::collections::HashMap;
use std::time::{Duration, Instant};

use alpaa_engine::config::ConnectorKind;
use alpaa_engine::detect::Cli;
use alpaa_engine::providers::{Install, Machine};
use alpaa_engine::{ConnectorView, Link};
use gpui::{Context, Task};

use super::{Change, Model};

/// How long a login is said to run: as long as the engine waits for it to end.
const LOGIN_SAID: Duration = Duration::from_secs(10 * 60);

/// The machine as the provider rows read it.
#[derive(Default)]
pub struct Found {
    /// The account CLIs, for the kinds no connector has yet.
    pub clis: Vec<Cli>,
    /// The servers answering on this machine, by preset id.
    pub servers: Vec<String>,
    /// Looked for now: the rows say it, with nothing to press yet.
    pub looking: bool,
    /// The provider rows are on screen in the settings: what the machine holds is looked for
    /// even with connectors set up.
    pub shown: bool,
    /// The account CLIs being installed on the user's gesture, or whose install failed.
    pub installs: Vec<(ConnectorKind, Install)>,
    /// The connectors whose login runs, since when, until they are signed in (their row says
    /// it): a login left alone stops being said after the engine stops waiting for it.
    pub signing_in: HashMap<String, Instant>,
    task: Option<Task<()>>,
    /// The installs running: dropped, they would stop.
    install_tasks: Vec<Task<()>>,
    /// What a1pa saw of each connector's program (its diagnostic), by connector, read on a
    /// gesture (`look_at_program`): None, a connector with no program. And those being read.
    pub seen: HashMap<String, Option<alpaa_engine::providers::seen::Seen>>,
    pub seeing: std::collections::HashSet<String>,
}

impl Found {
    /// The machine as `alpaa_engine::providers::list` takes it.
    pub fn machine(&self) -> Machine<'_> {
        Machine {
            found: (!self.looking).then_some(self.clis.as_slice()),
            answering: &self.servers,
            installs: &self.installs,
        }
    }

    /// Whether connector `id`'s login runs.
    pub fn signs_in(&self, id: &str) -> bool {
        self.signing_in
            .get(id)
            .is_some_and(|at| at.elapsed() < LOGIN_SAID)
    }

    /// The logins that ended, now the connectors say how they stand: a connector signed in (or
    /// gone) no longer signs in.
    pub(super) fn follow(&mut self, connectors: &[ConnectorView]) {
        self.signing_in.retain(|id, _| {
            connectors
                .iter()
                .any(|c| &c.config.id == id && c.link != Link::Connected)
        });
    }
}

impl Model {
    /// Looks for the account CLIs and the servers of this machine again, while the empty state
    /// or the settings show the provider rows (a CLI installed or signed in meanwhile shows up);
    /// else what was found goes. Off the UI thread: the engine reads them on its runtime.
    pub fn look_for_clis(&mut self, cx: &mut Context<Model>) {
        if !self.connectors.is_empty() && !self.found.shown {
            self.found.clis.clear();
            self.found.servers.clear();
            self.found.looking = false;
            self.found.task = None;
            return;
        }
        let clis = self.engine.found_clis();
        let servers = self.engine.local_servers();
        // The first look: the rows say it is under way. Later ones keep what was found until
        // the answer comes, so nothing flickers.
        if self.found.clis.is_empty() && self.found.task.is_none() {
            self.found.looking = true;
        }
        self.found.task = Some(cx.spawn(async move |this, cx| {
            // Both already run on the engine's runtime: waiting for one after the other
            // takes as long as the slower.
            let list = clis.await;
            let local = servers.await;
            let _ = this.update(cx, |m, cx| {
                let changed = m.found.looking || m.found.clis != list || m.found.servers != local;
                m.found.looking = false;
                if changed {
                    m.found.clis = list;
                    m.found.servers = local;
                    cx.emit(Change::Connectors);
                    cx.notify();
                }
            });
        }));
    }

    /// Reads what a1pa sees of connector `id`'s program again (`Engine::program_seen`): its
    /// place, its answer to `--version`, the PATH. What was read stays shown until then.
    pub fn look_at_program(&mut self, id: &str, cx: &mut Context<Model>) {
        // Owned: the set keeps the id while it is read.
        if !self.found.seeing.insert(id.to_string()) {
            return;
        }
        let read = self.engine.program_seen(id);
        // Owned: the task keeps the id past this call, to file what comes under it.
        let id = id.to_string();
        cx.spawn(async move |this, cx| {
            let seen = read.await;
            let _ = this.update(cx, |m, cx| {
                m.found.seeing.remove(&id);
                m.found.seen.insert(id, seen);
                cx.emit(Change::Connectors);
                cx.notify();
            });
        })
        .detach();
    }

    /// The settings show the provider rows, or no longer do: shown, the machine is looked at
    /// again.
    pub fn show_providers(&mut self, shown: bool, cx: &mut Context<Model>) {
        self.found.shown = shown;
        if shown {
            self.look_for_clis(cx);
        }
    }

    /// Installs the CLI of an account kind (`Engine::install_cli`); once it ends, the CLIs are
    /// looked for again and the accounts read, and the row moves on by itself. One install of a
    /// kind at a time.
    pub fn install_cli(&mut self, kind: ConnectorKind, cx: &mut Context<Model>) {
        if self
            .found
            .installs
            .iter()
            .any(|(k, i)| *k == kind && *i == Install::Running)
        {
            return;
        }
        self.found.installs.retain(|(k, _)| *k != kind);
        self.found.installs.push((kind, Install::Running));
        let done = self.engine.install_cli(kind);
        // Kept until it ends: a dropped task would stop the install's wait.
        self.found
            .install_tasks
            .push(cx.spawn(async move |this, cx| {
                let done = done.await;
                let _ = this.update(cx, |m, cx| {
                    m.found.installs.retain(|(k, _)| *k != kind);
                    match done {
                        Ok(()) => {
                            m.engine.check_accounts();
                            m.look_for_clis(cx);
                        }
                        Err(why) => m.found.installs.push((kind, Install::Failed(why))),
                    }
                    cx.emit(Change::Connectors);
                    cx.notify();
                });
            }));
        cx.emit(Change::Connectors);
        cx.notify();
    }

    /// Adds an account of `kind` (`connect::add_account`): one signed in on the machine works at
    /// once, else its login runs and its row says so until it is signed in.
    pub fn add_account(&mut self, kind: ConnectorKind, cx: &mut Context<Model>) {
        let ready = self
            .found
            .clis
            .iter()
            .any(|c| c.kind == kind && c.found == alpaa_engine::detect::Found::SignedIn);
        crate::connect::add_account(kind, &self.engine);
        if !ready {
            // The connector just added: the last of its kind in the settings.
            let added = self
                .engine
                .config()
                .connectors
                .iter()
                .rev()
                .find(|c| c.kind == kind)
                .map(|c| c.id.clone());
            self.found
                .signing_in
                .extend(added.map(|id| (id, Instant::now())));
        }
        cx.emit(Change::Connectors);
        cx.notify();
    }

    /// Runs connector `id`'s login again: its row says so until it is signed in.
    pub fn sign_in_again(&mut self, id: &str, cx: &mut Context<Model>) {
        let Some(c) = self.connectors.iter().find(|c| c.config.id == id) else {
            return;
        };
        // Copied: the login owns the connector it signs in.
        crate::connect::login(c.config.clone(), std::sync::Arc::clone(&self.engine));
        // Owned: the map keeps the id until the login ends.
        self.found.signing_in.insert(id.to_string(), Instant::now());
        cx.emit(Change::Connectors);
        cx.notify();
    }
}
