//! The list's order (`side_rows`): made from the model's families by the engine's sections; held
//! in place while the pointer is over it (AGENTS.md §3: nothing moves under the cursor), and
//! drawn again when the day changes.

use std::collections::{HashMap, HashSet};

use gpui::Context;

use super::Workspace;
use super::side_rows::{Layout, grouped, placed, projects_of, unfolded};
use super::sidebar::SideRow;
use crate::family::Family;

impl Workspace {
    /// What calls the user in the tracks, risen to the conversations of the list, made again.
    pub(super) fn follow_risen(&mut self, cx: &mut Context<Self>) {
        let model = self.model.read(cx);
        let tracks = alpaa_engine::subchats::track::Tracks::new(&model.list);
        // Owned: the few ids outlive the model's borrow, until the next change.
        self.side_risen = tracks
            .risen(&model.list, |m| crate::composer::state_of(model, m).calls())
            .into_iter()
            .map(str::to_string)
            .collect();
        // Owned: as above, the children of the tracks and where each shows.
        self.side_tops = tracks
            .tops()
            .map(|(m, top)| (m.to_string(), top.to_string()))
            .collect();
    }

    /// Rows from the model's list. Rows that stayed keep their measured height and the scroll
    /// position holds: only the changed stretch is replaced.
    pub(super) fn relist(&mut self, cx: &mut Context<Self>) {
        self.follow_risen(cx);
        let model = self.model.read(cx);
        let families = model.families();
        let now = chrono::Utc::now().timestamp_millis();
        let config = model.engine.config();
        let current = model.current.clone();
        // The user just made or opened a conversation the list does not show yet (a project's
        // "+" is pressed under the pointer): the list is laid out afresh, where it belongs.
        let arrived = current.as_ref().is_some_and(|c| {
            families.iter().any(|f| f.members.contains(c))
                && !self
                    .side_rows
                    .iter()
                    .any(|r| matches!(r, SideRow::Conversation(f) if f.members.contains(c)))
        });
        let projects = projects_of(&families, model);
        let placed = placed(&families, &projects, model);
        let layout = Layout {
            grouping: config.list_grouping(),
            days: config.put_away_days(),
            now,
            open: &self.side_open,
        };
        // The list as it would be laid out now: held, it still says which conversations a folded
        // section or a closed project hides, so that they are not taken for new ones.
        let rows = grouped(&families, &placed, &model.projects, &layout);
        let rows = if self.side_held && !self.side_rows.is_empty() && !arrived {
            held(&self.side_rows, families, &rows, current.as_deref())
        } else {
            // A conversation opened from elsewhere (the palette, a search, the key to the next
            // one ended unseen) that a folded section hides: that section opens, so its row shows.
            let changed = current != self.listed_current;
            let hidden = current.as_ref().is_some_and(|c| {
                families.iter().any(|f| f.members.contains(c))
                    && !rows
                        .iter()
                        .any(|r| matches!(r, SideRow::Conversation(f) if f.members.contains(c)))
            });
            let under = (changed && hidden)
                .then(|| {
                    let c = current.as_deref()?;
                    unfolded(&placed, &model.projects, &layout)
                        .into_iter()
                        .find(|&(k, _)| families[k].members.iter().any(|m| m == c))
                        .and_then(|(_, s)| s)
                })
                .flatten();
            match under {
                Some(section) => {
                    // Copied: the choices of the list, with one more section open.
                    let mut open = self.side_open.clone();
                    open.insert(section, true);
                    let layout = Layout {
                        open: &open,
                        ..layout
                    };
                    let rows = grouped(&families, &placed, &model.projects, &layout);
                    self.side_open = open;
                    rows
                }
                None => rows,
            }
        };
        self.listed_current = current;
        let old = &self.side_rows;
        let head = old.iter().zip(&rows).take_while(|(a, b)| a == b).count();
        let tail = old
            .iter()
            .rev()
            .zip(rows.iter().rev())
            .take_while(|(a, b)| a == b)
            .count()
            .min(old.len().min(rows.len()) - head);
        self.side_list
            .splice(head..old.len() - tail, rows.len() - head - tail);
        self.side_rows = rows;
    }
}

/// The rows while the list is held: each row where it was, showing what it shows now. A
/// conversation gone is taken out (a heading left alone with it); a new one goes at the end, so
/// nothing above it moves, unless the user just made or opened it, which goes first. A new one
/// is one the list laid out now (`fresh`) shows: one a folded section or a closed project hides
/// stays hidden, never added under a folded heading.
pub(super) fn held(
    old: &[SideRow],
    families: Vec<Family>,
    fresh: &[SideRow],
    current: Option<&str>,
) -> Vec<SideRow> {
    // The roots the list shows now, looked up once per family left over; a set rather than a
    // scan of `fresh` for each, borrowed from it.
    let shown: HashSet<&str> = fresh
        .iter()
        .filter_map(|r| match r {
            SideRow::Conversation(f) => Some(f.root.as_str()),
            _ => None,
        })
        .collect();
    let order: Vec<String> = families.iter().map(|f| f.root.clone()).collect();
    let mut by_root: HashMap<String, Family> =
        families.into_iter().map(|f| (f.root.clone(), f)).collect();
    let mut rows: Vec<SideRow> = Vec::with_capacity(old.len() + 1);
    for row in old {
        match row {
            SideRow::Conversation(f) => {
                if let Some(now) = by_root.remove(&f.root) {
                    rows.push(SideRow::Conversation(Box::new(now)));
                }
            }
            // Copied: a heading, a section or a project stays as it was drawn.
            other => rows.push(other.clone()),
        }
    }
    // A day heading with no conversation under it goes.
    let mut k = 0;
    while k < rows.len() {
        let empty = matches!(rows[k], SideRow::Heading(_))
            && !matches!(rows.get(k + 1), Some(SideRow::Conversation(_)));
        if empty {
            rows.remove(k);
        } else {
            k += 1;
        }
    }
    for root in order {
        let Some(f) = by_root.remove(&root) else {
            continue;
        };
        let mine = current.is_some_and(|c| f.members.iter().any(|m| m == c));
        if !mine && !shown.contains(root.as_str()) {
            continue;
        }
        let row = SideRow::Conversation(Box::new(f));
        if mine {
            let at = rows
                .iter()
                .position(|r| matches!(r, SideRow::Conversation(_)))
                .unwrap_or(rows.len());
            rows.insert(at, row);
        } else {
            rows.push(row);
        }
    }
    rows
}

/// Draws the window again at each midnight, when the list's groups by day move on: a single
/// timer to the moment, never a beat.
pub(super) fn redraw_at_midnight(cx: &mut Context<Workspace>) -> gpui::Task<()> {
    cx.spawn(async move |this, cx| {
        loop {
            let wait = crate::clock::until_midnight(chrono::Local::now());
            // Just past it: the groups read the new day when drawn.
            cx.background_executor()
                .timer(wait + std::time::Duration::from_millis(50))
                .await;
            // The groups are made when the rows are: made again, by the new day.
            let redrawn = this.update(cx, |this, cx| {
                this.relist(cx);
                cx.notify();
            });
            if redrawn.is_err() {
                return;
            }
        }
    })
}

#[cfg(test)]
#[path = "side_order_tests.rs"]
mod tests;
