//! Usage per connector: tokens and cost today and in all, plan windows as providers report them
//! (docs/CONNECTORS.md §3). Kept in `usage.json`, written off the caller's thread.
//!
//! A window binds every model of its account (`five_hour`, `seven_day`), or one model or family
//! of models (`seven_day_opus`): `scope` tells which. The gauge shows the account's own.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;

use alpaa_connectors::{Offer, OfferedModel};
use alpaa_core::Usage;
use serde::{Deserialize, Serialize};

use crate::connect;
use crate::tally::Spend;

mod file;
pub mod order;
mod pace;
pub mod said;
pub use pace::{Pace, ahead, pace, window_length};

/// A window this full is used up: the provider refuses until it resets.
pub(crate) const SPENT: f32 = 0.995;
/// The same, for the interfaces: a window used up shows no pace.
pub const SPENT_SHOWN: f32 = SPENT;

/// A window this full may be the one a usage limit stopped at, when none is used up (windows
/// read a while before the refusal).
const FULL: f32 = 0.9;

/// The window a connector makes from a usage limit's message when nothing told one: its reset,
/// as the words say it.
pub const LIMIT: &str = "limit";

/// Whether a window is only what a limit's message said (`limit`, or `limit:<model>` once the
/// limit is known to bind one model): a stand-in until a window the provider reads says more.
pub fn stand_in(name: &str) -> bool {
    name == LIMIT || name.strip_prefix(LIMIT).is_some_and(|r| r.starts_with(':'))
}

/// Whether a read of the account at rest tells window `name` (its five hours, its week, a
/// family's week): neither a stand-in nor a window kept under a model's name, which only a
/// call tells.
pub fn read_tells(name: &str) -> bool {
    !stand_in(name) && !name.contains(':') && !OF_THE_CALL.contains(&name)
}

/// Windows of one model that do not name it: Claude Code's weekly allowance of the model a
/// response came from ("per-model bucket", which its messages call the Fable limit).
const OF_THE_CALL: [&str; 1] = ["seven_day_overage_included"];

/// What a window binds: one model, or one family of models, of its account, by its key (`opus`
/// for `seven_day_opus`, `gpt-6.1-sol` for `limit:gpt-6.1-sol`); None: every model of it.
pub fn scope(name: &str) -> Option<&str> {
    if let Some((_, key)) = name.split_once(':') {
        return Some(key);
    }
    if OF_THE_CALL.contains(&name) {
        // Kept from before its model was known: it binds no model it could name.
        return Some(name);
    }
    name.rsplit_once('_')
        .map(|(_, last)| last)
        .filter(|w| connect::is_range(w))
}

/// Whether window `name` is a five hours or a week of the account's own: one that binds every
/// model, or every model of a group its plan meters apart (a Google account's Gemini models, its
/// Claude and GPT models: `five_hour_gemini`), never a family's allowance (`seven_day_opus`).
pub fn whole(name: &str) -> bool {
    scope(name).is_none_or(|key| alpaa_connectors::antigravity::QUOTA_GROUPS.contains(&key))
}

/// Where window `name` comes among an account's windows, as every front end lists them: the
/// account's own first, a group's next (in its plan's order: Gemini's, then Claude's and GPT's),
/// a family's or a model's last; the shorter first within each.
pub fn rank(name: &str) -> (u8, usize, Option<i64>) {
    let key = scope(name);
    let group = key.and_then(|k| {
        alpaa_connectors::antigravity::QUOTA_GROUPS
            .iter()
            .position(|g| *g == k)
    });
    let kind = match (key, group) {
        (None, _) => 0,
        (Some(_), Some(_)) => 1,
        (Some(_), None) => 2,
    };
    (kind, group.unwrap_or(0), window_length(name))
}

/// Whether a window of scope `window` (`scope`) counts for a limit of scope `key`: the same, or
/// one that binds the limit's model (a Google account's `gemini` week holds back a limit of
/// `gemini-4-neon`, Claude Code's `seven_day_opus` one of `claude-opus-5-5`).
fn counts_for(window: Option<&str>, key: Option<&str>) -> bool {
    match (window, key) {
        (Some(w), Some(k)) => connect::binds(w, k),
        (w, k) => w == k,
    }
}

/// The name a window a call on `model` told is kept under: one of the call's model that does
/// not name it (`OF_THE_CALL`) is kept as that model's.
pub fn of_call(name: &str, model: &str) -> String {
    if OF_THE_CALL.contains(&name) {
        format!("{name}:{model}")
    } else {
        name.to_string()
    }
}

/// How full a window counts: used up is used up, however the provider rounds it.
fn fill(w: &Window) -> f32 {
    if w.used >= SPENT { 1.0 } else { w.used }
}

/// A plan limit window: how much is used (0..=1) and when it resets (ms since the epoch).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Window {
    pub used: f32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resets_at: Option<i64>,
    /// When it was reported.
    pub seen_at: i64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ConnectorUsage {
    /// The local day `today` counts.
    #[serde(default)]
    pub day: String,
    #[serde(default)]
    pub today: Usage,
    #[serde(default)]
    pub today_micros: u64,
    #[serde(default)]
    pub total: Usage,
    #[serde(default)]
    pub total_micros: u64,
    /// Turns' and compactions' shares of today's cost.
    #[serde(default)]
    pub today_compaction_micros: u64,
    /// The share of today's cost each speed beyond normal took (`fast`, `ultrafast`): nothing
    /// written while every call ran at the normal speed.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub today_speed_micros: BTreeMap<String, u64>,
    #[serde(default)]
    pub windows: BTreeMap<String, Window>,
    /// An account's plan (`max`, `pro`, `plus`…), as its CLI tells it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plan: Option<String>,
    /// Who an account is signed in as, as its CLI tells it: another one behind the same
    /// connector starts its windows and plan again from nothing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub identity: Option<String>,
    /// Who it was signed in as before its identity changed behind it, and when: its card says
    /// so for a while (`changed`), so the user knows why its usage started again. Nothing
    /// written while it never changed, nor once said long enough.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub was: Option<Was>,
    /// A ChatGPT account's banked resets (a reserve the user spends at will, one at a time), as
    /// Codex's app server last counted them; None: never told.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resets: Option<u32>,
    /// What it spent this month, faster speeds' shares apart: filled for the interfaces from the
    /// tally (`tally::Tally::month`), which holds it day by day; never written to the book.
    #[serde(default, skip_serializing_if = "Spend::is_empty")]
    pub month: Spend,
    /// The automatic switch's moves away from it today, the latest last (`MOVES_KEPT` at most):
    /// the Usage page's history of the day. Nothing written on a day without one.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub today_moves: Vec<Moved>,
}

/// A move of the automatic switch away from a connector: when (ms since the epoch), to which
/// connector, and why (`Mark::why`, said by `marks::switch_why`). Written as `[at, to, why]`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Moved(pub i64, pub String, pub String);

/// Who an account was signed in as before another identity came behind it, and when (ms since
/// the epoch). Written as `[who, at]`.
// Clone: part of the usage the interfaces are sent, copied with it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Was(pub String, pub i64);

/// How long a card says an account's identity changed behind it: a week, long enough for a
/// user who opens the settings now and then.
pub const CHANGE_SHOWN: i64 = 7 * 24 * 3_600_000;

/// Whether two identities a CLI told are one account, as everything that compares them says it
/// (another account behind a connector, two connectors signed in as one): an address's case and
/// its surrounding blanks aside.
pub fn same_account(a: &str, b: &str) -> bool {
    a.trim().eq_ignore_ascii_case(b.trim())
}

/// The moves a connector keeps for its day: a page of history, never a log.
pub const MOVES_KEPT: usize = 50;

impl ConnectorUsage {
    /// What the gauge shows: the most used live window of the account's own (`whole`: a model's
    /// own window shows on that model, once it stops it). Of two used up, the one that resets
    /// first: when the account is back (`limit_resets_at`).
    pub fn top_window(&self, now: i64) -> Option<(&str, &Window)> {
        self.top_where(now, whole)
    }

    /// The most used live window that binds `model`: the account's, and that model's own.
    pub fn top_window_for(&self, model: &str, now: i64) -> Option<(&str, &Window)> {
        self.top_where(now, |name| {
            scope(name).is_none_or(|key| connect::binds(key, model))
        })
    }

    fn top_where(&self, now: i64, keep: impl Fn(&str) -> bool) -> Option<(&str, &Window)> {
        let reset = |w: &Window| w.resets_at.unwrap_or(i64::MAX);
        self.windows
            .iter()
            .filter(|(n, w)| keep(n) && w.resets_at.is_none_or(|r| r > now))
            .max_by(|a, b| {
                fill(a.1)
                    .total_cmp(&fill(b.1))
                    .then_with(|| reset(b.1).cmp(&reset(a.1)))
            })
            .map(|(n, w)| (n.as_str(), w))
    }

    /// Who the account was and who it is now, when its identity changed behind it less than
    /// `CHANGE_SHOWN` before `now`: what its card says.
    pub fn changed(&self, now: i64) -> Option<(&str, &str)> {
        let was = self.was.as_ref().filter(|w| now - w.1 < CHANGE_SHOWN)?;
        Some((was.0.as_str(), self.identity.as_deref()?))
    }

    /// As of local day `day`: what `today` counted on another day counts nothing now.
    pub fn as_of(&self, day: &str) -> ConnectorUsage {
        if self.day == day {
            return self.clone();
        }
        ConnectorUsage {
            day: day.to_string(),
            today: Usage::default(),
            today_micros: 0,
            today_compaction_micros: 0,
            today_speed_micros: BTreeMap::new(),
            today_moves: Vec::new(),
            ..self.clone()
        }
    }

    /// When a limit of `scope` (`scope`'s key; None: the whole account's) lifts, as that scope's
    /// windows say: the first reset of the used-up live ones (else of the nearly full ones).
    /// Another window still used up then refuses the next call, which sets the connector aside
    /// again until that one resets: never longer than needed.
    pub fn limit_resets_at(&self, scope: Option<&str>, now: i64) -> Option<i64> {
        self.spent_reset(scope, now)
            .or_else(|| self.first_reset(scope, FULL, now))
    }

    /// The first reset of `scope`'s used-up live windows.
    pub fn spent_reset(&self, scope: Option<&str>, now: i64) -> Option<i64> {
        self.first_reset(scope, SPENT, now)
    }

    fn first_reset(&self, key: Option<&str>, least: f32, now: i64) -> Option<i64> {
        self.live(key, now)
            .filter(|(_, w)| w.used >= least)
            .filter_map(|(_, w)| w.resets_at)
            .min()
    }

    /// Whether a live window of `scope` is used up, a stand-in or not.
    pub fn spent_any(&self, scope: Option<&str>, now: i64) -> bool {
        self.live(scope, now).any(|(_, w)| w.used >= SPENT)
    }

    /// The windows of `scope` the provider told used up and live: what a limit is known to wait
    /// on (a stand-in only says what a message said).
    pub fn spent(&self, scope: Option<&str>, now: i64) -> Vec<String> {
        self.live(scope, now)
            .filter(|(n, w)| w.used >= SPENT && !stand_in(n))
            .map(|(n, _)| n.to_string())
            .collect()
    }

    /// The windows that have not reset yet and count for `scope` (`counts_for`).
    fn live<'a>(
        &'a self,
        key: Option<&'a str>,
        now: i64,
    ) -> impl Iterator<Item = (&'a str, &'a Window)> + 'a {
        self.windows
            .iter()
            .filter(move |(n, w)| counts_for(scope(n), key) && w.resets_at.is_none_or(|r| r > now))
            .map(|(n, w)| (n.as_str(), w))
    }

    /// When the provider told the oldest of the live windows a read tells (ms since the epoch):
    /// a call that tells only some leaves the others to a read. Stand-ins are not its word, and a
    /// window kept under a model's name (`name:model`) only a call tells.
    pub fn oldest_seen(&self, now: i64) -> Option<i64> {
        self.windows
            .iter()
            .filter(|(n, w)| read_tells(n) && w.resets_at.is_none_or(|r| r > now))
            .map(|(_, w)| w.seen_at)
            .min()
    }

    /// When the provider last told a window (ms since the epoch): stand-ins are not its word.
    pub fn seen_at(&self) -> Option<i64> {
        self.windows
            .iter()
            .filter(|(n, _)| !stand_in(n))
            .map(|(_, w)| w.seen_at)
            .max()
    }

    /// Stand-in `name` says nothing more: reset as of `now`, unused. It stays under its name,
    /// newer than any copy of it, so that a merge with another process's copy of the file (the
    /// latest report of each window wins) never brings it back.
    fn void(&mut self, name: &str, now: i64) -> bool {
        match self.windows.get_mut(name) {
            Some(w) if w.resets_at.is_none_or(|r| r > now) => {
                *w = Window {
                    used: 0.0,
                    resets_at: Some(now),
                    seen_at: now.max(w.seen_at + 1),
                };
                true
            }
            _ => false,
        }
    }
}

pub struct UsageBook {
    path: PathBuf,
    pub by: BTreeMap<String, ConnectorUsage>,
    /// What each account offers (its models, its CLI's commands), as this run's reads told it:
    /// in memory, read again at rest; an account's models alone are also kept for the next start
    /// (`plans::restore_account_models`).
    offers: BTreeMap<String, Arc<Offer>>,
    /// What an account shows while no read of this run told its models: an earlier run's models,
    /// with what this run's reads told besides (`shown`). Never what a choice is weighed
    /// against: a model missing there may be a newer one.
    restored: BTreeMap<String, Arc<Offer>>,
    /// How many times each connector id stopped naming the account it named in this run
    /// (`era`): removed, or signed in elsewhere.
    eras: BTreeMap<String, u64>,
}

/// The local day, as `ConnectorUsage::day` names it.
pub fn today() -> String {
    chrono::Local::now().format("%Y-%m-%d").to_string()
}

impl UsageBook {
    fn entry(&mut self, connector: &str) -> &mut ConnectorUsage {
        let day = today();
        let u = self.by.entry(connector.to_string()).or_default();
        if u.day != day {
            *u = u.as_of(&day);
        }
        u
    }

    /// What a request used and cost, at the speed it ran at (None: normal).
    pub fn add(
        &mut self,
        connector: &str,
        usage: Usage,
        micros: u64,
        compaction: bool,
        speed: Option<&str>,
    ) {
        let u = self.entry(connector);
        u.today.add(usage);
        u.total.add(usage);
        u.today_micros += micros;
        u.total_micros += micros;
        if compaction {
            u.today_compaction_micros += micros;
        }
        if let Some(speed) = speed.filter(|_| micros > 0) {
            // Keyed by the speed's word: a few at most, written with the book.
            *u.today_speed_micros.entry(speed.to_string()).or_default() += micros;
        }
    }

    /// The automatic switch moved a conversation from `from` to `to`, for `why`.
    pub fn moved(&mut self, from: &str, to: &str, why: &str) {
        let now = chrono::Utc::now().timestamp_millis();
        let u = self.entry(from);
        if u.today_moves.len() >= MOVES_KEPT {
            u.today_moves.remove(0);
        }
        // Owned: the book keeps them, a few words once per move.
        u.today_moves
            .push(Moved(now, to.to_string(), why.to_string()));
    }

    /// A window a call told.
    pub fn window(&mut self, connector: &str, name: &str, used: f32, resets_in: Option<u64>) {
        let now = crate::limits::now_ms();
        let u = self.entry(connector);
        u.windows.insert(
            name.to_string(),
            Window {
                used: used.clamp(0.0, 1.0),
                resets_at: resets_in.map(|s| now + s as i64 * 1000),
                seen_at: now,
            },
        );
    }

    /// A window read from the account itself (`plans`): it says more than what a limit's message
    /// said of the models it binds (the same scope, or one of its models: a Google account's
    /// `gemini` week and `limit:gemini-4-neon`), so that stand-in says nothing more
    /// (docs/CONNECTORS.md §4).
    pub fn window_read(&mut self, connector: &str, name: &str, used: f32, resets_in: Option<u64>) {
        if !stand_in(name) {
            let key = scope(name);
            self.drop_stand_ins(connector, |k| counts_for(key, k));
        }
        self.window(connector, name, used, resets_in);
    }

    /// Window `name`, as given (a stand-in, once its limit knows what it binds).
    pub fn put(&mut self, connector: &str, name: &str, w: Window) {
        self.entry(connector).windows.insert(name.to_string(), w);
    }

    /// The live stand-ins of a connector whose scope `lifted` says lifted say nothing more:
    /// what they guessed is over. Answers whether one did.
    pub fn drop_stand_ins(
        &mut self,
        connector: &str,
        lifted: impl Fn(Option<&str>) -> bool,
    ) -> bool {
        let now = crate::limits::now_ms();
        let Some(u) = self.by.get_mut(connector) else {
            return false;
        };
        let names: Vec<String> = u
            .windows
            .keys()
            .filter(|n| stand_in(n) && lifted(scope(n)))
            .cloned()
            .collect();
        let mut voided = false;
        for n in names {
            voided |= u.void(&n, now);
        }
        voided
    }

    /// An account's plan, as its CLI tells it.
    pub fn plan(&mut self, connector: &str, plan: String) {
        self.entry(connector).plan = Some(plan);
    }

    /// A ChatGPT account's banked resets, as its app server counts them.
    pub fn resets(&mut self, connector: &str, count: u32) {
        // Kept for an account that has had some: one that never had any writes nothing.
        let u = self.entry(connector);
        if count > 0 || u.resets.is_some() {
            u.resets = Some(count);
        }
    }

    /// What an account offers, as its CLI tells it. Signed in as someone else than before, its
    /// windows and plan were another account's: they start again from nothing (what it spent
    /// through the app stays, it was spent). Answers whether the identity changed.
    pub fn offer(&mut self, connector: &str, mut offer: Offer) -> bool {
        let mut changed = false;
        if let Some(who) = offer.identity.as_deref() {
            let now = crate::limits::now_ms();
            let u = self.entry(connector);
            changed = u
                .identity
                .as_deref()
                .is_some_and(|before| !same_account(before, who));
            if changed {
                u.windows.clear();
                u.plan = None;
                u.resets = None;
                // Moved, not copied: the identity before is replaced just below.
                u.was = u.identity.take().map(|before| Was(before, now));
            } else if u.was.as_ref().is_some_and(|w| now - w.1 >= CHANGE_SHOWN) {
                // Said long enough: its bytes leave the file.
                u.was = None;
            }
            // The same account told in other letters keeps the spelling it was first told in.
            if u.identity.is_none() {
                // Kept in the book (saved with it): the offer itself is not.
                u.identity = Some(who.to_string());
            }
        }
        // Models this read told, or another account behind the connector: an earlier run's
        // list no longer stands for this run's.
        if !offer.models.is_empty() || changed {
            self.restored.remove(connector);
        } else if let Some(shown) = self.restored.get_mut(connector) {
            // What this read told shows with the earlier run's models. Copied: the dozen models
            // and the few commands, once per such read (minutes apart, until one tells the
            // models); the shared offers may still be lent to a reader.
            *shown = Arc::new(Offer {
                identity: offer.identity.clone(),
                models: shown.models.clone(),
                commands: offer.commands.clone(),
            });
        }
        // A read whose model list did not answer (its CLI slow to start, at the app's start)
        // says nothing of the models: the same account's last ones stand.
        if offer.models.is_empty()
            && !changed
            && let Some(before) = self.offers.get(connector)
        {
            // Copied: the dozen models of the offer kept, once per such read (minutes apart);
            // the shared offer may still be lent to a reader, so it is not taken apart.
            offer.models = before.models.clone();
        }
        // Shared: a reader takes it without copying its lists of models and commands, and the
        // next read replaces it whole. The key is owned by the map.
        self.offers.insert(connector.to_string(), Arc::new(offer));
        changed
    }

    /// An account's models as an earlier run's read told them, at the start: its picker shows
    /// them at once, and this run's reads still ask for its catalogue (`models_told`) until one
    /// tells it. Nothing if this run has already read the account.
    pub fn restore_models(&mut self, connector: &str, models: Vec<OfferedModel>) {
        if models.is_empty() || self.offers.contains_key(connector) {
            return;
        }
        // Owned: the map keeps the id, once per account at the start.
        self.restored.insert(
            connector.to_string(),
            Arc::new(Offer {
                identity: None,
                models,
                commands: Vec::new(),
            }),
        );
    }

    /// Whether a read of this run told the account's models: until one does, every read asks
    /// again (its picker shows the last run's models meanwhile, else the kind's catalog).
    pub fn models_told(&self, connector: &str) -> bool {
        self.offers
            .get(connector)
            .is_some_and(|o| !o.models.is_empty())
    }

    /// Which account `connector` names now: the same answer before and after a read that awaits
    /// says it was neither removed nor signed in elsewhere meanwhile (its id may be given to a
    /// new one since, or its sign-in be another).
    pub fn era(&self, connector: &str) -> u64 {
        // Never removed nor signed in elsewhere in this run: its first era, not a value made up.
        self.eras.get(connector).copied().unwrap_or(0)
    }

    /// Connector `connector` now signs in elsewhere (`Engine::sign_in_apart`): a read asked of
    /// its sign-in before tells nothing of this one and records nothing (`era`). What it showed
    /// stays until a read of the new sign-in says who it is (`offer`).
    pub fn signed_in_elsewhere(&mut self, connector: &str) {
        // Owned: the map keeps the id, once per such sign-in.
        *self.eras.entry(connector.to_string()).or_insert(0) += 1;
    }

    /// A connector removed: who its account was, its windows, its plan and its offer go, and a
    /// read asked of it before records nothing (`era`).
    pub fn forget_account(&mut self, connector: &str) {
        self.offers.remove(connector);
        self.restored.remove(connector);
        self.signed_in_elsewhere(connector);
        if let Some(u) = self.by.get_mut(connector) {
            u.identity = None;
            u.was = None;
            u.plan = None;
            u.resets = None;
            u.windows.clear();
        }
    }

    /// What an account offers, as last read since the start; an API key: its provider's list.
    /// What a choice is weighed against (None: any model stands).
    pub fn offered(&self, connector: &str) -> Option<Arc<Offer>> {
        // A share of the offer, not a copy.
        self.offers.get(connector).map(Arc::clone)
    }

    /// What an account shows to the user: `offered`, else, until a read of this run tells its
    /// models, the models an earlier run read (`restore_models`).
    pub fn shown(&self, connector: &str) -> Option<Arc<Offer>> {
        // A share of the offer, not a copy.
        self.restored
            .get(connector)
            .or_else(|| self.offers.get(connector))
            .map(Arc::clone)
    }

    /// `(connector, alias_id, resolved_model)` for every offered model whose CLI alias resolves to
    /// a different concrete model id, so read-time Analytics valuation maps aliases accurately.
    pub(crate) fn offered_aliases(&self) -> Vec<(String, String, String)> {
        // Allocated once per Analytics read: only the handful of aliases whose resolved id differs.
        let mut out = Vec::new();
        for (cid, offer) in &self.offers {
            for m in &offer.models {
                if !m.model.is_empty() && m.model != m.id {
                    out.push((cid.clone(), m.id.clone(), m.model.clone()));
                }
            }
        }
        for (cid, offer) in &self.restored {
            if self.offers.get(cid).is_some_and(|o| !o.models.is_empty()) {
                continue;
            }
            for m in &offer.models {
                if !m.model.is_empty() && m.model != m.id {
                    out.push((cid.clone(), m.id.clone(), m.model.clone()));
                }
            }
        }
        out
    }

    /// As recorded (`today` may count an earlier day: see `ConnectorUsage::as_of`).
    pub fn get(&self, connector: &str) -> Option<&ConnectorUsage> {
        self.by.get(connector)
    }

    /// As of today.
    pub fn current(&self, connector: &str) -> ConnectorUsage {
        let day = today();
        self.by
            .get(connector)
            .map(|u| u.as_of(&day))
            .unwrap_or_else(|| ConnectorUsage {
                day,
                ..ConnectorUsage::default()
            })
    }
}

#[cfg(test)]
mod tests;
