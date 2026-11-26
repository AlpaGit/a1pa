//! The settings and connectors, as the app changes them: in RAM at once, written off the
//! caller's thread. A connector added or changed (a new key, a new account) starts afresh: what
//! was known of its link and its limit is void, and what waited in the queues goes to it
//! (docs/CONNECTORS.md §4 and §5).

use std::sync::Arc;

use alpaa_core::{Mode, Provider};

use crate::config::{Config, ConnectorConfig, ConnectorKind};
use crate::{ConnectorView, Engine, EngineEvent, Inner, Link};

impl Engine {
    pub fn config(&self) -> Config {
        // Owned configuration for the requesting front end; old stored modes are ignored.
        let mut config = self.inner.config.read().clone();
        config.default_mode = Mode::Full;
        config
    }

    /// The connector of the default pick, and whether Smart-Compact is on by default, read in
    /// place: asked at each change of the list (the commands a reply offers).
    pub fn default_connector(&self) -> Option<String> {
        // Copied: the one id, out of the lock.
        self.inner
            .config
            .read()
            .default_pick
            .as_ref()
            .map(|p| p.connector.clone())
    }
    pub fn smart_defaults(&self) -> crate::smart::Defaults {
        self.inner.smart_defaults()
    }

    /// Whether the agents' questions take their recommended choice on their own, as the
    /// settings say (`questions`): read without copying the settings, once per frame drawn.
    pub fn auto_answers_setting(&self) -> bool {
        self.inner.config.read().auto_answers()
    }

    /// The interfaces' theme, one's own colors and the language, read in place: the window asks
    /// at each change of the connectors (which follows usage too), for what a terminal chose.
    pub fn look_setting(
        &self,
    ) -> (
        crate::config::ThemeChoice,
        Option<(u32, u32)>,
        crate::lang::LanguageChoice,
    ) {
        let config = self.inner.config.read();
        (config.theme, config.custom_theme(), config.language)
    }

    /// How a thread shows its turns (`fold`), read in place: a thread asks at each change it
    /// syncs, and the whole settings would be copied for one tag.
    pub fn thread_view(&self) -> crate::fold::ThreadView {
        self.inner.config.read().thread_view()
    }

    /// Changes the settings; they are written off the caller's thread.
    pub fn set_config(&self, f: impl FnOnce(&mut Config)) {
        self.inner.set_config(f);
    }

    /// Whether the user hid the foot row `entry` of the window's list, read in place (the
    /// window asks at each frame: the whole settings would be copied for nothing).
    pub fn entry_hidden(&self, entry: &str) -> bool {
        self.inner.config.read().entry_hidden(entry)
    }

    /// How wide the user dragged the window's list (None: its own width), read in place (the
    /// whole settings would be copied for one number).
    pub fn list_width(&self) -> Option<u32> {
        self.inner.config.read().list_width
    }

    /// Whether the system's notifications are on, read in place (the whole settings would be
    /// copied for one flag).
    pub fn notifications(&self) -> bool {
        self.inner.config.read().notifications()
    }

    /// Whether Anthropic keys keep their cache an hour, read in place (the settings page asks at
    /// each frame: the whole settings would be copied for one flag).
    pub fn long_cache_setting(&self) -> bool {
        self.inner.config.read().long_cache()
    }

    /// Hides the foot row `entry`, or shows it again.
    pub fn hide_entry(&self, entry: &str, on: bool) {
        self.set_config(|c| {
            c.hidden_entries.retain(|e| e != entry);
            if on {
                // Owned: kept in the settings.
                c.hidden_entries.push(entry.to_string());
            }
        });
    }

    pub fn connectors(&self) -> Vec<ConnectorView> {
        self.inner.connector_views()
    }

    /// Inserts or replaces connector `c` in the settings without probing its models.
    pub(crate) fn insert_connector(&self, c: ConnectorConfig) {
        // One changed keeps its place among its provider's; a new one goes after them.
        self.set_config(
            |cfg| match cfg.connectors.iter_mut().find(|x| x.id == c.id) {
                Some(old) => *old = c,
                None => cfg.connectors.push(c),
            },
        );
    }

    /// Adds a connector, or replaces the one of its id. A server with no models yet has its
    /// list read from it at once.
    pub fn add_connector(&self, c: ConnectorConfig) {
        // An agent not read yet tells what it offers at once too.
        let unlisted = match c.kind {
            ConnectorKind::Server => c.server.as_ref().is_none_or(|s| s.models.is_empty()),
            ConnectorKind::Agent | ConnectorKind::GoogleAccount => {
                c.agent.as_ref().is_none_or(|a| a.images.is_none())
            }
            _ => false,
        };
        // Kept to read its list once it is in the settings.
        let id = c.id.clone();
        self.insert_connector(c);
        if unlisted {
            self.refresh_models(&id);
        }
    }

    /// The terminal's colors, its own setting (the window does not show it).
    pub fn set_tui_theme(&self, theme: crate::config::TuiTheme) {
        self.set_config(|c| {
            c.tui.theme = theme;
            c.unknown.forget_tui_theme();
        });
    }

    /// The signature color, for every interface; the default is not written.
    pub fn set_signature(&self, signature: crate::palette::Signature) {
        self.set_config(|c| {
            c.signature = (signature != crate::palette::Signature::default()).then_some(signature)
        });
    }

    pub fn remove_connector(&self, id: &str) {
        // Its login apart under way takes nothing now (its id may be given again).
        self.inner.aparts.forget(id);
        self.set_config(|cfg| {
            cfg.connectors.retain(|x| x.id != id);
            // Its id may be given again to a new connector: nothing the user chose for this one
            // in the automatic switch passes to it.
            let s = &mut cfg.switch;
            s.order.retain(|x| x != id);
            s.out.retain(|x| x != id);
            s.paid.retain(|x| x != id);
            s.window.remove(id);
            s.daily_micros.remove(id);
            // Nor its place in who makes images: an order left with none is automatic again.
            cfg.image_order.retain(|x| x != id);
        });
        // Nor a project tied to it.
        self.untie_projects(id);
        // A program being fetched for it stops.
        crate::agents::fetched::stop(&self.inner, id);
        // A model list read for it says nothing of a later connector of its id.
        self.inner.servers.lock().remove(id);
        // Its id may be given again to a new connector: who it was and what it offered go
        // (what it spent stays counted).
        self.inner.usage.lock().forget_account(id);
        // Written now: a quit before the next read would leave who it was on disk, back for a
        // later connector of its id.
        self.inner.save_usage();
        self.inner.key_lists.set(id, None);
        self.inner.account_lists.set(id, None);
    }

    /// Marks a connector connected again (after its login) and answers what waits on it.
    pub fn reconnected(&self, connector: &str) {
        self.inner.reconnected(connector);
    }
}

impl Inner {
    pub(crate) fn set_config(self: &Arc<Self>, f: impl FnOnce(&mut Config)) {
        let (before, phone, mode, long, smart, after) = {
            let mut c = self.config.write();
            let before = c.connectors.clone();
            // Compared after the change: the phones' routes follow their settings.
            let phone = c.phone.clone();
            let mode = c.default_mode;
            let long = c.long_cache;
            let smart = crate::smart::Defaults::of(&c);
            f(&mut c);
            c.default_mode = Mode::Full;
            // A connector added or changed takes its place among its provider's.
            crate::providers::group(&mut c.connectors);
            // Queued under the lock: never after a write from a newer RAM (`Merge::written`).
            self.save_config(&c);
            (before, phone, mode, long, smart, c.clone())
        };
        // Its switch, or the model of its pick: the conversations that follow it follow, out of
        // its lock (`smart_check` reads it).
        if smart != crate::smart::Defaults::of(&after) {
            self.smart_check_all();
        }
        // The keys keep their cache as long as the settings now say (`Config::long_cache`).
        if long != after.long_cache && before == after.connectors {
            self.rebuild_providers();
        }
        if phone != after.phone {
            crate::phone::settings_changed(self);
        }
        // Whatever page or command changed it: the plans of those that follow it follow.
        if mode != after.default_mode {
            self.plans_follow_settings(after.default_mode);
        }
        if before != after.connectors {
            // A connector renamed, or a server whose models alone changed, is the same
            // account: its link and limits hold (its provider is rebuilt all the same).
            let same = |a: &ConnectorConfig, b: &ConnectorConfig| {
                let settings = match (&a.server, &b.server) {
                    (Some(x), Some(y)) => {
                        (&x.preset, x.protocol, &x.headers, x.timeout)
                            == (&y.preset, y.protocol, &y.headers, y.timeout)
                    }
                    (x, y) => x.is_none() && y.is_none(),
                };
                a.id == b.id
                    && a.kind == b.kind
                    && a.key == b.key
                    && a.base_url == b.base_url
                    && a.config_dir == b.config_dir
                    // Another program or variables may sign in as someone else.
                    && crate::config::same_start(a.cli.as_ref(), b.cli.as_ref())
                    && settings
            };
            {
                let (mut links, mut limits) = (self.links.lock(), self.limits.lock());
                for c in &after.connectors {
                    if !before.iter().any(|b| same(b, c)) {
                        links.remove(&c.id);
                        limits.remove(&c.id);
                    }
                }
            }
            // An account whose folder or start settings changed may point to another sign-in:
            // clear stale plan, windows, identity and cadence, and bump its era so in-flight reads
            // of the previous folder are discarded (spend totals stay counted).
            let mut usage_changed = false;
            for c in &after.connectors {
                if c.kind.is_account()
                    && before.iter().any(|b| b.id == c.id)
                    && !before.iter().any(|b| same(b, c))
                {
                    self.usage.lock().forget_account(&c.id);
                    self.account_lists.set(&c.id, None);
                    self.cadence.forget(&c.id);
                    if c.kind == ConnectorKind::GoogleAccount {
                        crate::google::forget(&c.id);
                    }
                    usage_changed = true;
                }
            }
            if usage_changed {
                self.save_usage();
            }
            // A key added or changed: its model list is read for it (`key_models`).
            for c in &after.connectors {
                if !before.iter().any(|b| {
                    (b.id.as_str(), &b.key, &b.base_url) == (c.id.as_str(), &c.key, &c.base_url)
                }) {
                    self.key_changed(&c.id);
                }
            }
            self.rebuild_providers();
            self.emit_connectors();
            self.resume_all();
        } else {
            self.emit_connectors();
        }
    }

    /// Changes the settings without telling the app (what it changed, it knows). The caller
    /// tells the list after it: the host's front ends take the settings with that event
    /// (`host::hub`), and with none after it, they would keep the older ones.
    pub(crate) fn set_config_quiet(&self, f: impl FnOnce(&mut Config)) {
        let mut c = self.config.write();
        f(&mut c);
        crate::providers::group(&mut c.connectors);
        // Queued under the lock: never after a write from a newer RAM (`Merge::written`).
        self.save_config(&c);
    }

    /// The connectors as the interfaces are sent them, in the settings' order, each with its
    /// place on the Usage page as of now.
    pub(crate) fn connector_views(&self) -> Vec<ConnectorView> {
        let mut views = self.views_in_settings_order();
        crate::usage::order::place(&mut views, crate::limits::now_ms());
        views
    }

    fn views_in_settings_order(&self) -> Vec<ConnectorView> {
        // Taken apart from the other locks.
        let providers = self.providers.read().clone();
        let cfg = self.config.read();
        let links = self.links.lock();
        let usage = self.usage.lock();
        let folders = self.folder_commands.lock();
        cfg.connectors
            .iter()
            .map(|c| ConnectorView {
                config: c.clone(),
                link: links.get(&c.id).copied().unwrap_or_default(),
                usage: {
                    let mut u = usage.current(&c.id);
                    // A key's month, from the tally (an account has a plan, not a bill).
                    if !c.kind.is_account() {
                        u.month = self.tally.month(&c.id);
                    }
                    u
                },
                limited: self.limited(&c.id),
                limited_models: self.limited_models(&c.id),
                modes: providers
                    .get(&c.id)
                    .map(|p| modes(p.as_ref(), c))
                    .unwrap_or_default(),
                listing: self.servers.lock().get(&c.id).map(|(_, l)| l.clone()),
                cli: self.clis.view(&c.id),
                // Copied into each view: the interfaces own what they are sent (a dozen models).
                // What the user sees: an earlier run's models until this run's read tells them.
                offered: usage
                    .shown(&c.id)
                    .map(|o| o.models.clone())
                    .unwrap_or_default(),
                // Copied alike: a few dozen commands, sent to the interfaces with the models.
                commands: usage
                    .shown(&c.id)
                    .map(|o| o.commands.clone())
                    .unwrap_or_default(),
                in_folders: folders.of(&c.id),
                images: crate::image_gen::makes(c, &usage),
                apart: self.aparts.runs(&c.id),
                follows_cli: crate::connect::follows_cli(c, &self.paths),
                // Numbered by `connector_views` once every view is there.
                usage_place: 0,
            })
            .collect()
    }

    pub(crate) fn emit_connectors(&self) {
        self.emit(EngineEvent::Connectors(self.connector_views()));
    }

    pub(crate) fn link(&self, connector: &str, link: Link) {
        let changed = self.links.lock().insert(connector.to_string(), link) != Some(link);
        if changed {
            self.emit_connectors();
        }
    }

    /// A connector signed in again: what waits in every open conversation goes.
    pub(crate) fn reconnected(self: &Arc<Self>, connector: &str) {
        self.link(connector, Link::Connected);
        self.resume_all();
    }
}

/// The modes a connector's coding agent works in, with any model it lists.
fn modes(provider: &dyn Provider, c: &ConnectorConfig) -> Vec<Mode> {
    let models = crate::connect::models(c);
    [Mode::Full]
        .into_iter()
        .filter(|m| models.iter().any(|model| provider.modes(model).contains(m)))
        .collect()
}
