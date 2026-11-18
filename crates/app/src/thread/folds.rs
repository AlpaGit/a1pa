//! Finished turns folded (the setting "Thread", `alpaa_engine::fold`): a turn reads as its user
//! message and its final reply, what lies between them behind one quiet line, "View turn
//! details", unfolded by a click, Enter on the keyboard's cursor or the right arrow (the left
//! arrow folds it again). The turn at work stays whole, and so does one that ended while the
//! thread showed it, until the conversation shows again: nothing moves under the reader. The
//! turns opened are kept in memory for the conversation shown (zero bytes on disk).

use std::collections::HashSet;

use alpaa_engine::fold::{self, Fold, Part, Place, ThreadView as View};
use alpaa_ui::focus::focus_ring;
use alpaa_ui::{ActiveTheme, Icon, IconName, IconSize, StyledExt, TextSize, radius, size, space};
use gpui::{
    AnyElement, Context, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, div,
};

use super::ThreadView;
use crate::model::{Item, Thread};

/// What the folds were laid out from: the setting, the items (their generation, count and
/// ends), and the first turn kept whole for the reader.
type Key = (View, u64, usize, u64, u64, Option<u64>);

/// The folds of the conversation shown, and the turns the user opened.
#[derive(Default)]
pub(super) struct Folds {
    key: Option<Key>,
    list: Vec<Fold>,
    open: HashSet<u64>,
    /// The first turn seen at work while the thread showed it (its opener): it and every turn
    /// after it stay whole until the conversation shows again (`fold::whole_from`).
    whole_from: Option<u64>,
}

impl Folds {
    /// The setting they were laid out by; None: not yet.
    pub(super) fn view(&self) -> Option<View> {
        self.key.map(|k| k.0)
    }

    /// Another conversation shown: nothing of the last one's holds.
    pub(super) fn forget(&mut self) {
        *self = Folds::default();
    }

    /// The folds of thread `t` as `view` lays them out; laid out again only when what they come
    /// from changed. Whether they changed.
    pub(super) fn lay_out(&mut self, view: View, t: &Thread) -> bool {
        if t.running() {
            // The turn at work, as the engine says it began, else the last one loaded.
            let opener = t.began.as_ref().and_then(|b| b.opener).or_else(|| {
                t.items
                    .iter()
                    .rev()
                    .find(|i| matches!(i, Item::User { .. }))
                    .map(Item::first)
            });
            self.whole_from = fold::whole_from(self.whole_from, opener);
        }
        let key = (
            view,
            t.epoch,
            t.items.len(),
            t.items.first().map_or(0, Item::first),
            t.items.last().map_or(0, Item::first),
            self.whole_from,
        );
        if self.key == Some(key) {
            return false;
        }
        self.key = Some(key);
        let list = match view {
            View::Full => Vec::new(),
            View::Turns => {
                // Built once per change of the items: a tag each, the engine's rule.
                let parts: Vec<(u64, Part)> = t
                    .items
                    .iter()
                    .map(|i| {
                        let part = match i {
                            Item::User { .. } => Part::Opens,
                            Item::Agent { .. } => Part::Reply,
                            Item::Steps { .. } => Part::Other,
                            Item::Other { kind, text, .. } => fold::part(*kind, text),
                        };
                        (i.first(), part)
                    })
                    .collect();
                fold::folds(&parts, self.whole_from)
            }
        };
        let changed = list != self.list;
        self.list = list;
        changed
    }

    /// What the row starting at `first` shows.
    pub(super) fn place(&self, first: u64) -> Place {
        fold::place(&self.list, &self.open, first)
    }

    /// Whether the row starting at `first` shows nothing.
    pub(super) fn hidden(&self, first: u64) -> bool {
        self.place(first) == Place::Hidden
    }

    /// Opens the turn whose details hold message `index` (a search found it there).
    pub(super) fn open_at(&mut self, index: u64) {
        if let Some(f) = fold::hiding(&self.list, index) {
            self.open.insert(f.turn);
        }
    }
}

impl ThreadView {
    /// Opens or folds turn `turn`'s details.
    pub(super) fn toggle_turn(&mut self, turn: u64, cx: &mut Context<Self>) {
        if !self.folds.open.remove(&turn) {
            self.folds.open.insert(turn);
        } else {
            self.folded(cx);
        }
        // What unfolds grows downward from its line, and nothing moves under the pointer
        // (AGENTS.md §3.5), as with a line of steps: a list that held its end holds its place
        // from the top instead; while a reply is being written it keeps following its end.
        if self
            .model
            .read(cx)
            .thread_of(self.id.as_deref())
            .is_some_and(|t| t.running())
        {
            cx.notify();
            return;
        }
        if self.following_end() {
            self.pin_top();
        }
        self.set_following(false, cx);
        cx.notify();
    }

    /// The right arrow (`open`) or the left one: the turn the keyboard's cursor is in opens or
    /// folds; folded, the cursor goes to its line if it was in what folds.
    pub fn cursor_fold(&mut self, open: bool, cx: &mut Context<Self>) {
        let Some(at) = self.cursor else {
            return;
        };
        let Some(f) = fold::turn_of(&self.folds.list, at) else {
            return;
        };
        if self.folds.open.contains(&f.turn) == open {
            return;
        }
        self.toggle_turn(f.turn, cx);
        if !open && self.folds.hidden(at) {
            self.cursor = Some(f.from);
            if let Some(ix) = self.rows.row_of(f.from) {
                self.list.scroll_to_reveal_item(ix);
            }
        }
    }

    /// Rows folded away: the keyboard's cursor on one goes to its turn's line, and a selection
    /// in one goes (nothing would show it, a copy would take hidden words).
    pub(super) fn folded(&mut self, cx: &mut Context<Self>) {
        if let Some(at) = self.cursor
            && self.folds.hidden(at)
            && let Some(f) = fold::hiding(&self.folds.list, at)
        {
            self.cursor = Some(f.from);
        }
        if self.holds_selection(cx) {
            alpaa_ui::markdown::clear_selection(cx);
        }
    }

    /// The line of turn `turn`'s details: "View turn details" while folded, "Hide turn details"
    /// over them once open; `ring`: the keyboard's cursor is on it.
    pub(super) fn render_fold_line(
        &self,
        turn: u64,
        open: bool,
        ring: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        // Copied: two colors (`Copy`), past the borrow of `cx` the listener takes.
        let (faint, muted) = (cx.theme().text_faint, cx.theme().text_muted);
        let (icon, words) = if open {
            (IconName::ChevronDown, fold::turn_details_hide())
        } else {
            (IconName::ChevronRight, fold::turn_details())
        };
        // As wide as its words, in a row of its own: the ring hugs them.
        let line = div()
            .id(("turn-fold", turn))
            .relative()
            .min_w_0()
            .min_h(size::HIT_MIN)
            .pr(space::S1)
            .flex()
            .items_center()
            .gap(space::S2)
            .cursor_pointer()
            .text_scale(TextSize::Sm)
            .text_color(faint)
            .hover(|d| d.text_color(muted))
            .child(Icon::new(icon).size(IconSize::Sm).color(faint))
            .child(div().min_w_0().child(words))
            .on_click(cx.listener(move |this, _, _, cx| this.toggle_turn(turn, cx)));
        let line = if ring {
            line.child(focus_ring(radius::SM, cx))
        } else {
            line
        };
        div().flex().w_full().child(line).into_any_element()
    }
}
