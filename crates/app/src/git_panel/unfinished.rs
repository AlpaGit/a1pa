//! What is left to do in the folder the git panel shows (`alpaa_engine::unfinished`): its TEMP
//! markers, under a head that folds and unfolds them ("Left to do (3)"), folded at first. The
//! block grows upward from the actions, as the scripts do: its head sits under its rows, so the
//! head clicked stays under the pointer (AGENTS.md §3.5). Each marker shows its place, what is
//! left and what it waits for; a click opens it at its line in the editor its project goes by,
//! and a button on hover and on the cursor copies its place (its path on the machine). The block is one tab stop: Up
//! and Down move a cursor over the rows and the head, Enter opens a row or folds the head, Cmd or
//! Ctrl+C copies a row's place. A long list scrolls, and draws `DRAWN` rows at most, the others
//! counted; when the panel lacks height, the blocks over the actions scroll together (`foot`).

use alpaa_engine::unfinished::{Mark, said};
use alpaa_ui::Autoscroll;
use alpaa_ui::scrollbar::Scrollbars;
use alpaa_ui::{
    ActiveTheme, Icon, IconButton, IconName, IconSize, OneLine, StyledExt, TextSize, focus_visible,
    radius, size, space,
};
use gpui::{
    ClipboardItem, Context, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder,
};

use super::GitPanel;
use super::foot::own_wheel;
use crate::actions::{ConfirmItem, CopyItem, SelectNextItem, SelectPreviousItem};

/// The rows drawn at most: each is laid out at every frame the panel draws, and a folder with
/// more open markers than this is better read in the terminal's dialog or by an agent.
const DRAWN: usize = 100;

impl GitPanel {
    /// The block; nothing while the folder shown has no marker.
    pub(super) fn render_unfinished(
        &self,
        window: &Window,
        cx: &Context<Self>,
    ) -> Option<gpui::AnyElement> {
        let theme = cx.theme();
        let m = self.model.read(cx);
        let folder = m.folder()?;
        let marks = m.unfinished_in(&folder)?;
        let open = self.unfinished_open;
        let keyed = focus_visible(cx) && self.unfinished_focus.is_focused(window);
        let drawn = marks.marks.len().min(DRAWN);
        // The cursor: a row, or the head (None), shown by a background on the keyboard only.
        let cursor = self.unfinished_cursor.filter(|&k| open && k < drawn);
        let head_ring = keyed && cursor.is_none();
        // Allocated: the head's words, once per frame while there are markers.
        let head = said::fill(said::title_count(), marks.count(), "");
        let head = div()
            .id("unfinished-head")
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
            .when(head_ring, |d| d.bg(theme.bg_hover))
            .on_click(cx.listener(|this, _, _, cx| this.fold_unfinished(None, cx)))
            // Its chevron points to the rows above it when they show.
            .child(
                Icon::new(match open {
                    true => IconName::ChevronUp,
                    false => IconName::ChevronRight,
                })
                .size(IconSize::Sm)
                .color(theme.text_faint),
            )
            .child(head);
        let mut block = div()
            .id("unfinished")
            .track_focus(&self.unfinished_focus)
            .key_context("GitUnfinished")
            .on_action(cx.listener(|this, _: &SelectNextItem, _, cx| this.step_unfinished(1, cx)))
            .on_action(
                cx.listener(|this, _: &SelectPreviousItem, _, cx| this.step_unfinished(-1, cx)),
            )
            .on_action(cx.listener(|this, _: &ConfirmItem, _, cx| {
                match this.unfinished_cursor.filter(|_| this.unfinished_open) {
                    Some(k) => this.act_unfinished(k, false, cx),
                    None => this.fold_unfinished(None, cx),
                }
            }))
            .on_action(cx.listener(|this, _: &CopyItem, _, cx| {
                if let Some(k) = this.unfinished_cursor.filter(|_| this.unfinished_open) {
                    this.act_unfinished(k, true, cx);
                }
            }))
            .flex()
            .flex_col()
            .gap(space::S1);
        if open {
            // Each row a child of the list that scrolls: the cursor scrolls its row into sight.
            let mut rows = div()
                .id("unfinished-rows")
                .track_scroll(&self.scrolls.unfinished)
                .autoscroll(&self.scrolls.unfinished)
                .scrollbar("git-unfinished-bar", &self.scrolls.unfinished)
                .on_scroll_wheel(own_wheel(&self.scrolls.unfinished))
                .max_h(size::UNFOLDED_LIST)
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .gap(space::S1);
            for (k, mark) in marks.marks.iter().take(DRAWN).enumerate() {
                rows = rows.child(self.unfinished_row(k, mark, keyed && cursor == Some(k), cx));
            }
            let past = marks.count() - drawn;
            if past > 0 {
                rows = rows.child(
                    div()
                        .px(space::S2)
                        .text_scale(TextSize::Xs)
                        .text_color(theme.text_faint)
                        .child(said::fill(said::more(), past, "")),
                );
            }
            block = block.child(rows);
        }
        Some(block.child(head).into_any_element())
    }

    /// One marker's row; `ring`: the keyboard's cursor is on it.
    fn unfinished_row(
        &self,
        k: usize,
        mark: &Mark,
        ring: bool,
        cx: &Context<Self>,
    ) -> gpui::AnyElement {
        let theme = cx.theme();
        // Shared: the row's place, its ids and what its clicks find it by (never its rank,
        // which changes as markers come and go). Allocated once per row drawn.
        let place = SharedString::from(mark.place());
        let (row_id, copy_id, group) = (
            SharedString::from(format!("unfinished-{place}")),
            SharedString::from(format!("unfinished-copy-{place}")),
            SharedString::from(format!("unfinished-row-{place}")),
        );
        let (open_place, copy_place) = (place.clone(), place.clone());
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
            .on_click(cx.listener(move |this, _, _, cx| {
                this.unfinished_cursor = Some(k);
                this.mark_at(&open_place, false, cx);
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
                            .text_scale(TextSize::Xs)
                            .text_color(theme.text_faint)
                            .child(OneLine::new(place).keep_end()),
                    )
                    .child(
                        div()
                            .text_scale(TextSize::Sm)
                            .text_color(theme.text)
                            .line_clamp(2)
                            // Copied: the marker's words into the element, once per row drawn.
                            .child(SharedString::from(mark.text.clone())),
                    )
                    .children(mark.waits.as_deref().map(|w| {
                        div()
                            .text_scale(TextSize::Xs)
                            .text_color(theme.text_muted)
                            .child(OneLine::new(said::fill(said::waits(), 0, w)))
                    })),
            )
            .child(
                // On hover and on the keyboard's cursor; out of the tab order: the block's cursor
                // reaches each row (Cmd/Ctrl+C copies).
                IconButton::new(copy_id, IconName::Copy, said::copy_place())
                    .tab_stop(false)
                    .reveal_on_hover(group)
                    .revealed(ring)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.mark_at(&copy_place, true, cx);
                    })),
            )
            .into_any_element()
    }

    /// The list unfolded and focused, the cursor on its first row: the user asked it (the
    /// chip's count, the palette's "Left to do").
    pub fn show_unfinished(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.unfinished_open = true;
        self.unfinished_cursor = Some(0);
        window.focus(&self.unfinished_focus);
        // The cursor's row in sight once the block is laid out open, as `show_heavy`.
        cx.on_next_frame(window, |_, window, cx| {
            cx.on_next_frame(window, |this, _, cx| {
                this.reveal_row(&this.scrolls.unfinished, 0);
                cx.notify();
            })
        });
        cx.notify();
    }

    /// The head folds or unfolds the rows (`open`: to this state; None: the other).
    fn fold_unfinished(&mut self, open: Option<bool>, cx: &mut Context<Self>) {
        self.unfinished_open = open.unwrap_or(!self.unfinished_open);
        self.unfinished_cursor = None;
        cx.notify();
    }

    /// The cursor moved by `by` over the rows drawn, then the head under them.
    fn step_unfinished(&mut self, by: isize, cx: &mut Context<Self>) {
        let rows = match self.unfinished_open {
            true => {
                let m = self.model.read(cx);
                m.folder()
                    .and_then(|f| m.unfinished_in(&f))
                    .map_or(0, |ms| ms.marks.len().min(DRAWN))
            }
            false => 0,
        };
        // Places from the top: each row, then the head last.
        let at = self.unfinished_cursor.unwrap_or(rows) as isize;
        let to = (at + by).clamp(0, rows as isize) as usize;
        self.unfinished_cursor = (to < rows).then_some(to);
        if to < rows {
            self.reveal_row(&self.scrolls.unfinished, to);
        } else {
            self.reveal_foot(super::foot::FootBlock::Unfinished, cx);
        }
        cx.notify();
    }

    /// The `k`-th row opened, or its place copied.
    fn act_unfinished(&mut self, k: usize, copy: bool, cx: &mut Context<Self>) {
        let place = {
            let m = self.model.read(cx);
            let Some(mark) = m
                .folder()
                .and_then(|f| m.unfinished_in(&f))
                .and_then(|ms| ms.marks.get(k))
            else {
                return;
            };
            mark.place()
        };
        self.mark_at(&place, copy, cx);
    }

    /// The marker at `place` (`file:line`) of the folder shown opened in the editor its project
    /// goes by, or its path on the machine copied and said by the notice; nothing when it went
    /// meanwhile.
    fn mark_at(&mut self, place: &str, copy: bool, cx: &mut Context<Self>) {
        let Some((file, line)) = place
            .rsplit_once(':')
            .and_then(|(f, l)| Some((f, l.parse::<u32>().ok()?)))
        else {
            return;
        };
        let found = {
            let m = self.model.read(cx);
            m.folder().and_then(|folder| {
                let mark = m
                    .unfinished_in(&folder)?
                    .marks
                    .iter()
                    .find(|mk| mk.file == file && mk.line == line)?;
                // Copied: the marker outlives the borrow of the model the opening takes.
                Some((folder, mark.clone()))
            })
        };
        let Some((folder, mark)) = found else {
            return;
        };
        if copy {
            cx.write_to_clipboard(ClipboardItem::new_string(mark.path_place(&folder)));
            self.model.update(cx, |_, cx| {
                cx.emit(crate::model::Change::Told(said::copied().to_string()))
            });
        } else {
            self.model
                .update(cx, |m, cx| m.open_mark(&folder, &mark, cx));
        }
    }
}
