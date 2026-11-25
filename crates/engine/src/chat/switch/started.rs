//! The account a conversation started by another one begins on (docs/CONNECTORS.md §4), whether
//! the automatic switch is on or not: among the user's accounts of the provider it was asked on
//! that offer the very model, the one with room whose week resets first, or the first of the
//! user's own order when the switch goes by it (`policy::start`). An agent names a model; which
//! of the user's accounts runs it is a1pa's to choose, since the agent knows nothing of their
//! usage and is told nothing of it. Nothing moves afterwards but as any conversation does: this
//! is where it begins, with no mark of a switch.

use std::path::Path;

use alpaa_core::Pick;

use super::policy::{self, Candidate, First};
use super::{Strategy, lines, list, moved, weighed};
use crate::Inner;
use crate::limits::now_ms;

/// `pick` on the account a conversation another one starts in `folder` (its first) takes in
/// place of the one asked: the one `policy::start` chooses among those of its provider that
/// offer its model. None: it stays where it was asked (a key, a server, an agent of the user's;
/// a single account; the one asked is the best).
pub(crate) fn account(inner: &Inner, pick: &Pick, folder: Option<&Path>) -> Option<Pick> {
    // Cloned: the settings, once per conversation started, as the switch takes them per turn:
    // what is weighed below locks the usage, the limits and the links, never under their lock.
    let cfg = inner.config.read().clone();
    let kind = cfg.connector(&pick.connector)?.kind;
    if !kind.is_account() || cfg.connectors.iter().filter(|c| c.kind == kind).count() < 2 {
        return None;
    }
    // The user's own order decides at the start as it does at each turn: waiting for the switch
    // would run a first turn where the agent asked (it goes back up the order only by windows
    // told just now, and only if the user lets it go back).
    let first = if cfg.switch.enabled && cfg.switch.strategy == Strategy::MyOrder {
        First::Listed
    } else {
        First::WeekEnds
    };
    let now = now_ms();
    // Allocated: the pick on each of the provider's accounts that offer the very model, and how
    // that account weighs: a few, once per conversation started. Each pick is worked out once: it
    // says whether the account offers the model, is what the account is weighed for, and the one
    // chosen is the answer. In the switch's order (the user's, then the accounts set up since:
    // `list` allocates those few ids), which `First::Listed` goes by.
    let (mut picks, mut accounts): (Vec<Pick>, Vec<Candidate>) = (Vec::new(), Vec::new());
    for id in list(&cfg) {
        if cfg.connector(id).is_none_or(|c| c.kind != kind) {
            continue;
        }
        // Another model there (a plan that does not offer it) is not what was asked.
        let there = moved(inner, &cfg, pick, id).filter(|p| p.model == pick.model);
        if let Some(there) = there {
            accounts.push(weighed(inner, &cfg, pick, Some(&there), id, now));
            picks.push(there);
        }
    }
    let named = picks.iter().position(|p| p.connector == pick.connector)?;
    let home = folder
        .and_then(|f| inner.projects.account_of(f))
        .and_then(|h| picks.iter().position(|p| p.connector == h));
    let k = policy::start(&accounts, named, home, first, lines(&cfg), now);
    // Moved out of the list, which goes with the others.
    (k != named).then(|| picks.swap_remove(k))
}
