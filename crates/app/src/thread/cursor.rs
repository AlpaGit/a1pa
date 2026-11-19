//! The messages from the keyboard (AGENTS.md §3: keyboard first): once the thread has the focus
//! (F6), Up and Down move a cursor from message to message, shown by a ring, the message's
//! buttons revealed as on hover; Shift+F10 or the Menu key opens its menu (copy, edit or ask
//! again), and so does a right click on a message. The focus comes back to the thread after.

use alpaa_ui::focus::focus_ring;
use alpaa_ui::{radius, size};
use gpui::{
    AnyElement, App, Context, FocusHandle, InteractiveElement, IntoElement, MouseButton,
    ParentElement, Styled, Window, div, prelude::FluentBuilder,
};

use super::ThreadView;
use crate::model::Item;

/// The cursor's next place among the messages' first pages `firsts` (in order): one older or
/// newer; the newest when it is on none of them.
fn moved(firsts: &[u64], at: Option<u64>, older: bool) -> Option<u64> {
    let last = *firsts.last()?;
    let Some(k) = at.and_then(|a| firsts.iter().position(|&f| f == a)) else {
        return Some(last);
    };
    Some(if older {
        firsts[k.saturating_sub(1)]
    } else {
        firsts[(k + 1).min(firsts.len() - 1)]
    })
}

impl ThreadView {
    /// The focus that holds the thread (the workspace's zone): the cursor shows while it has it.
    pub fn set_zone(&mut self, zone: FocusHandle) {
        self.zone = Some(zone);
    }

    /// The cursor is on a message: its ring says where the thread's focus is.
    pub fn has_cursor(&self) -> bool {
        self.cursor.is_some()
    }

    /// The cursor shows while the thread has the focus, or its message's menu is open, and only
    /// while the keyboard leads (`:focus-visible`): a click on a message draws no ring.
    fn cursor_shown(&self, window: &Window, cx: &App) -> bool {
        alpaa_ui::focus_visible(cx)
            && (self.message_menu.is_some()
                || self.zone.as_ref().is_some_and(|z| z.is_focused(window)))
    }

    /// Up (older) or Down (newer): the cursor moves, and its message comes into view. It stops
    /// at every item, a folded line of steps too (Enter unfolds it).
    pub fn cursor_step(&mut self, older: bool, cx: &mut Context<Self>) {
        // Built per step: the items shown (a turn's folded details are not), a number each.
        let firsts: Vec<u64> = match self.model.read(cx).thread_of(self.id.as_deref()) {
            Some(t) => t
                .items
                .iter()
                .map(|i| i.first())
                .filter(|f| !self.folds.hidden(*f))
                .collect(),
            None => return,
        };
        let edge = if older { firsts.first() } else { firsts.last() };
        if edge.is_some() && self.cursor.as_ref() == edge {
            self.model.update(cx, |m, _| {
                if older {
                    m.load_older(self.id.as_deref());
                } else {
                    m.load_newer(self.id.as_deref());
                }
            });
        }
        self.cursor = moved(&firsts, self.cursor, older);
        if let Some(ix) = self.cursor.and_then(|c| self.rows.row_of(c)) {
            self.stop_glide();
            self.list.scroll_to_reveal_item(ix);
            self.set_following(false, cx);
        }
        cx.notify();
    }

    /// Enter: the cursor's line of steps unfolds, or folds; on a message with images, its first
    /// image opens whole (the arrows go through the others there); on a reply that writes known
    /// commands, its last one goes to the field (the menu offers each).
    pub fn cursor_confirm(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(first) = self.cursor else {
            return;
        };
        // On a turn's folded details: they open.
        if let alpaa_engine::fold::Place::Line { turn, open: false } = self.folds.place(first) {
            self.toggle_turn(turn, cx);
            return;
        }
        match self.item(first, cx) {
            Some(Item::Steps { .. }) => self.toggle_steps(first, cx),
            // A report of another conversation that has words to fold or unfold.
            Some(Item::Other { kind, text, .. })
                if alpaa_engine::subchats::said::read(kind, &text)
                    .is_some_and(|r| alpaa_engine::subchats::said::has_body(r.said)) =>
            {
                self.toggle_steps(first, cx)
            }
            Some(Item::User { images, .. }) if !images.is_empty() => {
                // Allocated: the preview owns the ids it goes through.
                let ids = images.iter().map(alpaa_engine::files::hex).collect();
                self.model.update(cx, |m, cx| m.preview_among(ids, 0, cx));
            }
            Some(Item::User {
                text,
                files: Some(files),
                ..
            }) => super::sent_files::open_first(&self.model, &text, &files, cx),
            // A reply that writes a known command: its last one goes to the field.
            Some(Item::Agent { .. }) => {
                self.cursor_command(first, window, cx);
            }
            _ => {}
        }
    }

    /// Shift+F10, the Menu key: the menu of the text selected in a reply, else of the cursor's
    /// message (the newest, if none).
    pub fn cursor_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.open_selection_menu(window, cx) || self.open_words_menu_by_keys(window, cx) {
            return;
        }
        if self.cursor.is_none() {
            self.cursor_step(false, cx);
        }
        // A turn's folded details have no menu: Enter or the right arrow opens them.
        if self.cursor.is_some_and(|f| {
            matches!(
                self.folds.place(f),
                alpaa_engine::fold::Place::Line { open: false, .. }
            )
        }) {
            return;
        }
        if let Some(first) = self.cursor {
            self.open_message_menu(first, None, window, cx);
        }
    }

    /// The text of the cursor's message, while the thread has the focus: what the quote's keys
    /// quote with nothing selected.
    pub fn cursor_text(&self, window: &Window, cx: &App) -> Option<String> {
        let first = self.cursor?;
        if !self.cursor_shown(window, cx) {
            return None;
        }
        // Copied: the composer owns what it quotes. A message of the user's quotes its words,
        // as its bubble shows them, never the files that end its text (chips above it).
        let text = match self.item(first, cx)? {
            Item::User { text, files, .. } => {
                crate::model::own_words(&text, files.as_deref()).to_string()
            }
            Item::Agent { text, .. } | Item::Other { text, .. } => text.to_string(),
            Item::Steps { .. } => return None,
        };
        (!text.is_empty()).then_some(text)
    }

    /// The cursor on the message starting at `first`: its buttons show as on hover.
    pub(super) fn cursor_on(&self, first: u64, window: &Window, cx: &App) -> bool {
        self.cursor == Some(first) && self.cursor_shown(window, cx)
    }

    /// A message's row, with the cursor's ring (outside its edges: nothing moves), its menu, and
    /// the right click that opens it.
    pub(super) fn with_cursor(
        &self,
        first: u64,
        body: AnyElement,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let ring = self.cursor_on(first, window, cx);
        let menu = self
            .message_menu
            .as_ref()
            .filter(|m| m.first == first && !m.menu.at_pointer())
            .map(|m| m.menu.render());
        // Under the message, on its side: the user's on the right, the others on the left.
        let item = self.item(first, cx);
        let right = matches!(item, Some(Item::User { .. }));
        // A user's bubble and a turn's steps draw their own ring, as wide as they are; a message
        // of images alone has no bubble, so the row draws it.
        let own = matches!(&item, Some(Item::User { text, files, .. })
            if !crate::model::own_words(text, files.as_deref()).is_empty())
            || matches!(item, Some(Item::Steps { .. }));
        div()
            .relative()
            .child(body)
            .when(ring && !own, |d| d.child(focus_ring(radius::MD, cx)))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, event: &gpui::MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    // The pointer leads: no ring on the message while its menu is open.
                    alpaa_ui::focus::note_pointer(window, cx);
                    this.open_message_menu(first, Some(event.position), window, cx)
                }),
            )
            // Opened by the keyboard: under the message (at the pointer, the view draws it).
            .children(menu.map(|menu| {
                let at = div().absolute().top_full();
                let at = if right {
                    at.right_0().w(size::MENU_WIDTH)
                } else {
                    at.left_0()
                };
                at.child(menu).into_any_element()
            }))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The newest first; then one message at a time, stopping at both ends.
    #[test]
    fn the_cursor_moves_one_message_at_a_time() {
        let firsts = [0, 2, 5];
        assert_eq!(moved(&firsts, None, true), Some(5));
        assert_eq!(moved(&firsts, Some(5), true), Some(2));
        assert_eq!(moved(&firsts, Some(0), true), Some(0));
        assert_eq!(moved(&firsts, Some(2), false), Some(5));
        assert_eq!(moved(&firsts, Some(5), false), Some(5));
        assert_eq!(moved(&firsts, Some(3), false), Some(5), "gone: the newest");
        assert_eq!(moved(&[], None, true), None);
    }
}
