//! The automatic switch (docs/CONNECTORS.md §4): off unless the user turns it on. Before each
//! turn, it weighs the connectors of the user's list for the turn's model (`policy`): the
//! strategy they picked, the lines (the five hours', the week's if it has one), a delay between
//! two moves, a move only toward a connector clearly better, never back where it just left unless
//! that one recovered. An account the user picked by hand stays until it reaches its own line. A
//! connector at its limit is set aside until it resets, so two connectors at their limits never
//! hand a turn back and forth: with none left, the turn waits for the first reset.
//!
//! Each connector is judged for the model the turn would run on there: a limit of Opus on an
//! account moves a turn on Opus, never one on Sonnet.

pub(crate) mod change;
mod policy;
pub(crate) mod started;

use std::sync::Arc;

use alpaa_core::Pick;

use policy::{Ask, Bar, Candidate, Choice, Left, Lines, Seen, Span, Why};
pub use policy::{LINE, Strategy};

use crate::config::{Config, ConnectorKind};
use crate::connect::{self, Offering};
use crate::limits::now_ms;
use crate::{EngineEvent, Inner};

/// The pick for this turn: the conversation's, unless a permanent model redirect (`redirect`),
/// a project tie (`to_project`) or the automatic switch (`policy`) moves it.
pub(super) fn choose_pick(inner: &Arc<Inner>, id: &str) -> Option<Pick> {
    let mut pick = inner.runnable(inner.pick_of(id)?);
    // A permanent redirect matching the current pick takes precedence over a pending project tie,
    // clearing `to_project` in a single move without emitting two marks.
    if let Some(redirected) = redirect_pick(inner, id, &pick) {
        return Some(redirected);
    }
    if let Some(moved) = to_project(inner, id, &pick) {
        pick = moved;
    }
    let cfg = inner.config.read().clone();
    if !cfg.switch.enabled || !list(&cfg).contains(&pick.connector.as_str()) {
        return Some(pick);
    }
    match decide(inner, &cfg, id, &pick, false) {
        // Its effort and speed as the connector it moves to runs them; if that destination matches
        // a permanent model redirect toward a usable connector distinct from the one we left,
        // apply it before the turn starts.
        Some((to, why, left)) => {
            let next =
                move_pick(inner, id, &pick, &to, &why, Some(left)).map(|p| inner.runnable(p))?;
            if let Some(target) = crate::redirect::resolve_inner(inner, &next)
                && target.connector != pick.connector
                && inner.usable_for(&target)
            {
                return Some(apply_redirect(inner, id, &next, target));
            }
            Some(next)
        }
        None => Some(pick),
    }
}

/// Applies a permanent model redirect rule (`redirect`) to conversation `id` if one matches `pick`.
fn redirect_pick(inner: &Arc<Inner>, id: &str, pick: &Pick) -> Option<Pick> {
    let chosen = inner
        .pick_of(id)
        .filter(|p| p.connector == pick.connector && p.model == pick.model);
    // Cloned: carries the conversation's chosen effort (not the resolved default) into matching.
    let base = Pick {
        effort: chosen.map_or_else(|| pick.effort.clone(), |p| p.effort),
        ..pick.clone()
    };
    let next = crate::redirect::resolve_inner(inner, &base)?;
    Some(apply_redirect(inner, id, pick, next))
}

/// Persists a resolved redirect `next` on conversation `id`, pinning `by_hand = true` so
/// threshold-based rotation keeps the target account while it stays under its lines. Emits a
/// switch mark/event only when connector or model actually changed (never for an effort-only
/// adjustment on the same connector and model).
fn apply_redirect(inner: &Arc<Inner>, id: &str, pick: &Pick, next: Pick) -> Pick {
    let changed_target = pick.connector != next.connector || pick.model != next.model;
    if changed_target {
        inner.mark_pick(id, pick, &next, crate::redirect::WHY);
        if let Some(chat) = inner.chats.lock().get(id) {
            chat.st.lock().moved = None;
        }
    }
    inner.convs.lock().update(id, |m| {
        // Cloned: the conversation meta keeps its redirected pick.
        m.pick = Some(next.clone());
        m.to_project = false;
        // User's explicit redirect target: rotation stays on this account until its own line.
        m.by_hand = true;
    });
    if changed_target {
        inner
            .usage
            .lock()
            .moved(&pick.connector, &next.connector, crate::redirect::WHY);
        inner.save_usage();
    }
    inner.emit_conversations();
    if changed_target {
        inner.emit_connectors();
        inner.emit(EngineEvent::Switched {
            // Owned: the event carries the conversation id, connector ids and reason.
            id: id.to_string(),
            from: pick.connector.clone(),
            to: next.connector.clone(),
            why: crate::redirect::WHY.to_string(),
        });
    }
    inner.runnable(next)
}

/// The switch's last move of a conversation (`ChatState::moved`), in memory. Cloned out of the
/// conversation's lock, once per turn weighed.
#[derive(Clone, Debug)]
pub(crate) struct Moved {
    /// When (ms).
    pub at: i64,
    /// The connector it left, and the one it went to: the bar holds while the turn is there.
    pub from: String,
    pub to: String,
    /// What the connector left looked like then (None: nothing measured, the bar is light).
    pub left: Option<Left>,
}

/// The switch's lines, as the settings say them.
pub(crate) fn lines(cfg: &Config) -> Lines {
    Lines {
        short: cfg.switch.short_line,
        week: cfg.switch.week_line,
    }
}

/// The line of window `name` on connector `connector`: its own, or the switch's for its span.
pub(crate) fn line(cfg: &Config, connector: &str, name: &str) -> f32 {
    lines(cfg).of(cfg.switch.window.get(connector).copied(), span(name))
}

/// Where the switch moves conversation `id` from `pick`, and why (`Mark::why`), with what the
/// connector it leaves looked like; None: it stays. `failed`: its connector just failed (signed
/// out, at its limit): it must go if it can.
fn decide(
    inner: &Arc<Inner>,
    cfg: &Config,
    id: &str,
    pick: &Pick,
    failed: bool,
) -> Option<(String, String, Left)> {
    let order = list(cfg);
    let current = order.iter().position(|c| *c == pick.connector)?;
    let now = now_ms();
    // Allocated: one candidate per connector of the list, once per turn.
    let candidates: Vec<Candidate> = order
        .iter()
        .map(|c| {
            // If moving to `c` would immediately trigger a permanent model redirect, weigh the
            // effective target's windows and usability (and never bounce back onto `pick.connector`
            // or onto an unusable target).
            let mut k = if *c != pick.connector
                && let Some(there) = moved(inner, cfg, pick, c)
                && let Some(redir) = crate::redirect::resolve_inner(inner, &there)
            {
                if redir.connector == pick.connector || !inner.usable_for(&redir) {
                    let mut k = weighed(inner, cfg, pick, Some(&there), c, now);
                    k.usable = false;
                    k
                } else {
                    let mut k = weighed(inner, cfg, pick, Some(&redir), &redir.connector, now);
                    if cfg.switch.out.iter().any(|o| o == c) {
                        k.in_rotation = false;
                    }
                    let usage = inner.usage.lock();
                    if crate::providers::signed::one_account(
                        cfg,
                        &usage,
                        &pick.connector,
                        &redir.connector,
                    ) {
                        k.in_rotation = false;
                    }
                    k
                }
            } else {
                candidate(inner, cfg, pick, c, now)
            };
            if failed && *c == pick.connector {
                k.usable = false;
            }
            // The same account behind another connector is no other account to go to: its
            // windows are this one's.
            let usage = inner.usage.lock();
            if crate::providers::signed::one_account(cfg, &usage, &pick.connector, c) {
                k.in_rotation = false;
            }
            k
        })
        .collect();
    // Cloned: the last move, a few short words, read under the conversation's lock.
    let moved = inner
        .chats
        .lock()
        .get(id)
        .and_then(|chat| chat.st.lock().moved.clone());
    let lines = lines(cfg);
    let by_hand = picked_by_hand(inner, id);
    // The bar holds while the turn is where the last move put it, and the user picked nothing
    // since: a pick by hand undid the move already.
    let bar = moved
        .as_ref()
        .filter(|m| m.to == pick.connector && !by_hand)
        .and_then(|m| {
            Some(Bar {
                from: order.iter().position(|c| *c == m.from)?,
                left: m.left,
            })
        });
    let ask = Ask {
        strategy: cfg.switch.strategy,
        lines,
        order: &candidates,
        current,
        by_hand,
        home: home_of(inner, id).and_then(|h| order.iter().position(|c| *c == h)),
        last_move: moved.as_ref().map(|m| m.at),
        bar,
        now,
        return_to_preferred: cfg.switch.return_to_preferred,
    };
    let read = |k: usize| {
        let Some(c) = cfg.connector(order[k]).filter(|c| c.kind.is_account()) else {
            return;
        };
        // Copied: the read keeps its account's settings.
        let c = c.clone();
        // Shared with the read, which outlives this turn's choice.
        let reading = Arc::clone(inner);
        inner.rt.spawn(async move {
            reading.read_plan(&c, crate::plans::cadence::FLOOR).await;
        });
    };
    let (k, why) = match policy::choose(&ask) {
        Choice::Stay => {
            // Nowhere to go from a connector that can't answer: the accounts whose windows say
            // nothing are read now, and a read with room brings the waiting turn back
            // (`Inner::read_plan`).
            if !candidates[current].usable {
                for (k, c) in candidates.iter().enumerate() {
                    if k != current && c.windows.is_empty() && c.reachable && c.in_rotation {
                        read(k);
                    }
                }
            }
            return None;
        }
        Choice::Move(k, why) => (k, why),
        // A move under the line goes by windows told just now: read them, and stay this turn.
        Choice::Read(both) => {
            for k in both {
                read(k);
            }
            return None;
        }
    };
    // Allocated: the mark keeps its reason (`Mark::why`), once per move.
    let why = match why {
        // At its limit, said so; another failure, the caller says which (`switch_from`).
        Why::Unusable if inner.limited_for(pick).is_some() => "at its usage limit".to_string(),
        Why::Unusable => "unavailable".to_string(),
        // The window that held it back, how full it is, and its line (the user's threshold).
        Why::Over(b) => format!(
            "over:{}:{}:{}",
            match b.seen.span {
                Span::Short => "short",
                Span::Week => "week",
                Span::Long => "model",
            },
            (b.seen.used.min(1.0) * 100.0).round() as u32,
            (b.line * 100.0).round() as u32
        ),
        Why::Spend => "over:spend".to_string(),
        Why::Preferred => "back to the preferred account".to_string(),
        Why::Home => "back to the project's account".to_string(),
        Why::Expires => "resets sooner".to_string(),
        Why::Account => ROOM_AGAIN.to_string(),
    };
    let left = candidates[current].left(lines, now);
    // Owned: the connector's id outlives the config's borrow.
    Some((order[k].to_string(), why, left))
}

/// Why a conversation left a key for an account with room again (`Mark::why`).
pub(crate) const ROOM_AGAIN: &str = "an account has room again";

/// The connectors the switch weighs, in their order: those of the user's list still set up,
/// then any account set up since, and a key set up since that the user let in (a key costs
/// money: never one they did not choose; never an agent of the user's, nor the demo).
pub fn list(cfg: &Config) -> Vec<&str> {
    // Allocated: a few ids, once per turn the switch weighs.
    let mut out: Vec<&str> = cfg
        .switch
        .order
        .iter()
        .map(String::as_str)
        .filter(|id| cfg.connector(id).is_some())
        .collect();
    for c in &cfg.connectors {
        let takes =
            c.kind.is_account() || (c.kind.costs_money() && cfg.switch.paid.contains(&c.id));
        if takes && !out.contains(&c.id.as_str()) {
            out.push(&c.id);
        }
    }
    out
}

/// Connector `c` as the switch weighs it for `pick`'s model there (`moved`): its live windows
/// that bind that model, its own line, whether it can answer, whether it is in rotation and, a
/// key, whether the user let it in.
fn candidate(inner: &Inner, cfg: &Config, pick: &Pick, c: &str, now: i64) -> Candidate {
    weighed(
        inner,
        cfg,
        pick,
        moved(inner, cfg, pick, c).as_ref(),
        c,
        now,
    )
}

/// `candidate`, for a caller that worked out `there` already (the pick that stands for `pick` on
/// `c`, `moved`) and keeps it: it is worked out once.
fn weighed(
    inner: &Inner,
    cfg: &Config,
    pick: &Pick,
    there: Option<&Pick>,
    c: &str,
    now: i64,
) -> Candidate {
    let kind = cfg.connector(c).map(|k| k.kind);
    let model = there.map_or(pick.model.as_str(), |p| p.model.as_str());
    // Read under the book's lock, nothing of it copied but what the switch weighs; none told
    // yet: no window, nothing spent.
    let (windows, spent, fresh): (Vec<Seen>, u64, bool) = {
        let book = inner.usage.lock();
        match book.get(c) {
            None => (Vec::new(), 0, false),
            Some(u) => {
                // Allocated: the windows that bind the model, a few at most; those told too long
                // ago (reads failing for an hour) say nothing it can go by
                // (`plans::cadence::STALE_MS`).
                let live = || {
                    u.windows.iter().filter(|(n, w)| {
                        w.resets_at.is_none_or(|r| r > now)
                            && now - w.seen_at < crate::plans::cadence::STALE_MS
                            && crate::usage::scope(n).is_none_or(|key| connect::binds(key, model))
                    })
                };
                let windows = live()
                    .map(|(n, w)| Seen {
                        span: span(n),
                        used: w.used.clamp(0.0, 1.0),
                        resets_at: w.resets_at,
                    })
                    .collect();
                // Fresh: each window it goes by, as a read tells them, told just now.
                let fresh = live()
                    .filter(|(n, _)| crate::usage::read_tells(n))
                    .all(|(_, w)| now - w.seen_at < policy::FRESH_MS);
                // What it spent today (an earlier day's spending counts nothing). Allocated:
                // today's date, once per connector weighed.
                let spent = if u.day == crate::usage::today() {
                    u.today_micros
                } else {
                    0
                };
                (windows, spent, fresh)
            }
        }
    };
    // Taken after the book's lock: the limits are locked on their own.
    let usable = there.is_some_and(|p| inner.usable_for(p));
    Candidate {
        usable,
        reachable: inner.reachable(c),
        in_rotation: !cfg.switch.out.iter().any(|o| o == c),
        paid: kind.is_some_and(ConnectorKind::costs_money),
        let_in: cfg.switch.paid.iter().any(|p| p == c),
        windows,
        over_spend: cfg
            .switch
            .daily_micros
            .get(c)
            .is_some_and(|&limit| spent >= limit),
        line: cfg.switch.window.get(c).copied(),
        fresh,
    }
}

/// What a window of the usage book is to the switch: the five hours, the account's week (a
/// week long, every model's), or another long one (a model's own, a limit's stand-in).
fn span(name: &str) -> Span {
    const DAY: i64 = 24 * 3_600_000;
    // A group's own five hours or week (a Google account's Gemini models') is its models' span.
    let every_model = crate::usage::whole(name) && !crate::usage::stand_in(name);
    match crate::usage::window_length(name) {
        Some(l) if every_model && l <= policy::SHORT_MAX_MS => Span::Short,
        Some(l) if every_model && (6 * DAY..=8 * DAY).contains(&l) => Span::Week,
        _ => Span::Long,
    }
}

/// Conversation `id`'s project was tied to an account since its last turn (`Meta::to_project`):
/// this turn, its first since, moves there when that account can take it, on the model that
/// stands for its own, with the calm line of a switch; the memory goes on as it is. Whether it
/// moved or not (the account at its limit, removed), it waits no more: the switch, if on, goes
/// back to the project's account once it has room. Whatever the switch's setting: the tie is the
/// user's choice.
fn to_project(inner: &Arc<Inner>, id: &str, pick: &Pick) -> Option<Pick> {
    let waiting = inner.convs.lock().get(id).is_some_and(|m| m.to_project);
    if !waiting {
        return None;
    }
    inner.convs.lock().update(id, |m| m.to_project = false);
    let home = home_of(inner, id).filter(|h| *h != pick.connector)?;
    let there = moved(inner, &inner.config.read(), pick, &home)?;
    // If the project's account would immediately redirect, jump directly to the redirect target
    // in one mark instead of bouncing through `home`.
    if let Some(redir) = crate::redirect::resolve_inner(inner, &there) {
        return Some(apply_redirect(inner, id, pick, redir));
    }
    if !inner.usable_for(&there) {
        return None;
    }
    move_pick(inner, id, pick, &home, TIED, None).map(|p| inner.runnable(p))
}

/// Why a conversation moved to its project's account just tied (`Mark::why`).
pub(crate) const TIED: &str = "the project's account";

/// The account of conversation `id`'s project (`projects::ProjectState::account`), if one is
/// tied to it.
fn home_of(inner: &Inner, id: &str) -> Option<String> {
    // Cloned: the folder outlives the list's lock, which is let go before the projects' one.
    let folder = inner.convs.lock().get(id)?.folders.first()?.clone();
    inner.projects.account_of(&folder)
}

/// Whether the user chose conversation `id`'s pick by hand: they picked it since the switch last
/// moved it (`Meta::by_hand`), or its last change of account or model was theirs, or the pick is no longer where the switch's last move put it (a change made while
/// the conversation was not open here, which leaves no mark). A conversation that never changed
/// is the switch's to move, as any: it started on the user's last choice, not one made for it.
/// The switch marks each move it makes (`marks`).
fn picked_by_hand(inner: &Inner, id: &str) -> bool {
    let convs = inner.convs.lock();
    let Some(m) = convs.get(id) else {
        return true;
    };
    if m.by_hand {
        return true;
    }
    match (m.marks.last(), &m.pick) {
        (None, _) => false,
        (Some(mark), Some(pick)) if !mark.by_user() => {
            mark.to.0 != pick.connector || mark.to.1 != pick.model
        }
        _ => true,
    }
}

/// After a failure (signed out, limit): the next usable connector of the switch's order, the
/// failed one and those at their limit for the turn's model left out. None: the switch is off,
/// or nothing is left.
pub(super) fn switch_from(inner: &Arc<Inner>, id: &str, pick: &Pick, why: &str) -> Option<Pick> {
    let cfg = inner.config.read().clone();
    if !cfg.switch.enabled {
        return None;
    }
    let (to, _, left) = decide(inner, &cfg, id, pick, true)?;
    let to = to.as_str();
    // The call runs on the moved pick as a call runs any (`Inner::runnable`); if it matches a
    // permanent redirect whose target is usable and distinct from the failed connector, follow it.
    let next = move_pick(inner, id, pick, to, why, Some(left)).map(|p| inner.runnable(p))?;
    if let Some(target) = crate::redirect::resolve_inner(inner, &next)
        && target.connector != pick.connector
        && inner.usable_for(&target)
    {
        return Some(apply_redirect(inner, id, &next, target));
    }
    Some(next)
}

/// When a connector the turn may use is free again for its model: the earliest reset among the
/// switch's order (if on) and the pick's own, which resets at `until`.
pub(super) fn free_at(inner: &Inner, pick: &Pick, until: i64) -> i64 {
    let cfg = inner.config.read().clone();
    if !cfg.switch.enabled || !list(&cfg).contains(&pick.connector.as_str()) {
        return until;
    }
    list(&cfg)
        .into_iter()
        .filter_map(|c| moved(inner, &cfg, pick, c).and_then(|p| inner.limited_for(&p)))
        .chain([until])
        .min()
        .unwrap_or(until)
}

/// The pick on connector `to` that stands for `pick`, among the models `to` offers now (what its
/// account or its key's provider told, else its catalog): itself on its own connector; elsewhere
/// the model that stands for its own (the same, else the same family and range), else the user's
/// default model for `to` if it still offers it, else `to`'s default; its effort and speed only if
/// that model takes them.
pub(crate) fn moved(inner: &Inner, cfg: &Config, pick: &Pick, to: &str) -> Option<Pick> {
    if to == pick.connector {
        return Some(pick.clone());
    }
    let to_c = cfg.connector(to)?;
    // Shared out of the usage book: what `to` and the pick's connector were told they offer,
    // read below off its lock.
    let (offer, from_offer) = {
        let book = inner.usage.lock();
        (book.offered(to), book.offered(&pick.connector))
    };
    let o = Offering::with_offer(to_c, offer.as_deref());
    // Owned: the pick names its model (one short id).
    let model = cfg
        .connector(&pick.connector)
        .map(|c| Offering::with_offer(c, from_offer.as_deref()))
        .and_then(|from| connect::equivalent(from, &pick.model, o))
        .map(str::to_string)
        .or_else(|| {
            cfg.default_pick
                .as_ref()
                .filter(|p| p.connector == to && !p.model.is_empty() && o.offers(&p.model))
                .map(|p| p.model.clone())
        })
        .or_else(|| o.default_model().map(str::to_string))
        .unwrap_or_default();
    // A connector with no model yet (a server whose models are being read) takes no pick.
    if model.is_empty() {
        return None;
    }
    Some(o.taken(Pick {
        // Owned: the moved pick names its connector.
        connector: to.to_string(),
        // Cloned: the moved pick keeps what the conversation chose where its model takes it
        // (two short words at most).
        effort: pick.effort.clone(),
        speed: pick.speed.clone(),
        model,
    }))
}

/// The conversation moves to connector `to`, on the pick that stands for its own there
/// (`moved`); `left`: what the connector it leaves looked like, for the bar on coming back.
fn move_pick(
    inner: &Arc<Inner>,
    id: &str,
    pick: &Pick,
    to: &str,
    why: &str,
    left: Option<Left>,
) -> Option<Pick> {
    // What the conversation chose moves, not the level a call resolved it to: a conversation
    // that chose none follows the default of the model it moves to.
    let chosen = inner
        .pick_of(id)
        .filter(|p| p.connector == pick.connector && p.model == pick.model);
    // Cloned: the moved pick is built from it (a few short words, once per switch).
    let base = Pick {
        effort: chosen.map_or_else(|| pick.effort.clone(), |p| p.effort),
        ..pick.clone()
    };
    let next = moved(inner, &inner.config.read(), &base, to)?;
    inner.mark_pick(id, pick, &next, why);
    // The next move waits a moment (`policy::DELAY_MS`), and does not undo this one lightly.
    if let Some(chat) = inner.chats.lock().get(id) {
        chat.st.lock().moved = Some(Moved {
            at: now_ms(),
            // Owned: the move outlives this call (two ids).
            from: pick.connector.clone(),
            to: to.to_string(),
            left,
        });
    }
    inner.convs.lock().update(id, |m| {
        m.pick = Some(next.clone());
        // The switch's move: the user's last choice is behind it.
        m.by_hand = false;
    });
    // The day's history, on the Usage page (`usage::Moved`).
    inner.usage.lock().moved(&pick.connector, to, why);
    inner.save_usage();
    // The list first: a front end told of the switch finds its mark there.
    inner.emit_conversations();
    inner.emit_connectors();
    inner.emit(EngineEvent::Switched {
        id: id.to_string(),
        from: pick.connector.clone(),
        to: to.to_string(),
        why: why.to_string(),
    });
    Some(next)
}
