//! A message opened from a search shows the words found in it for a moment (AGENTS.md §3,
//! "Recherche"), then they are unmarked: the eye lands on them, nothing stays marked. The
//! thread's find (`find`) holds them on its message while its bar is open.

use std::rc::Rc;
use std::time::Duration;

use alpaa_ui::markdown::Highlighter;
use gpui::{Context, ListOffset, px};

use super::ThreadView;

/// How long the words found stay marked.
const FLASH_FOR: Duration = Duration::from_millis(2500);

/// The frames a search waits for its message to be painted before it lands on the word.
const LAND_TRIES: u8 = 8;

/// The words found, where: a conversation and the message the search opened.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Flash {
    pub conversation: String,
    pub index: u64,
    pub words: String,
    /// Marked until told otherwise (`end_flash`), not for a moment: the thread's find.
    pub hold: bool,
}

impl ThreadView {
    /// The search opened `index` in `conversation` for `words`: they show there once the message
    /// is on screen.
    pub fn flash(
        &mut self,
        conversation: String,
        index: u64,
        words: String,
        cx: &mut Context<Self>,
    ) {
        self.flash = Some(Flash {
            conversation,
            index,
            words,
            hold: false,
        });
        self.flashing = None;
        self._flash_end = None;
        self.show_flash(cx);
    }

    /// As `flash`, the words staying marked until `end_flash` (the thread's find moves on or
    /// closes).
    pub(super) fn hold_flash(
        &mut self,
        conversation: String,
        index: u64,
        words: String,
        cx: &mut Context<Self>,
    ) {
        self.flash = Some(Flash {
            conversation,
            index,
            words,
            hold: true,
        });
        self.flashing = None;
        self._flash_end = None;
        self.show_flash(cx);
    }

    /// The message of the flash, once its conversation shows it: its words are marked, and
    /// unmarked a moment later.
    pub(super) fn show_flash(&mut self, cx: &mut Context<Self>) {
        let Some(flash) = self.flash.clone() else {
            return;
        };
        if self.id.as_deref() != Some(flash.conversation.as_str()) {
            return;
        }
        // The item that holds the message (a long message's pages make one item).
        let first = {
            let model = self.model.read(cx);
            let Some(t) = model.thread_of(self.id.as_deref()) else {
                return;
            };
            // Not held yet (a window on its way, the message outside what is loaded): it waits,
            // never spent on another message.
            let held = flash.index >= t.loaded_from
                && t.loaded_to.is_none_or(|to| flash.index < to)
                && !t.replacing();
            let k = t.items.partition_point(|i| i.first() <= flash.index);
            match k.checked_sub(1) {
                Some(k) if held && !self.rows.is_empty() => t.items[k].first(),
                _ => return,
            }
        };
        self.flash = None;
        self.flashing = Some((first, flash.words.clone()));
        // Brought onto the word once painted.
        self.landing = Some((first, 0));
        // A reply drawn later is marked as it is drawn (`markdown`).
        if let Some(md) = self.markdowns.get(first).cloned() {
            md.update(cx, |m, cx| {
                m.set_highlight(Some(highlighter(&flash.words)), cx)
            });
        }
        self._flash_end = (!flash.hold).then(|| {
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(FLASH_FOR).await;
                this.update(cx, |this, cx| this.end_flash(cx)).ok();
            })
        });
        cx.notify();
    }

    /// The words marked are unmarked, and a flash still waiting for its message is dropped.
    pub(super) fn end_flash(&mut self, cx: &mut Context<Self>) {
        self.flash = None;
        if let Some((first, _)) = self.flashing.take()
            && let Some(md) = self.markdowns.get(first).cloned()
        {
            md.update(cx, |m, cx| m.set_highlight(None, cx));
        }
        self._flash_end = None;
        cx.notify();
    }

    /// Brings the first word found into view, a third down the thread, once the message that
    /// holds it is painted: a long message opens on the word, not only on its top. A word near
    /// the message's top leaves it where the search put it. Tried for a few frames, then left.
    pub(super) fn land(&mut self, window: &gpui::Window, cx: &mut Context<Self>) {
        let Some((first, tries)) = self.landing else {
            return;
        };
        let found = self
            .markdowns
            .get(first)
            .and_then(|md| md.read(cx).found_at());
        let row = self.rows.row_of(first);
        let item = row.and_then(|ix| self.row_bounds(ix));
        let (Some((text, share)), Some(ix), Some(item)) = (found, row, item) else {
            // Not painted yet: the next frame tells.
            self.landing = (tries < LAND_TRIES).then_some((first, tries + 1));
            if self.landing.is_some() {
                // A notify inside a frame is not one: the next frame is asked for.
                window.request_animation_frame();
            }
            return;
        };
        self.landing = None;
        let word = text.top() + text.size.height * share;
        let offset = word - item.top() - self.list.viewport_bounds().size.height / 3.;
        if offset > px(0.) {
            self.list.scroll_to(ListOffset {
                item_ix: ix,
                offset_in_item: offset,
            });
            self.set_following(false, cx);
        }
    }
}

/// What finds the words of a search in a piece of text, as the search itself does.
pub(super) fn highlighter(words: &str) -> Highlighter {
    let words = words.to_string();
    Rc::new(move |text: &str| alpaa_engine::search::matches(text, &words))
}
