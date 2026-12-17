//! The accounts' plan windows, read at rest (docs/CONNECTORS.md §3). An account tells them with
//! its calls: after each (a ChatGPT account, through Codex's app server) or during its turns (a
//! Claude account's rate limit events). Idle, nothing would. So once the app asks
//! (`Engine::read_plans`, after its window is shown: never on the way to it), each account is
//! read again at its own pace (`cadence`): one short CLI, no model called. What it reads goes
//! to the usage book, which the picker's gauge, the settings and the automatic switch go by. A
//! read that fails leaves what was read before on show, until the next one says more.

use std::sync::Arc;
use std::time::Duration;

use alpaa_connectors::Offer;
use alpaa_core::Event;

use crate::config::{ConnectorConfig, ConnectorKind};
use crate::connect::{PlanLimits, PlanReader};
use crate::limits::now_ms;
use crate::{Engine, Inner};

pub(crate) mod cadence;

/// How often the accounts are looked at, for those due a read.
const LOOK: Duration = Duration::from_secs(60);

impl Engine {
    /// From now on, reads the accounts' plan windows at rest with `reader` (the app passes
    /// `connect::plan_reader()` once its window is shown): `check_accounts` reads them after
    /// the sign-in check, then each is read again at its pace (`cadence`), a few per pass.
    /// Asked again, it changes nothing. Never blocks.
    pub fn read_plans(&self, reader: PlanReader) {
        if self.inner.plans.set(reader).is_err() {
            return;
        }
        let weak = Arc::downgrade(&self.inner);
        self.inner.rt.spawn(async move {
            let start = tokio::time::Instant::now() + LOOK;
            let mut tick = tokio::time::interval_at(start, LOOK);
            tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
            loop {
                tick.tick().await;
                let Some(inner) = weak.upgrade() else {
                    break;
                };
                for c in inner.due_accounts(None) {
                    // Its own floor: a minute while it climbs toward its line.
                    let every = cadence::floor_of(&inner.cadence.kept(&c.id));
                    // Shared with the read, which outlives this pass.
                    let reading = Arc::clone(&inner);
                    inner
                        .rt
                        .spawn(async move { reading.read_plan(&c, every).await });
                }
            }
        });
    }

    /// The Usage page is in view: an account whose windows were not told for `cadence::FLOOR`
    /// is read now (one short CLI each, two at a time, no model called), so what it shows is
    /// fresh. Never blocks.
    pub fn read_usage(&self) {
        for c in self.inner.accounts() {
            // Shared with the read, which outlives this call.
            let inner = Arc::clone(&self.inner);
            self.inner
                .rt
                .spawn(async move { inner.read_plan(&c, cadence::FLOOR).await });
        }
    }

    /// What an account offers (who it is signed in as, its models and their efforts, its CLI's
    /// commands), as last read at rest since the start, else its models as an earlier run read
    /// them (`restore_account_models`), or an API key's models as its provider last listed them
    /// (`key_models`); None before any read, or for a connector that tells none.
    pub fn offer(&self, connector: &str) -> Option<Arc<Offer>> {
        self.inner.usage.lock().shown(connector)
    }
}

/// Whether this run knows account `c`'s models: a read of its windows told them, or it is a
/// Google account, whose models come with its own read (`google_read`), never with its windows.
fn catalogued(usage: &crate::usage::UsageBook, c: &ConnectorConfig) -> bool {
    c.kind == ConnectorKind::GoogleAccount || usage.models_told(&c.id)
}

impl Inner {
    /// Opening an account's picker needs its real catalogue, independently of recent windows
    /// from a turn or disk. A failed probe still keeps its backoff; an already read catalogue
    /// needs no extra process merely because the picker opens again.
    pub(crate) fn account_models_touched(self: &Arc<Self>, id: &str) {
        if self.plans.get().is_none() || self.pretend.get().is_some() {
            return;
        }
        // Owned by the asynchronous read; a settings borrow cannot cross its lifetime.
        let Some(c) = self
            .config
            .read()
            .connector(id)
            .filter(|c| c.kind.is_account())
            .cloned()
        else {
            return;
        };
        if catalogued(&self.usage.lock(), &c) {
            return;
        }
        // Shared with the task that outlives this gesture; it reuses the existing read gate.
        let inner = Arc::clone(self);
        self.rt
            .spawn(async move { inner.read_plan(&c, cadence::FLOOR).await });
    }

    fn accounts(&self) -> Vec<ConnectorConfig> {
        self.config
            .read()
            .connectors
            .iter()
            .filter(|c| c.kind.is_account())
            .cloned()
            .collect()
    }

    /// The accounts due a read now (`cadence`): those of a pass, a few at most, the most
    /// overdue first; with `only`, that account alone, if it is due.
    pub(crate) fn due_accounts(&self, only: Option<&str>) -> Vec<ConnectorConfig> {
        let now = now_ms();
        let on_battery = crate::power::on_battery();
        let (accounts, rotation): (Vec<ConnectorConfig>, Vec<String>) = {
            let cfg = self.config.read();
            // Copied: the accounts read below, a few, once a pass.
            let accounts = cfg
                .connectors
                .iter()
                .filter(|c| c.kind.is_account() && only.is_none_or(|id| c.id == id))
                .cloned()
                .collect();
            // Owned: the ids the switch may move to, a few, once a pass.
            let rotation = match cfg.switch.enabled {
                true => crate::chat::switch_list(&cfg)
                    .into_iter()
                    .filter(|id| !cfg.switch.out.iter().any(|o| o == id))
                    .map(str::to_string)
                    .collect(),
                false => Vec::new(),
            };
            (accounts, rotation)
        };
        let reachable =
            |c: &ConnectorConfig| self.links.lock().get(&c.id).is_none_or(|l| l.reachable());
        // Taken before the book's lock: the limits are locked on their own.
        let limited: Vec<Option<i64>> = accounts.iter().map(|c| self.limited(&c.id)).collect();
        // An account at work in the switch's list near a line (or whose windows say nothing):
        // a move may come, so the others are read at the floor.
        let near = {
            let cfg = self.config.read();
            let usage = self.usage.lock();
            rotation.iter().any(|id| {
                let k = self.cadence.kept(id);
                let at_work = k.called.is_some_and(|t| now - t < 30 * 60_000);
                at_work
                    && usage.get(id).is_none_or(|u| {
                        // The windows a read tells, live, told within the hour.
                        let mut live = u.windows.iter().filter(|(n, w)| {
                            crate::usage::read_tells(n)
                                && w.resets_at.is_none_or(|r| r > now)
                                && now - w.seen_at < cadence::STALE_MS
                        });
                        let mut any = false;
                        let close = live.any(|(n, w)| {
                            any = true;
                            w.used >= crate::chat::switch_line(&cfg, id, n) - cadence::NEAR
                        });
                        close || !any
                    })
            })
        };
        let weighed: Vec<cadence::Account> = {
            let usage = self.usage.lock();
            accounts
                .iter()
                .zip(&limited)
                .map(|(c, held)| {
                    let u = usage.get(&c.id);
                    cadence::Account {
                        kept: self.cadence.kept(&c.id),
                        // Windows its calls tell carry no catalogue: until a read tells its
                        // models, they never put its next read back.
                        told: u
                            .and_then(|u| u.oldest_seen(now))
                            .filter(|_| catalogued(&usage, c)),
                        rotation: rotation.contains(&c.id),
                        spent_until: held.or_else(|| u.and_then(|u| u.spent_reset(None, now))),
                        near,
                    }
                })
                .collect()
        };
        let due = cadence::pass(
            accounts.iter().zip(&weighed).filter(|(c, _)| reachable(c)),
            now,
            on_battery,
        );
        // Copied: each read keeps its account's settings.
        due.into_iter().cloned().collect()
    }

    /// Reads an account's plan windows, unless one was told within `every` (zero: read now),
    /// the account is signed out, or no reader was given.
    pub(crate) async fn read_plan(self: &Arc<Self>, c: &ConnectorConfig, every: Duration) {
        // A scenario's accounts read nothing: their windows are the ones it seeded.
        if self.pretend.get().is_some() {
            return;
        }
        let Some(reader) = self.plans.get().cloned() else {
            return;
        };
        if !c.kind.is_account() || self.links.lock().get(&c.id).is_some_and(|l| !l.reachable()) {
            return;
        }
        // Its CLI is started with the user's login shell's environment.
        crate::login_env::ready().await;
        let every_ms = i64::try_from(every.as_millis()).unwrap_or(i64::MAX);
        let now = now_ms();
        let (told, offered, era) = {
            let usage = self.usage.lock();
            // The oldest of the windows a read tells: one a call told lately says nothing of
            // the others.
            let told = usage.get(&c.id).and_then(|u| u.oldest_seen(now));
            (told, catalogued(&usage, c), usage.era(&c.id))
        };
        // What the account offers (its models) is read once a run even when its windows were
        // told lately, and again until a read tells them: the models an earlier run kept only
        // show meanwhile.
        if offered && told.is_some_and(|at| now - at < every_ms) {
            return;
        }
        // Whoever asks (a pass, a limit, the switch, the Usage page): never within `every` of a
        // read that worked, nor before the wait failed ones call for.
        if !self.cadence.may_read(&c.id, now, every_ms) {
            return;
        }
        // Two reads at a time, whoever asks (`cadence`).
        let _turn = self.cadence.reading.acquire().await.ok();
        // Another queued gesture may have read the catalogue, or failed, while this one
        // waited. Recheck both before starting any CLI after that wait.
        if (!offered && catalogued(&self.usage.lock(), c))
            || !self.cadence.may_read(&c.id, now_ms(), every_ms)
        {
            return;
        }
        // A call's fresh windows do not contain its model catalogue. Bypass the CLI's
        // window-only cache for the first catalogue; the engine's failure backoff still holds.
        let every = if offered { every } else { Duration::ZERO };
        let read = reader(c, &self.paths, every).await;
        // The account signed in elsewhere (or was removed) while it read: what it read is of
        // the sign-in it left, and says nothing of this one, its pace included.
        if !self.still_signed_in(c, era) {
            tracing::debug!(
                "connector {}: signed in elsewhere while read, read dropped",
                c.id
            );
            return;
        }
        match read {
            Some(Ok(limits)) => {
                let now = now_ms();
                let seen = self.seen_by(&c.id, &limits, now);
                let prev = self.cadence.kept(&c.id).interval;
                let planned = cadence::plan(prev, &seen, now, cadence::jitter());
                self.cadence.tried(&c.id, now, Some(planned));
                self.record_plan(&c.id, limits, era);
                // An account the switch may move to, read with room: a turn that waits on a
                // limit looks again (it may go there now).
                let weighed = {
                    let cfg = self.config.read();
                    cfg.switch.enabled && crate::chat::switch_list(&cfg).contains(&c.id.as_str())
                };
                if weighed && !seen.spent {
                    self.resume_limited();
                }
            }
            // A read that fails keeps the account's last figures, its next read later
            // (`cadence`). It says the account signed out only when its provider refused the
            // session for good (a refresh revoked): an expired token is the CLI's to refresh at
            // its next call, and its status file may still say signed in.
            Some(Err(why)) => {
                self.cadence.tried(&c.id, now_ms(), None);
                tracing::debug!("connector {}: the plan windows: {why}", c.id);
                if alpaa_connectors::signed_out(&why) {
                    self.link(&c.id, crate::Link::Disconnected);
                }
            }
            None => {}
        }
    }

    /// Whether account `c`'s session works, as a read of its windows tells (no model call):
    /// what tells a status file that says signed in from a session its provider refused. A read
    /// that works is recorded. Without a reader (a test, a demo) or on a scenario's machine,
    /// its status is taken at its word: no CLI is started.
    pub(crate) async fn session_works(self: &Arc<Self>, c: &ConnectorConfig) -> bool {
        if self.pretend.get().is_some() {
            return true;
        }
        let Some(reader) = self.plans.get().cloned() else {
            return true;
        };
        let era = self.usage.lock().era(&c.id);
        match reader(c, &self.paths, Duration::ZERO).await {
            Some(Ok(limits)) if self.still_signed_in(c, era) => {
                self.record_plan(&c.id, limits, era);
                true
            }
            Some(Ok(_)) => true,
            Some(Err(why)) => !alpaa_connectors::signed_out(&why),
            None => false,
        }
    }

    /// Reads account `c`'s windows if its pace says so (`cadence`: at the start, it does), as
    /// after its sign-in check; never waits for the read.
    pub(crate) fn read_plan_if_due(self: &Arc<Self>, c: &ConnectorConfig) {
        if self.due_accounts(Some(&c.id)).is_empty() {
            return;
        }
        // Shared and copied: the read runs on the engine's runtime, past this call's borrows.
        let inner = Arc::clone(self);
        let c = c.clone();
        self.rt
            .spawn(async move { inner.read_plan(&c, cadence::FLOOR).await });
    }

    /// Whether account `c`, as a read took it in `era`, still names the same sign-in: neither
    /// removed nor signed in elsewhere since (`UsageBook::era`), and its folder the one the read
    /// took (a read that copied its settings before the account moved took its era after).
    fn still_signed_in(&self, c: &ConnectorConfig, era: u64) -> bool {
        if self.usage.lock().era(&c.id) != era {
            return false;
        }
        self.config
            .read()
            .connector(&c.id)
            .is_some_and(|now| now.config_dir == c.config_dir)
    }

    /// What a read of `connector` saw against the usage book before it (`cadence::plan`): its
    /// fullest window then and now, whether one climbed toward its line, used up, and resets.
    fn seen_by(&self, connector: &str, limits: &PlanLimits, now: i64) -> cadence::Seen {
        let at_work = self
            .cadence
            .kept(connector)
            .called
            .is_some_and(|t| now - t < 30 * 60_000);
        let cfg = self.config.read();
        let usage = self.usage.lock();
        let before = usage.get(connector);
        let was = |name: &str| {
            before
                .and_then(|u| u.windows.get(name))
                .filter(|w| w.resets_at.is_none_or(|r| r > now))
                .map(|w| w.used)
        };
        // The account's own windows (every model's, or a group's: `usage::whole`): a model's own
        // at its limit sets aside that model, never the pace of the whole account.
        let every_model = |n: &str| crate::usage::read_tells(n) && crate::usage::whole(n);
        let mut seen = cadence::Seen {
            active: at_work,
            before: before.and_then(|u| {
                u.windows
                    .iter()
                    .filter(|(n, w)| every_model(n) && w.resets_at.is_none_or(|r| r > now))
                    .map(|(_, w)| w.used)
                    .reduce(f32::max)
            }),
            ..cadence::Seen::default()
        };
        for w in &limits.windows {
            let Event::Window {
                name,
                used,
                resets_in,
            } = w
            else {
                continue;
            };
            if !every_model(name) {
                continue;
            }
            let resets_at = resets_in.map(|s| now.saturating_add(s as i64 * 1000));
            seen.after = Some(seen.after.map_or(*used, |a| a.max(*used)));
            let line = crate::chat::switch_line(&cfg, connector, name);
            let rose = was(name).is_some_and(|b| used - b + cadence::EPS >= cadence::MOVED);
            if rose && *used + cadence::EPS >= line - cadence::NEAR {
                seen.climbing = true;
            }
            if *used >= 1.0 {
                seen.spent = true;
                seen.spent_reset = seen.spent_reset.max(resets_at);
            }
            if let Some(r) = resets_at.filter(|r| *r > now) {
                seen.next_reset = Some(seen.next_reset.map_or(r, |n| n.min(r)));
            }
        }
        seen
    }

    /// What a read says, to the usage book: who the account is and what it offers, the windows
    /// (they say more than what a limit's message said), the plan, and when a connector at its
    /// limit is back: their reset, or now if those that held it show room. Nothing if the
    /// connector was removed since the read was asked (`era`, taken then): its id may name
    /// another account now.
    pub(crate) fn record_plan(self: &Arc<Self>, connector: &str, limits: PlanLimits, era: u64) {
        {
            let mut usage = self.usage.lock();
            if usage.era(connector) != era {
                tracing::debug!("connector {connector}: removed while read, its read dropped");
                return;
            }
            // The offer first: another account behind the connector starts from nothing,
            // then gets what was just read of it.
            let another = match limits.offer {
                Some(offer) => usage.offer(connector, offer),
                // A CLI that tells no offer: read all the same this run (`read_plan`).
                None if usage.offered(connector).is_none() => {
                    usage.offer(connector, Offer::default())
                }
                None => false,
            };
            if another {
                tracing::info!("connector {connector}: another account signed in");
            }
            // Whether the read told only windows of groups its plan meters apart (a Google
            // account's), and some: then it told every model's.
            let (mut groups, mut every) = (false, false);
            for w in limits.windows {
                if let Event::Window {
                    name,
                    used,
                    resets_in,
                } = w
                {
                    match crate::usage::scope(&name) {
                        None => every = true,
                        Some(_) => groups |= crate::usage::whole(&name),
                    }
                    usage.window_read(connector, &name, used, resets_in);
                }
            }
            // What a limit's message said of the whole account says nothing more either.
            if groups && !every {
                usage.drop_stand_ins(connector, |k| k.is_none());
            }
            if let Some(plan) = limits.plan {
                usage.plan(connector, plan);
            }
            if let Some(count) = limits.resets {
                usage.resets(connector, count);
            }
            // Under the book's lock: a removal (which forgets the book's offer first, then the
            // kept list) comes wholly before or wholly after.
            self.keep_account_models(&usage, connector, another);
        }
        self.save_usage();
        self.relimit(connector);
        self.emit_connectors();
    }

    /// Keeps for the next start the models a read of this run told of account `connector`
    /// (`restore_account_models`), or forgets the earlier ones when `another` account signed in
    /// behind it told none.
    fn keep_account_models(&self, usage: &crate::usage::UsageBook, connector: &str, another: bool) {
        // Shared out of the book: a dozen models, written only when they changed (`Lists::keep`).
        match usage.offered(connector) {
            Some(o) if usage.models_told(connector) => {
                self.account_lists.keep(connector, &o.models)
            }
            _ if another => self.account_lists.set(connector, None),
            _ => {}
        }
    }

    /// At the start, before the window shows: each account's models as an earlier run's read
    /// told them, so its picker shows them at once, while this run's reads still ask for its
    /// catalogue (`UsageBook::models_told`). The lists of connectors gone are forgotten.
    pub(crate) fn restore_account_models(&self) {
        let cfg = self.config.read();
        let is_account = |id: &str| cfg.connector(id).is_some_and(|c| c.kind.is_account());
        self.account_lists.keep_only(is_account);
        let mut usage = self.usage.lock();
        for c in cfg.connectors.iter().filter(|c| c.kind.is_account()) {
            if let Some(list) = self.account_lists.get(&c.id) {
                // Copied: the offer owns its models; a dozen per account, once at the start.
                usage.restore_models(&c.id, list.to_vec());
            }
        }
    }
}

#[cfg(test)]
mod offer_tests;

#[cfg(test)]
pub(crate) mod tests;
