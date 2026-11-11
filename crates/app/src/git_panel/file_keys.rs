//! The changed files from the keyboard (AGENTS.md §3: keyboard first). The list is one tab stop;
//! inside it, Up and Down move a cursor from file to file, Enter shows the file's lines beside the
//! panel (and while they show, the arrows show the file they move to), and Shift+F10 or the Menu
//! key open the file's menu under its row, as a right click opens it at the pointer. The cursor's
//! row shows its ring only on the keyboard; the file whose lines show is marked always.

use alpaa_engine::git::Probe;
use alpaa_ui::{ActiveTheme, focus_visible, radius, size};
use gpui::{
    Context, InteractiveElement, ParentElement, ScrollStrategy, Styled, Window, div,
    prelude::FluentBuilder,
};

use super::{GitPanel, GitPanelEvent};
use crate::actions::{ConfirmItem, ContextMenu, SelectNextItem, SelectPreviousItem};

impl GitPanel {
    /// How many files the folder shown has changed.
    fn changes_len(&self, cx: &gpui::App) -> usize {
        match self.model.read(cx).repo().and_then(|r| r.probe.as_ref()) {
            Some(Probe::Repo(status)) => status.changes.len(),
            _ => 0,
        }
    }

    /// The file the cursor is on, followed by its path as the list changes; a file gone leaves
    /// the cursor at its place (the first one at first).
    pub(super) fn change_at(&self, cx: &gpui::App) -> Option<usize> {
        let Some(Probe::Repo(status)) = self.model.read(cx).repo().and_then(|r| r.probe.as_ref())
        else {
            return None;
        };
        let n = status.changes.len();
        if n == 0 {
            return None;
        }
        Some(match &self.change_cursor {
            // No cursor yet (the panel opened again, another folder shown): the file whose
            // lines show, if it is here, else the first.
            None => self
                .diff_mark
                .as_ref()
                .filter(|(f, _)| self.shown.as_ref() == Some(f))
                .and_then(|(_, path)| status.changes.iter().position(|c| c.path == *path))
                .unwrap_or(0),
            Some((at, path)) => status
                .changes
                .iter()
                .position(|c| c.path == *path)
                .unwrap_or((*at).min(n - 1)),
        })
    }

    /// The cursor on file `k` of the list shown.
    pub(super) fn set_change_cursor(&mut self, k: usize, cx: &gpui::App) {
        let path = match self.model.read(cx).repo().and_then(|r| r.probe.as_ref()) {
            // Owned: the cursor keeps its file's path across changes of the list.
            Some(Probe::Repo(status)) => status.changes.get(k).map(|c| c.path.clone()),
            _ => None,
        };
        self.change_cursor = path.map(|p| (k, p));
    }

    /// The cursor one file down (`delta` 1) or up (-1), staying in the list, its row in view.
    fn move_change(&mut self, delta: isize, cx: &mut Context<Self>) {
        let n = self.changes_len(cx);
        let Some(at) = self.change_at(cx) else {
            return;
        };
        let next = (at as isize + delta).clamp(0, n as isize - 1) as usize;
        self.set_change_cursor(next, cx);
        self.changes_scroll
            .scroll_to_item(next, ScrollStrategy::Center);
        // While a file's lines show, the arrows show the file they move to.
        if self.diff_mark.is_some() && next != at {
            self.open_diff(next, cx);
        }
        cx.notify();
    }

    /// Enter: the cursor's file's lines, beside the panel.
    fn open_change(&mut self, cx: &mut Context<Self>) {
        if let Some(k) = self.change_at(cx) {
            self.open_diff(k, cx);
        }
    }

    /// Asks the window for the lines of the `k`-th file of the folder shown.
    pub(super) fn open_diff(&mut self, k: usize, cx: &mut Context<Self>) {
        let asked = {
            let m = self.model.read(cx);
            match (m.folder(), m.repo().and_then(|r| r.probe.as_ref())) {
                // Owned: the window keeps them while the lines show (a path and a file's).
                (Some(folder), Some(Probe::Repo(status))) => {
                    status.changes.get(k).map(|c| (folder, c.path.clone()))
                }
                _ => None,
            }
        };
        if let Some((folder, path)) = asked {
            cx.emit(GitPanelEvent::Diff {
                folder,
                path,
                against: None,
            });
        }
    }

    /// Shift+F10 or the Menu key: the cursor's file menu, under its row.
    fn change_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(k) = self.change_at(cx) {
            self.open_file_menu(k, None, window, cx);
        }
    }

    /// The list of changes as a tab stop with its cursor's keys, around `list`.
    pub(super) fn changes_keys(&self, list: gpui::AnyElement, cx: &Context<Self>) -> gpui::Div {
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .track_focus(&self.changes_focus)
            .key_context("GitChanges")
            .on_action(cx.listener(|this, _: &SelectNextItem, _, cx| this.move_change(1, cx)))
            .on_action(cx.listener(|this, _: &SelectPreviousItem, _, cx| this.move_change(-1, cx)))
            .on_action(cx.listener(|this, _: &ConfirmItem, _, cx| this.open_change(cx)))
            .on_action(
                cx.listener(|this, _: &ContextMenu, window, cx| this.change_menu(window, cx)),
            )
            .child(list)
    }

    /// The row of file `k` (`path`), `row` as drawn: with the cursor's background when the list
    /// has the keyboard (a ring would be cut by the list's edges) or when its lines show beside
    /// the panel, and the menu opened from the keyboard under it.
    pub(super) fn change_cursor_row(
        &self,
        k: usize,
        path: &str,
        row: gpui::Div,
        window: &Window,
        cx: &Context<Self>,
    ) -> gpui::Div {
        let here = self.change_at(cx) == Some(k);
        let shown = self
            .diff_mark
            .as_ref()
            .is_some_and(|(f, p)| p == path && self.shown.as_ref() == Some(f));
        let ring = shown || (here && focus_visible(cx) && self.changes_focus.is_focused(window));
        let menu = self
            .file_menu
            .as_ref()
            .filter(|m| here && !m.at_pointer())
            .map(|m| m.render());
        let theme = cx.theme();
        row.relative()
            .rounded(radius::SM)
            .cursor_pointer()
            // Marked, it stays marked under the pointer.
            .when(ring, |d| d.bg(theme.bg_active))
            .when(!ring, |d| d.hover(|d| d.bg(theme.bg_hover)))
            .when_some(menu, |d, menu| {
                d.child(
                    div()
                        .absolute()
                        .top_full()
                        .right_0()
                        .w(size::MENU_WIDTH)
                        .child(menu),
                )
            })
    }
}
