//! Text selected in a reply, used: copied (Cmd/Ctrl+C where no field takes the keys), quoted in
//! the message being written (its keys, the offer under it, its menu), asked about on the side,
//! searched for in the conversations (its menu).

use alpaa_ui::markdown::{clear_selection, selected_text};
use gpui::{ClipboardItem, Context, Window};

use super::{Page, Workspace};
use crate::hooks::SelectionUse;

/// The words a search of the conversations starts from: a selection's first words, on one line
/// (the palette's field holds one).
const SEARCHED_WORDS: usize = 12;

impl Workspace {
    /// Cmd/Ctrl+C with no field taking it: the text selected in a reply is copied, if any.
    pub(super) fn copy_selection(&mut self, cx: &mut Context<Self>) {
        match selected_text(cx) {
            Some(text) => cx.write_to_clipboard(ClipboardItem::new_string(text)),
            None => cx.propagate(),
        }
    }

    /// The quote's keys: the text selected in a reply, else, from the thread's keyboard cursor,
    /// its whole message.
    pub(super) fn quote_selection(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = selected_text(cx).or_else(|| self.thread.read(cx).cursor_text(window, cx));
        if let Some(text) = text {
            self.use_selection(SelectionUse::Quote, text, window, cx);
        }
    }

    /// Text selected in a reply goes where the user said: quoted in the message being written (in
    /// the side question's field when it is open), asked about on the side, searched for.
    pub(super) fn use_selection(
        &mut self,
        used: SelectionUse,
        text: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match used {
            SelectionUse::Quote => match &self.side {
                Some((side, _)) => side.update(cx, |s, cx| s.quote(&text, window, cx)),
                None => {
                    if self.page != Page::Thread {
                        self.show(Page::Thread, window, cx);
                    }
                    self.composer.update(cx, |c, cx| c.quote(&text, window, cx));
                }
            },
            SelectionUse::Ask => {
                if self.side.is_none() {
                    self.open_side(window, cx);
                }
                if let Some((side, _)) = &self.side {
                    side.update(cx, |s, cx| s.quote(&text, window, cx));
                }
            }
            // A pane's thread hands its commands to its own composer (`panes`): here, a thread
            // with no pane of its own, the active one's.
            SelectionUse::Command => {
                if self.page != Page::Thread {
                    self.show(Page::Thread, window, cx);
                }
                self.composer
                    .update(cx, |c, cx| c.put_command(&text, window, cx));
            }
            SelectionUse::Search => {
                if self.palette.is_none() {
                    self.open_palette(window, cx);
                }
                // Owned by the palette's field: the selection's first words, on one line.
                let words = text
                    .split_whitespace()
                    .take(SEARCHED_WORDS)
                    .collect::<Vec<_>>()
                    .join(" ");
                if let Some(palette) = &self.palette {
                    palette.update(cx, |p, cx| p.search_for(&words, cx));
                }
            }
        }
        // Used: what was selected is let go.
        if used == SelectionUse::Quote {
            clear_selection(cx);
        }
        cx.notify();
    }
}
