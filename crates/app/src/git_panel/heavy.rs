//! What turns left heavy in the repository the git panel shows (`alpaa_engine::heavy`), under a
//! head that folds and unfolds them ("Heavy files (3)"), folded at first; and the last commit when
//! it carries far more than usual, in one line with its Undo. Both sit over the actions and grow
//! upward, as what is left to do does. Each row shows its path, its size, what it is, its age and
//! the conversation that named it; a click shows it in its folder, and a button on hover and on
//! the cursor moves it to the trash at once, with Undo. The block is one tab stop (`heavy_keys`):
//! Up and Down move a cursor over the rows, the line of what stays kept and the head, Enter shows
//! a row in its folder or folds the head, Delete moves a row to the trash.

use alpaa_engine::git::Op;
use alpaa_engine::heavy::{HeavyKind, Leftover, Unusual};
use alpaa_ui::Autoscroll;
use alpaa_ui::scrollbar::Scrollbars;
use alpaa_ui::{
    ActiveTheme, Button, Icon, IconButton, IconName, IconSize, OneLine, StyledExt, TextSize,
    focus_visible, radius, size, space,
};
use gpui::{
    Context, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder,
};

use super::foot::own_wheel;
use super::heavy_keys::HeavyCursor;
use super::{GitPanel, GitPanelEvent};
use crate::actions::{ConfirmItem, DropItem, SelectNextItem, SelectPreviousItem};
use crate::strings as s;

impl GitPanel {
    /// The block; nothing while the repository shown has nothing heavy lying about.
    pub(super) fn render_heavy(
        &self,
        window: &Window,
        cx: &Context<Self>,
    ) -> Option<gpui::AnyElement> {
        let theme = cx.theme();
        let m = self.model.read(cx);
        let weighed = m.repo()?.weighed.as_ref()?;
        let count = weighed.rows.len() + weighed.past;
        if count == 0 && weighed.kept == 0 {
            return None;
        }
        let open = self.heavy_open;
        let keyed = focus_visible(cx) && self.heavy_focus.is_focused(window);
        // The cursor: a row, by its path (a look that reorders the rows keeps it on its entry),
        // the line of what stays kept, or the head, shown by a background on the keyboard only.
        let (cursor, on_kept) = match self.heavy_cursor.as_ref().filter(|_| open) {
            Some(HeavyCursor::Row(p)) => {
                (weighed.rows.iter().position(|l| l.heavy.path == *p), false)
            }
            Some(HeavyCursor::Kept) => (None, weighed.kept > 0),
            None => (None, false),
        };
        let title = match count {
            // Only entries the trash would not take: their line says how many.
            0 => s::heavy_title_plain().to_string(),
            // Allocated: the head's words, once per frame while there are rows.
            _ => s::heavy_title().replace("{n}", &count.to_string()),
        };
        let head = div()
            .id("heavy-head")
            .px(space::S2)
            .py(space::S1)
            .rounded(radius::SM)
            .flex()
            .items_center()
            .gap(space::S1)
            .cursor_pointer()
            .text_scale(TextSize::Xs)
            .text_color(theme.text_faint)
            .hover(|d| d.text_color(theme.text_muted))
            .when(keyed && cursor.is_none() && !on_kept, |d| {
                d.bg(theme.bg_hover)
            })
            .on_click(cx.listener(|this, _, _, cx| this.fold_heavy(cx)))
            // Its chevron points to the rows above it when they show.
            .child(
                Icon::new(match open {
                    true => IconName::ChevronUp,
                    false => IconName::ChevronRight,
                })
                .size(IconSize::Sm)
                .color(theme.text_faint),
            )
            .child(title);
        let mut block = div()
            .id("heavy")
            .track_focus(&self.heavy_focus)
            .key_context("GitHeavy")
            .on_action(cx.listener(|this, _: &SelectNextItem, _, cx| this.step_heavy(1, cx)))
            .on_action(cx.listener(|this, _: &SelectPreviousItem, _, cx| this.step_heavy(-1, cx)))
            .on_action(cx.listener(|this, _: &ConfirmItem, window, cx| {
                // Cloned: the cursor's place, acted on past the borrow of the panel.
                match this.heavy_cursor.clone().filter(|_| this.heavy_open) {
                    Some(HeavyCursor::Row(path)) => this.heavy_at(&path, false, window, cx),
                    Some(HeavyCursor::Kept) => this.reveal_kept(cx),
                    None => this.fold_heavy(cx),
                }
            }))
            .on_action(cx.listener(|this, _: &DropItem, window, cx| {
                // Cloned: as above.
                if let Some(HeavyCursor::Row(path)) =
                    this.heavy_cursor.clone().filter(|_| this.heavy_open)
                {
                    this.heavy_at(&path, true, window, cx);
                }
            }))
            .flex()
            .flex_col()
            .gap(space::S1);
        if open {
            let now = chrono::Utc::now().timestamp_millis();
            // Each row a child of the list that scrolls: the cursor scrolls its row into sight.
            let mut rows = div()
                .id("heavy-rows")
                .track_scroll(&self.scrolls.heavy)
                .autoscroll(&self.scrolls.heavy)
                .scrollbar("git-heavy-bar", &self.scrolls.heavy)
                .on_scroll_wheel(own_wheel(&self.scrolls.heavy))
                .max_h(size::UNFOLDED_LIST)
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .gap(space::S1);
            // Allocated below: each row's elements, once per frame while the block is open.
            for (k, row) in weighed.rows.iter().enumerate() {
                rows = rows.child(self.heavy_row(row, now, keyed && cursor == Some(k), cx));
            }
            if weighed.past > 0 {
                rows = rows.child(
                    div()
                        .px(space::S2)
                        .text_scale(TextSize::Xs)
                        .text_color(theme.text_faint)
                        // Allocated: the line's words, once per frame.
                        .child(s::heavy_more().replace("{n}", &weighed.past.to_string())),
                );
            }
            block = block.child(rows);
            // What the system's trash would not take stays in the git folder: said, and shown
            // in its folder on a click or Enter on the cursor (the user's to move or delete).
            if weighed.kept > 0 {
                block = block.child(
                    div()
                        .id("heavy-kept")
                        .px(space::S2)
                        .py(space::S1)
                        .rounded(radius::SM)
                        .cursor_pointer()
                        .hover(|d| d.bg(theme.bg_hover))
                        .when(keyed && on_kept, |d| d.bg(theme.bg_hover))
                        .text_scale(TextSize::Xs)
                        .text_color(theme.text_muted)
                        // Allocated: the line's words, once per frame.
                        .child(
                            match weighed.kept {
                                1 => s::heavy_kept_one(),
                                _ => s::heavy_kept(),
                            }
                            .replace("{n}", &weighed.kept.to_string())
                            .replace("{size}", &s::bytes(weighed.kept_bytes)),
                        )
                        .on_click(cx.listener(|this, _, _, cx| this.reveal_kept(cx))),
                );
            }
        }
        Some(block.child(head).into_any_element())
    }

    /// One entry's row; `ring`: the keyboard's cursor is on it.
    fn heavy_row(
        &self,
        row: &Leftover,
        now: i64,
        ring: bool,
        cx: &Context<Self>,
    ) -> gpui::AnyElement {
        let theme = cx.theme();
        let h = &row.heavy;
        // Shared: the row's path, its ids and what its clicks find it by (never its rank, which
        // changes as entries come and go). Allocated once per row drawn.
        let path = SharedString::from(h.path.clone());
        let (row_id, trash_id, group) = (
            SharedString::from(format!("heavy-{path}")),
            SharedString::from(format!("heavy-trash-{path}")),
            SharedString::from(format!("heavy-row-{path}")),
        );
        let (reveal_path, trash_path) = (path.clone(), path.clone());
        let title = row
            .by
            .as_deref()
            .and_then(|id| self.model.read(cx).meta(id))
            .map(|m| m.title.as_str())
            .filter(|t| !t.trim().is_empty());
        div()
            .id(row_id)
            .group(group.clone())
            .px(space::S2)
            .py(space::S1)
            .rounded(radius::SM)
            .flex()
            .items_start()
            .gap(space::S2)
            .cursor_pointer()
            .hover(|d| d.bg(theme.bg_hover))
            .when(ring, |d| d.bg(theme.bg_hover))
            .on_click(cx.listener(move |this, _, window, cx| {
                this.heavy_at(&reveal_path, false, window, cx);
            }))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(
                        // A path is told apart by its end: cut at its start.
                        div()
                            .text_scale(TextSize::Sm)
                            .text_color(theme.text)
                            .child(OneLine::new(path).keep_end()),
                    )
                    .child(
                        div()
                            .text_scale(TextSize::Xs)
                            .text_color(theme.text_muted)
                            .child(OneLine::new(details(row, now))),
                    )
                    // The conversation that named it, on a line of its own: a title is long.
                    .children(title.map(|t| {
                        div()
                            .text_scale(TextSize::Xs)
                            .text_color(theme.text_faint)
                            .child(OneLine::new(s::heavy_by().replace("{title}", t)))
                    })),
            )
            .child(
                // On hover and on the keyboard's cursor; out of the tab order: the block's cursor
                // reaches each row (Delete).
                IconButton::new(trash_id, IconName::Trash, s::heavy_trash())
                    .tab_stop(false)
                    .reveal_on_hover(group)
                    .revealed(ring)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        cx.stop_propagation();
                        this.heavy_at(&trash_path, true, window, cx);
                    })),
            )
            .into_any_element()
    }

    /// The last commit when it is unusual, in one line with its Undo; gone once dismissed (for
    /// that commit), taken back, or followed by another.
    pub(super) fn render_unusual(&self, cx: &Context<Self>) -> Option<gpui::AnyElement> {
        let theme = cx.theme();
        let m = self.model.read(cx);
        let repo = m.repo()?;
        let unusual = repo.weighed.as_ref()?.unusual.as_ref()?;
        if m.unusual_dismissed.contains(&unusual.oid) {
            return None;
        }
        let blocked = repo.busy.as_ref().is_some_and(|op| *op != Op::Fetch);
        let line = match unusual.files {
            1 => s::unusual_line_one(),
            _ => s::unusual_line(),
        }
        // Allocated: the line's words, once per frame while it shows.
        .replace("{files}", &s::count(u64::from(unusual.files)))
        .replace("{size}", &s::bytes(unusual.bytes));
        let hint = match unusual.pushed {
            true => s::unusual_undo_pushed_hint(),
            false => s::unusual_undo_hint(),
        };
        // Cloned: the button's handler owns what it takes back.
        let (undo, dismiss) = (unusual.clone(), unusual.oid.clone());
        Some(
            div()
                .flex()
                .flex_col()
                .gap(space::S2)
                .px(space::S3)
                .py(space::S2)
                .rounded(radius::MD)
                .bg(theme.bg_surface)
                .child(
                    div()
                        .flex()
                        .items_start()
                        .gap(space::S2)
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_scale(TextSize::Xs)
                                .text_color(theme.text)
                                .child(line),
                        )
                        .child(
                            IconButton::new("unusual-dismiss", IconName::X, s::dismiss()).on_click(
                                cx.listener(move |this, _, _, cx| {
                                    // Cloned: the model keeps which commit was dismissed.
                                    let oid = dismiss.clone();
                                    this.model
                                        .update(cx, |m, _| m.unusual_dismissed.insert(oid));
                                    cx.notify();
                                }),
                            ),
                        ),
                )
                .child(
                    // Its label lines up with the line above (the button's padding holds the
                    // hover).
                    div().flex().ml(-space::S2).child(
                        Button::new("unusual-undo", s::unusual_undo())
                            .ghost()
                            .small()
                            .icon(IconName::Undo)
                            .tooltip(hint)
                            .disabled(blocked)
                            .on_click(cx.listener(move |this, _, _, cx| this.uncommit(&undo, cx))),
                    ),
                )
                .into_any_element(),
        )
    }

    /// The unusual commit taken back; once it went, the window offers to put it back.
    pub fn uncommit(&mut self, unusual: &Unusual, cx: &mut Context<Self>) {
        let Some(folder) = self.model.read(cx).folder() else {
            return;
        };
        let text = match unusual.pushed {
            true => s::unusual_reverted(),
            false => s::unusual_undone(),
        };
        // Owned: what the notice says and runs, once the commit is taken back.
        let op = Op::Uncommit(unusual.oid.clone());
        let undo = Op::Recommit(unusual.oid.clone());
        self.undoing
            .push((folder, op.clone(), text.to_string(), undo));
        self.run(op, cx);
    }

    /// The actions that offer their Undo and ended: each that went through, the window offers
    /// it (two moved to the trash in a row each keep their own).
    pub(super) fn on_undoable(&mut self, cx: &mut Context<Self>) {
        // Taken out to look at each against the model; those still running go back.
        let pending = std::mem::take(&mut self.undoing);
        for (folder, op, text, undo) in pending {
            let ended = match self.model.read(cx).repos.get(&folder) {
                Some(repo) if repo.busy.is_none() && repo.last.as_ref() == Some(&op) => {
                    Some(repo.error.is_none())
                }
                _ => None,
            };
            match ended {
                Some(true) => {
                    // A commit taken back is said no more, put back or not: the user chose. A
                    // failure leaves its line, to try again.
                    if let Op::Uncommit(oid) = &op {
                        // Cloned: the model keeps its id, the notice's Undo the action.
                        let oid = oid.clone();
                        self.model
                            .update(cx, |m, _| m.unusual_dismissed.insert(oid));
                    }
                    cx.emit(GitPanelEvent::Undoable { text, folder, undo })
                }
                Some(false) => {}
                None => self.undoing.push((folder, op, text, undo)),
            }
        }
    }
}

/// A row's second line: its size (at least, when its folder could not be weighed whole), what
/// it is, and its age.
fn details(row: &Leftover, now: i64) -> String {
    let h = &row.heavy;
    let size = match h.more {
        true => s::heavy_at_least().replace("{size}", &s::bytes(h.bytes)),
        false => s::bytes(h.bytes),
    };
    let kind = match h.kind {
        HeavyKind::Archive => Some(s::heavy_archive()),
        HeavyKind::Dump => Some(s::heavy_dump()),
        HeavyKind::Crash => Some(s::heavy_crash()),
        HeavyKind::Log => Some(s::heavy_log()),
        HeavyKind::Backup => Some(s::heavy_backup()),
        HeavyKind::RepoCopy => Some(s::heavy_repo_copy()),
        HeavyKind::Large => None,
    };
    // One line, grown in place: its size, then what it is and its age when known.
    let mut line = size;
    if let Some(kind) = kind {
        line.push_str(", ");
        line.push_str(kind);
    }
    if h.changed > 0 {
        line.push_str(", ");
        line.push_str(&s::ago().replace("{d}", &s::duration(now - h.changed * 1000)));
    }
    line
}
