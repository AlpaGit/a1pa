//! The list's order (`side_rows`): made from the model's families by the engine's sections; held
//! in place while the pointer is over it (AGENTS.md §3: nothing moves under the cursor), and
//! drawn again when the day changes.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use alpaa_engine::sections::Section;
use gpui::{Context, ListOffset, px};

use super::Workspace;
use super::side_rows::{Layout, grouped, placed, projects_of, unfolded};
use super::sidebar::SideRow;
use crate::family::FamilyRef;

/// A digest of what places the list's rows beyond their records: each conversation at work,
/// waiting on an approval, showing a failure, or marked unseen. A streamed word changes none of
/// it; a turn's start or end, a failure, a mark do.
fn facts(model: &crate::model::Model) -> u64 {
    use std::hash::{Hash, Hasher};
    // The ids in their order: the maps' own order differs from one run to the next.
    let mut states: Vec<(&str, bool, bool, bool)> = model
        .threads
        .iter()
        .map(|(id, t)| {
            (
                id.as_str(),
                t.running(),
                t.asks.waits(),
                t.failure.is_some(),
            )
        })
        .filter(|&(_, a, b, c)| a || b || c)
        // Allocated: a few borrowed rows, once per change of a thread.
        .collect();
    states.sort_unstable();
    let mut marks: Vec<(&str, bool)> = model
        .seen
        .iter()
        .map(|(id, u)| (id.as_str(), u == alpaa_engine::unseen::Unseen::Failed))
        // Allocated: as above.
        .collect();
    marks.sort_unstable();
    let mut h = std::collections::hash_map::DefaultHasher::new();
    states.hash(&mut h);
    marks.hash(&mut h);
    h.finish()
}

/// Digest of thread-side states that can change the taskbar badge (`attention::of_thread`):
/// routine `Logged` tool events leave this digest unchanged, skipping full-archive `Tracks::new`
/// and `split_with_tracks` badge tallies.
pub(super) fn badge_facts(model: &crate::model::Model) -> u64 {
    use std::hash::{Hash, Hasher};
    // Allocated: only threads currently carrying attention-relevant state.
    let mut states: Vec<(&str, usize, bool, bool)> = model
        .threads
        .iter()
        .map(|(id, t)| {
            (
                id.as_str(),
                t.asks.waiting(),
                alpaa_engine::notify::turn_calls_user(t.turn.as_ref()),
                t.failure
                    .as_ref()
                    .is_some_and(|f| alpaa_engine::notify::failure_calls_user(f.kind)),
            )
        })
        .filter(|&(_, w, u, f)| w > 0 || u || f)
        .collect();
    states.sort_unstable();
    let mut h = std::collections::hash_map::DefaultHasher::new();
    states.hash(&mut h);
    h.finish()
}

impl Workspace {
    /// A thread changed: when what places the rows changed with it (`facts`), the list is laid
    /// out again; held under the pointer, it keeps its order and takes the projects' new marks.
    /// Returns `true` when `side_facts` changed and `relist` ran.
    pub(super) fn follow_side_facts(&mut self, cx: &mut Context<Self>) -> bool {
        let now = facts(self.model.read(cx));
        if now != self.side_facts {
            self.side_facts = now;
            self.relist(cx);
            return true;
        }
        false
    }

    /// Recomputes whether the top-level launcher of attached conversation `id` still carries an
    /// attention call from its track, short-circuiting in O(1) for non-track conversations and
    /// scanning `side_tops` only for attached subchats. Returns `true` if `side_risen` changed.
    pub(super) fn refresh_risen(&mut self, id: &str, cx: &Context<Self>) -> bool {
        let Some(top) = self.side_tops.get(id) else {
            return false;
        };
        let model = self.model.read(cx);
        let now = self.side_tops.iter().any(|(child, t)| {
            t == top
                && model.meta(child).is_some_and(|m| {
                    m.trashed.is_none() && super::attention::of_conversation(model, m) > 0
                })
        });
        let had = self.side_risen.contains(top.as_str());
        if now == had {
            return false;
        }
        if now {
            // Owned: the few top ids outlive the model borrow until the next change.
            self.side_risen.insert(top.clone());
        } else {
            self.side_risen.remove(top.as_str());
        }
        true
    }

    /// Rows from the model's list. Rows that stayed keep their measured height and the scroll
    /// position holds: only the changed stretch is replaced.
    pub(super) fn relist(&mut self, cx: &mut Context<Self>) {
        // Opening an attached child from search also reveals its launcher's folded project. Short-
        // circuits when no project is closed, and otherwise walks only the child's launcher chain
        // via `list_index` (no second full-archive `Tracks` pass).
        let reveal_project = {
            let model = self.model.read(cx);
            if model.current != self.listed_current
                && model.projects.states.values().any(|s| s.closed)
                && let Some(cur) = model.current.as_deref()
                && let Some(top) = model.top_of(cur)
            {
                super::side_tree::closed_project_for_top(model, top)
            } else {
                None
            }
        };
        if let Some((key, state)) = reveal_project {
            self.model.update(cx, |model, _| {
                // Both copies keep their existing project choice; no tree state is persisted.
                model.projects.states.insert(key.clone(), state.clone());
                model.engine.set_project(&key, state);
            });
        }
        let model = self.model.read(cx);
        // Built once per relist and shared by risen/tops, family splitting, placement, and tree.
        let tracks = alpaa_engine::subchats::track::Tracks::new(&model.list);
        self.side_risen.clear();
        // Owned: the few ids outlive the model's borrow, until the next change.
        self.side_risen.extend(
            super::attention::risen_with_tracks(model, &tracks)
                .into_iter()
                .map(str::to_string),
        );
        self.side_tops.clear();
        // Owned: the attached children of the tracks and where each shows.
        self.side_tops.extend(
            tracks
                .tops()
                .map(|(m, top)| (m.to_string(), top.to_string())),
        );
        let (families, children) =
            crate::family::split_with_tracks(&model.list, &tracks, |id| model.meta(id));
        let now = chrono::Utc::now().timestamp_millis();
        let config = model.engine.config();
        // Owned: `current` survives dropping the model borrow when updating `listed_current`.
        let current = model.current.clone();
        let branches = current.as_deref().and_then(|id| {
            families
                .iter()
                .chain(&children)
                .find(|f| f.members.len() > 1 && f.members.contains(id))
        });
        match branches {
            Some(f)
                if !self
                    .branch_family
                    .iter()
                    .map(String::as_str)
                    .eq(f.members.iter().copied()) =>
            {
                self.branch_family.clear();
                // Owned: the title bar and picker use these ids past the model borrow.
                self.branch_family
                    .extend(f.members.iter().map(|&m| m.to_string()));
            }
            None => self.branch_family.clear(),
            _ => {}
        }
        // An attached child opens the section containing its top-level launcher first.
        let list_current = current
            .as_deref()
            .map(|c| self.side_tops.get(c).map_or(c, String::as_str));
        // The user just made or opened a conversation the list does not show yet (a project's
        // "+" is pressed under the pointer): the list is laid out afresh, where it belongs.
        let arrived = list_current.is_some_and(|c| {
            families.iter().any(|f| f.members.contains(c))
                && !self.side_rows.iter().any(
                    |r| matches!(r, SideRow::Conversation(f) if f.members.iter().any(|m| m == c)),
                )
        });
        let projects = projects_of(&families, model);
        let placed = placed(&families, &projects, model, &tracks);
        let layout = Layout {
            grouping: config.list_grouping(),
            days: config.put_away_days(),
            now,
            open: &self.side_open,
            more: &self.side_more,
        };
        // The list as it would be laid out now: held, it still says which conversations a folded
        // section or a closed project hides, so that they are not taken for new ones.
        let rows = grouped(&families, &placed, &model.projects, &layout);
        let rows = if self.side_held && !self.side_rows.is_empty() && !arrived {
            held(&self.side_rows, &families, &rows, list_current)
        } else {
            // A conversation opened from elsewhere (the palette, a search, the key to the next
            // one ended unseen) that a folded section hides: that section opens, so its row shows.
            let changed = current != self.listed_current;
            let hidden = list_current.is_some_and(|c| {
                families.iter().any(|f| f.members.contains(c))
                    && !rows
                        .iter()
                        .any(|r| matches!(r, SideRow::Conversation(f) if f.members.iter().any(|m| m == c)))
            });
            let under = (changed && hidden)
                .then(|| {
                    let c = list_current?;
                    unfolded(&placed, &model.projects, &layout)
                        .into_iter()
                        .find(|&(k, _)| families[k].members.contains(c))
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
        let reveal = (current != self.listed_current)
            .then_some(current.as_deref())
            .flatten();
        let held =
            (self.side_held && reveal.is_none() && !arrived).then_some(self.side_rows.as_slice());
        let (rows, nodes, selected) = super::side_tree::expand(
            rows,
            &children,
            &tracks,
            &mut self.side_closed,
            current.as_deref(),
            reveal.is_some(),
            held,
        );
        self.side_tree = nodes;
        self.side_selected = selected;
        self.listed_current = current;
        self.side_facts = facts(model);
        let old = &self.side_rows;
        let head = old.iter().zip(&rows).take_while(|(a, b)| a == b).count();
        let tail = old
            .iter()
            .rev()
            .zip(rows.iter().rev())
            .take_while(|(a, b)| a == b)
            .count()
            .min(old.len().min(rows.len()) - head);
        // At the top, the list stays at the top: GPUI keeps the first row it shows in place when
        // rows come above it (a pinned conversation, a new one), which would scroll a list that
        // was read from its start.
        let top = self.side_list.logical_scroll_top();
        let at_top = top.item_ix == 0 && top.offset_in_item <= gpui::px(0.);
        // Elsewhere, the first row shown stays where it is: GPUI moves a list whose first row
        // shown is among those replaced to the first of them, which scrolls it up, to its top
        // when the change starts there (rows above and below the ones shown changed at once).
        let kept = (!at_top).then(|| kept_top(old, &rows, top)).flatten();
        // The rows moved under a card: it would stand beside another row.
        if head != old.len() || tail != old.len() {
            self.side_card = None;
        }
        self.side_list
            .splice(head..old.len() - tail, rows.len() - head - tail);
        if at_top {
            self.side_list.scroll_to(gpui::ListOffset::default());
        } else if let Some(top) = kept {
            self.side_list.scroll_to(top);
        }
        self.side_rows = rows;
        self.follow_side_pulse(cx);
        self.follow_project_icons(cx);
        self.follow_row_times(cx);
    }
}

/// The rows while the list is held: each row where it was, showing what it shows now. A
/// conversation gone is taken out (a heading left alone with it); a new one goes at the end, so
/// nothing above it moves, unless the user just made or opened it, which goes first. A new one
/// is one the list laid out now (`fresh`) shows: one a folded section or a closed project hides
/// stays hidden, never added under a folded heading.
pub(super) fn held(
    old: &[SideRow],
    families: &[FamilyRef<'_>],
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
    // Borrowed map from root id to borrowed family: avoids cloning folded families.
    let mut by_root: HashMap<&str, &FamilyRef<'_>> = families.iter().map(|f| (f.root, f)).collect();
    // Allocated: owned rows kept while the pointer hovers over the list.
    let mut rows: Vec<SideRow> = Vec::with_capacity(old.len() + 1);
    for row in old {
        match row {
            SideRow::Conversation(f) => {
                if let Some(now) = by_root.remove(f.root.as_str()) {
                    // Materialized: only rows kept on screen clone their `Meta`.
                    rows.push(SideRow::Conversation(Box::new(now.to_owned_family())));
                }
            }
            // A project where it was, with what it holds as it is now (its badge).
            SideRow::Project { key, .. } => rows.push(
                fresh
                    .iter()
                    .find(|r| matches!(r, SideRow::Project { key: k, .. } if k == key))
                    .unwrap_or(row)
                    // Copied: the row drawn, from the layout of now when it has it.
                    .clone(),
            ),
            // Copied: a heading, a section, a copy's line or "Show more" stays as it was drawn.
            other => rows.push(other.clone()),
        }
    }
    // A copy's line counts the rows of its copy that follow it still; none left, it goes.
    let mut k = 0;
    while k < rows.len() {
        if let SideRow::Copy { copy, .. } = &rows[k] {
            let under = rows[k + 1..]
                .iter()
                .take_while(|r| {
                    matches!(r, SideRow::Conversation(f)
                        if f.latest.in_copy().is_some_and(|c| c.path == *copy))
                })
                .count();
            if under == 0 {
                rows.remove(k);
                continue;
            }
            if let SideRow::Copy { count, .. } = &mut rows[k] {
                *count = under;
            }
        }
        k += 1;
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
    for f in families {
        let Some(f) = by_root.remove(f.root) else {
            continue;
        };
        let mine = current.is_some_and(|c| f.members.contains(c));
        if !mine && !shown.contains(f.root) {
            continue;
        }
        // Materialized: only newly shown rows clone their `Meta`.
        let row = SideRow::Conversation(Box::new(f.to_owned_family()));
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

/// What a row is, whatever it shows: the same conversation, project, section, working copy, "Show
/// more" or day heading before and after the list changes. Borrowed from the row.
#[derive(PartialEq, Eq, Hash)]
enum Identity<'a> {
    Heading(&'static str),
    Section(Section),
    Project(&'a Path),
    Copy(&'a Path),
    More(&'a Path),
    Conversation(&'a str),
}

fn identity(row: &SideRow) -> Identity<'_> {
    match row {
        SideRow::Heading(label) => Identity::Heading(label),
        SideRow::Section { section, .. } => Identity::Section(*section),
        SideRow::Project { key, .. } => Identity::Project(key),
        SideRow::Copy { copy, .. } => Identity::Copy(copy),
        SideRow::More { key, .. } => Identity::More(key),
        SideRow::Conversation(f) => Identity::Conversation(&f.root),
    }
}

/// Where the list scrolls once its rows go from `old` to `new`, `top` its first row shown: that
/// same row, at the same offset, so that nothing the user looks at moves; gone, the first row
/// after it that stayed, at its top. `None` when none stayed.
fn kept_top(old: &[SideRow], new: &[SideRow], top: ListOffset) -> Option<ListOffset> {
    let first = identity(old.get(top.item_ix)?);
    if let Some(item_ix) = new.iter().position(|r| identity(r) == first) {
        return Some(ListOffset {
            item_ix,
            offset_in_item: top.offset_in_item,
        });
    }
    // Indexed: one lookup for each row after it rather than a scan of the new rows for each;
    // built only when the row shown first left, which is rare.
    let at: HashMap<Identity, usize> = new
        .iter()
        .enumerate()
        .map(|(k, r)| (identity(r), k))
        .collect();
    old[top.item_ix + 1..]
        .iter()
        .find_map(|r| at.get(&identity(r)))
        .map(|&item_ix| ListOffset {
            item_ix,
            offset_in_item: px(0.),
        })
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
