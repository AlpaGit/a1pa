//! The compactor of one conversation (docs/MEMORY.md §4): the user's compactor order, or when
//! the user set none, the light model of the conversation's connector, then the light model of
//! each other connector; the conversation's own pick is the last resort. A conversation on a
//! server of this machine with none set: its own pick alone. Each only while it can
//! take a call (signed in, under its limit): a compactor signed out or at its limit is never
//! asked again in a loop, and comes back once reconnected or reset (AGENTS.md §6,
//! docs/CONNECTORS.md §5.3). The tiers are what the catalog declares, never a provider's name.
//!
//! A turn waiting on a summary gets the next one in the order as soon as the current one fails
//! (docs/MEMORY.md §4.4). A try a turn waits on does not sit through its provider's patient
//! retries either: at the first one, it ends as an outage, so the memory hands the node to the
//! next compactor at once (§11.16), and the call in flight stops loading a provider that is down.
//! Nor does it wait for room on a full account: it goes to the first compactor of the order with
//! room, and a queued call a turn comes to wait on is handed to one the same way.

use std::sync::Weak;
use std::time::Duration;

use alpaa_core::{Admission, Ask, Block, BoxFuture, End, Event, Pick, Stop};
use alpaa_memory::{Attempt, CompactorHost, JOBS};
use tokio::sync::mpsc::unbounded_channel;
use tokio_util::sync::CancellationToken;

use crate::context::{Call, Counts, Part, Spread, Weighed};
use crate::limits::{self, Told};
use crate::{EngineEvent, Inner, Link, connect};

mod timing;

/// How long a call cut at its first retry may take to end before it is dropped.
const CUT: Duration = Duration::from_secs(2);
/// Share an outage across nodes instead of restarting the same failed transport every second.
/// Calls already running stay patient; turns remain free to use the connector directly.
const RECOVER: Duration = Duration::from_secs(30);

pub(crate) struct Compactor {
    pub inner: Weak<Inner>,
    pub id: String,
}

/// A tier of a connector's catalog (`alpaa_connectors::Model`) that a call on the side takes.
pub(crate) enum Tier {
    /// Cheap and fast: summaries, at the high effort where the model takes it (docs/MEMORY.md
    /// §4.2).
    Light,
    /// The middle model: the goal's reviewer.
    Middle,
    /// A title, a commit message: the middle model, else the light one.
    Writer,
}

impl Inner {
    fn compactor_outage(&self, pick: &Pick) {
        let until = tokio::time::Instant::now() + RECOVER;
        let mut outages = self.compactor_outages.lock();
        // Owned connector key and model table only on the first failure for this connector.
        // Nested tables allow borrowed lookups on every healthy call, without copying picks.
        if !outages.contains_key(&pick.connector) {
            outages.insert(pick.connector.clone(), Default::default());
        }
        if let Some(models) = outages.get_mut(&pick.connector) {
            if let Some(at) = models.get_mut(&pick.model) {
                *at = until;
            } else {
                // Owned model key: later nodes share this failure without holding the failed request.
                models.insert(pick.model.clone(), until);
                tracing::debug!(
                    "compactor: summary unavailable; other summaries use the next compactor for 30 s"
                );
            }
        }
    }

    /// Whether `pick`'s connector would start a call a turn waits on now, without waiting for
    /// room on its account.
    fn has_room(&self, pick: &Pick) -> bool {
        self.provider(&pick.connector).is_some_and(|p| p.room())
    }

    /// The model of `tier` that `connector` offers now (never one its provider no longer
    /// lists), at the tier's effort and normal speed; None: it offers none (a server's models
    /// declare no tier) or it is gone.
    pub(crate) fn tier_pick(&self, connector: &str, tier: Tier) -> Option<Pick> {
        // Shared out of the usage book: what its account or its key's provider told it offers
        // (taken before the settings' lock, never under it).
        let offer = self.usage.lock().offered(connector);
        let cfg = self.config.read();
        let c = cfg.connectors.iter().find(|c| c.id == connector)?;
        let o = connect::Offering::with_offer(c, offer.as_deref());
        let model = match tier {
            Tier::Light => o.light_model(),
            Tier::Middle => o.middle_model(),
            Tier::Writer => o.middle_model().or_else(|| o.light_model()),
        }?;
        // A summary at the high effort (docs/MEMORY.md §4.2); a model without that level runs at
        // its own default.
        let effort = matches!(tier, Tier::Light)
            .then_some("high")
            .filter(|e| o.takes_effort(model, e));
        // Owned: a pick names its connector, its model and its effort.
        Some(Pick {
            connector: c.id.clone(),
            model: model.to_string(),
            effort: effort.map(str::to_string),
            speed: None,
        })
    }

    /// Whether conversation `id` runs on a server of this machine (`servers::on_machine`): what
    /// reads it on the side (its summaries, its title, its goal's reviews) runs on its own model
    /// alone where the user set nothing else, and nothing of it leaves the machine.
    pub(crate) fn on_machine(&self, id: &str) -> bool {
        let Some(p) = self.pick_of(id) else {
            return false;
        };
        self.config
            .read()
            .connectors
            .iter()
            .find(|c| c.id == p.connector)
            .is_some_and(crate::servers::on_machine)
    }

    /// The compactors when the user set none, preferred first: the light model of the
    /// conversation's connector (`own`), then each other connector's, in the settings' order.
    fn light_compactors(&self, own: Option<&Pick>) -> Vec<Pick> {
        // Owned: the connectors' ids, out of the settings' lock before each is asked (which
        // reads them again), a handful.
        let ids: Vec<String> = self
            .config
            .read()
            .connectors
            .iter()
            .map(|c| c.id.clone())
            .collect();
        let first = own.map(|p| p.connector.as_str());
        first
            .into_iter()
            .chain(ids.iter().map(String::as_str).filter(|c| Some(*c) != first))
            .filter_map(|c| self.tier_pick(c, Tier::Light))
            .collect()
    }

    /// What writes this conversation's summaries now, preferred first: the user's compactors,
    /// else the light models (`light_compactors`); the conversation's own model last.
    pub(crate) fn compactor_picks(&self, id: &str) -> Vec<Pick> {
        let own = self.own_for_summaries(id);
        // Owned: the user's order, copied out of the settings' lock (a pick or two).
        let set: Vec<Pick> = self.config.read().compactor.clone();
        let order = if !set.is_empty() {
            set
        } else if self.on_machine(id) {
            // Its own model alone (below): nothing of it leaves the machine.
            Vec::new()
        } else {
            self.light_compactors(own.as_ref())
        };
        // Allocated: the order kept, with room for the conversation's own model.
        let mut picks: Vec<Pick> = Vec::with_capacity(order.len() + 1);
        // The same model of the same connector is asked once, whatever its effort.
        let has = |picks: &[Pick], p: &Pick| {
            picks
                .iter()
                .any(|q| q.connector == p.connector && q.model == p.model)
        };
        for p in order {
            if self.usable_for(&p) && !has(&picks, &p) {
                picks.push(p);
            }
        }
        if let Some(own) = own
            && self.usable_for(&own)
            && !has(&picks, &own)
        {
            picks.push(own);
        }
        // The user just wrote and the turn waits on a summary: its own model is asked once,
        // even at its usage limit (a refused request costs nothing; `compact` takes that try).
        if picks.is_empty()
            && self.compact_once(id, false)
            && let Some(own) = self.own_for_summaries(id)
            && self.reachable(&own.connector)
        {
            picks.push(own);
        }
        picks
    }

    /// The conversation's own model as a summary asks it: at the high effort where it takes it,
    /// else its own default (docs/MEMORY.md §4.2), and at its normal speed, the effort and speed
    /// the conversation chose being for its turns (a summary nobody watches is not worth paying
    /// more for).
    fn own_for_summaries(&self, id: &str) -> Option<Pick> {
        let p = self.pick_of(id)?;
        let offer = self.usage.lock().offered(&p.connector);
        let high = self
            .config
            .read()
            .connectors
            .iter()
            .find(|c| c.id == p.connector)
            .is_some_and(|c| {
                connect::Offering::with_offer(c, offer.as_deref()).takes_effort(&p.model, "high")
            });
        Some(Pick {
            // Owned: a pick names its effort.
            effort: high.then(|| "high".to_string()),
            speed: None,
            ..p
        })
    }

    /// Whether the conversation's turn may ask its own model at its limit for one summary;
    /// with `take`, that try is spent.
    fn compact_once(&self, id: &str, take: bool) -> bool {
        let chat = self.chats.lock().get(id).cloned();
        chat.is_some_and(|c| {
            let mut st = c.st.lock();
            let once = st.compact_once;
            if take {
                st.compact_once = false;
            }
            once
        })
    }
}

impl CompactorHost for Compactor {
    fn compact(
        &self,
        blocks: Vec<Block>,
        attempt: Attempt,
        stop: CancellationToken,
    ) -> BoxFuture<'static, End> {
        let admission = if attempt.urgent {
            Admission::waited()
        } else {
            Admission::new()
        };
        self.compact_promotable(blocks, attempt, stop, admission)
    }

    fn compact_promotable(
        &self,
        blocks: Vec<Block>,
        attempt: Attempt,
        stop: CancellationToken,
        admission: Admission,
    ) -> BoxFuture<'static, End> {
        let Some(inner) = self.inner.upgrade() else {
            return Box::pin(async { End::failed(Stop::Lost, "The engine stopped.") });
        };
        let mut picks = inner.compactor_picks(&self.id);
        // Rotate the configured order before filtering known outages, so removing a failed
        // candidate does not skip the next fallback at the same failure index.
        if attempt.urgent && !picks.is_empty() {
            let first = (attempt.failures as usize) % picks.len();
            picks.rotate_left(first);
        }
        {
            let now = tokio::time::Instant::now();
            let mut outages = inner.compactor_outages.lock();
            outages.retain(|_, models| {
                models.retain(|_, until| *until > now);
                !models.is_empty()
            });
            picks.retain(|p| {
                outages
                    .get(&p.connector)
                    .is_none_or(|models| !models.contains_key(&p.model))
            });
        }
        if picks.is_empty() {
            return Box::pin(async {
                End::failed(Stop::Down, "No connector can write summaries now.")
            });
        }
        // A fallback waits behind this try: it must not hold the turn through retries.
        let has_fallback = picks.len() > 1;
        // A try a turn waits on goes to the first compactor with room, rather than into a full
        // account's queue; with none, to the first.
        let first = if attempt.urgent {
            picks.iter().position(|p| inner.has_room(p)).unwrap_or(0)
        } else {
            0
        };
        // Owned by the async call below, beyond this temporary candidate list.
        let pick = picks.swap_remove(first);
        // A model at its limit is asked only for the turn's one try: the others wait.
        if inner.limited_for(&pick).is_some() && !inner.compact_once(&self.id, true) {
            return Box::pin(async {
                End::failed(Stop::Down, "The compactor is at its usage limit.")
            });
        }
        let Some(provider) = inner.provider(&pick.connector) else {
            return Box::pin(async {
                End::failed(Stop::Down, "The compactor's connector is gone.")
            });
        };
        // Owned: the call's future outlives this borrow; the tally counts it as the
        // conversation's summary.
        let id = self.id.clone();
        Box::pin(async move {
            let mut timing = timing::Timing::new(&pick, &id, &stop, attempt);
            let about = crate::tally::About {
                conversation: Some(&id),
                purpose: crate::tally::Purpose::Summary,
            };
            let (tx, mut rx) = unbounded_channel();
            let (_inbox, in_rx) = unbounded_channel();
            let system = inner.system(&id);
            let spread = weigh(&system, &blocks);
            let ask = Ask {
                pick: pick.clone(),
                system,
                blocks,
                imgs: Vec::new(),
                tools: None,
                foreground: false,
            };
            let cut = stop.child_token();
            // The call owns its stop handle; this task retains one for takeover on a retry.
            let call = provider.call_promotable(
                ask,
                tx,
                in_rx,
                cut.clone(),
                // Shared: memory can promote this queued call after this future starts, and the
                // connector tells both while it waits for room.
                admission.clone(),
            );
            let call = alpaa_connectors::latency::summary(timing.id(), call);
            tokio::pin!(call);
            let mut spent = false;
            let mut told: Vec<Told> = Vec::new();
            let mut retried: Option<String> = None;
            let mut pending_retry: Option<String> = None;
            let mut drop_at = tokio::time::Instant::now();
            let mut counts = Counts::default();
            let mut priority_seen = admission.promoted();
            // Looks again for a compactor with room while a call a turn waits on is queued.
            let mut pulse = tokio::time::interval_at(
                tokio::time::Instant::now() + timing::PULSE,
                timing::PULSE,
            );
            pulse.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            let end = loop {
                let changed = admission.changed();
                tokio::pin!(changed);
                changed.as_mut().enable();
                if admission.promoted()
                    && has_fallback
                    && retried.is_none()
                    && let Some(why) = pending_retry.take()
                {
                    tracing::debug!(
                        "compactor: a turn waits; the next compactor takes over ({why})"
                    );
                    cut.cancel();
                    retried = Some(why);
                    drop_at = tokio::time::Instant::now() + CUT;
                }
                if admission.promoted()
                    && admission.queued()
                    && retried.is_none()
                    && !provider.room()
                    && picks.iter().any(|p| inner.has_room(p))
                {
                    tracing::debug!(
                        "compactor: a turn waits and this account is full; the next compactor with room takes over"
                    );
                    cut.cancel();
                    // Owned: the reason travels with the failure that hands the node over.
                    retried =
                        Some("its account has no room for a call a turn waits on".to_string());
                    drop_at = tokio::time::Instant::now() + CUT;
                }
                tokio::select! {
                    Some(ev) = rx.recv() => {
                            if let Event::Retry { why, .. } = &ev {
                                inner.compactor_outage(&pick);
                                // Keep the owned reason across a later promotion; the event is consumed below.
                                pending_retry = Some(why.clone());
                            }
                            spent |= account_seen(&inner, &pick, ev, &mut told, about, &mut counts);
                    },
                    end = &mut call => break end,
                    () = admission.promotion(), if !priority_seen => {
                        priority_seen = true;
                        timing.promoted();
                    },
                    () = &mut changed => {},
                    _ = pulse.tick(), if admission.promoted() && admission.queued() => {},
                    _ = tokio::time::sleep_until(drop_at), if retried.is_some() => break End::default(),
                }
            };
            while let Ok(ev) = rx.try_recv() {
                spent |= account_seen(&inner, &pick, ev, &mut told, about, &mut counts);
            }
            timing.finish(&end, retried.is_some());
            inner.told_side(&pick, Weighed { id: &id, spread }, counts);
            if spent {
                inner.save_usage();
                inner.emit_connectors();
            }
            if let Some(why) = retried
                && !end.ok
                && matches!(
                    end.stop,
                    None | Some(Stop::Lost | Stop::Down | Stop::Unknown)
                )
            {
                return End::failed(Stop::Down, why);
            }
            if !end.ok && matches!(end.stop, Some(Stop::Down | Stop::Unknown)) {
                inner.compactor_outage(&pick);
            }
            match end.stop {
                Some(Stop::Auth) => inner.link(&pick.connector, Link::Disconnected),
                // What the limit binds is set aside: the compactor's model, or its account.
                Some(Stop::Limit) => {
                    let scope = limits::refusal_scope(&pick.model, &told, &end.text);
                    inner.limit(&pick, scope, &told);
                }
                None if end.ok => {
                    if let Some(models) = inner.compactor_outages.lock().get_mut(&pick.connector) {
                        models.remove(&pick.model);
                    }
                    inner.link(&pick.connector, Link::Connected);
                    inner.unlimit(&pick);
                    inner.relimit(&pick.connector);
                }
                _ if !told.is_empty() => inner.relimit(&pick.connector),
                _ => {}
            }
            end
        })
    }

    fn jobs(&self) -> usize {
        let Some(inner) = self.inner.upgrade() else {
            return JOBS;
        };
        let picks = inner.compactor_picks(&self.id);
        match picks.first().and_then(|p| {
            inner
                .provider(&p.connector)
                .map(|prov| prov.caps(&p.model).concurrency)
        }) {
            Some(c) if c > 0 => JOBS.min(c as usize),
            _ => JOBS,
        }
    }

    fn made(&self, _part: alpaa_core::Part) {
        if let Some(inner) = self.inner.upgrade() {
            let _ = inner.events.send(EngineEvent::Memory {
                id: self.id.clone(),
            });
        }
    }
}

/// Where a compaction's context goes (`context`): the system prompt, the compactor's view by
/// level, the task with its ruler (and the note after a line too long), the source it compresses.
fn weigh(system: &str, blocks: &[Block]) -> Spread {
    let asked = alpaa_memory::text::asked(blocks);
    let mut s = Spread::of(Call::Compaction, 0);
    s.add(Part::System, system.len());
    s.add_view(&blocks[..asked.view]);
    s.add(Part::Task, asked.task + asked.note);
    s.add(Part::Source, asked.source);
    s
}

/// `account`, the usage also seen for the call's spread (`counts`).
pub(crate) fn account_seen(
    inner: &Inner,
    pick: &Pick,
    ev: Event,
    told: &mut Vec<Told>,
    about: crate::tally::About<'_>,
    counts: &mut Counts,
) -> bool {
    if let Event::Usage(u) = &ev {
        counts.see(*u);
    }
    account(inner, pick, ev, told, about)
}

/// Counts what a call with no tool spent (a compaction, a title, a side question, a commit
/// message: `about`); answers whether it was usage. `told`: the plan windows it told.
pub(crate) fn account(
    inner: &Inner,
    pick: &Pick,
    ev: Event,
    told: &mut Vec<Told>,
    about: crate::tally::About<'_>,
) -> bool {
    match ev {
        Event::Usage(u) => {
            let micros = (inner.pricer)(pick, &u);
            inner.count(pick, pick.speed.as_deref(), u, micros, about);
            true
        }
        Event::Window {
            name,
            used,
            resets_in,
        } => inner.told_window(pick, &name, used, resets_in, told),
        _ => false,
    }
}

#[cfg(test)]
mod tests;
