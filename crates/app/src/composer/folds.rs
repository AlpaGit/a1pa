//! A long paste shown folded in the composer: from 32 KiB (the user's choice), the field
//! holds it as a piece (`alpaa_ui::Piece`), a chip ("Texte collé, 42 lignes") that acts as one
//! character and stands for the text, word for word. It is only a display: what is sent, kept as
//! the draft, compared with another interface's draft or queued is the text unfolded
//! (`TextArea::full_text`), and copying or cutting gives the text too. Pasting the same text
//! again unfolds it in place, as do a click on the chip, Enter on it selected, the field's menu
//! and the palette; Cmd/Ctrl+Shift+V (paste as plain text) keeps a paste in line.
//!
//! What the window's composers folded is known by conversation while the app runs (`Known`, a
//! global bounded in bytes, so a pane closed or a conversation left keeps it): any text that
//! comes back to a field (its draft shown again or given back, a queued message, a draft put
//! aside, an edit, a send that failed) folds those pastes again (`Known::fold`), so the field
//! stays light whatever it holds.

use std::cmp::Reverse;
use std::ops::Range;
use std::rc::Rc;

use alpaa_ui::Fold;
use gpui::{Context, Global, Window};
// The clipboard read beside the UI thread (`paste_plain`).
#[cfg(windows)]
use gpui::AppContext;

use super::Composer;
use crate::strings as s;

/// From this many bytes a paste is folded: below it, the field takes it in line and stays fluid.
const BYTES: usize = 32 << 10;

/// The pastes known at most, in bytes: the oldest go first beyond it.
const KEPT: usize = 8 << 20;

/// Whether a paste of `text` is shown folded.
pub(super) fn folds_up(text: &str) -> bool {
    text.len() >= BYTES
}

/// The chip's words for a paste of `text`, an en space at each end: its padding, inside it (the
/// chip keeps a gap of its own beside it, `alpaa_ui` text area).
pub(super) fn label(text: &str) -> String {
    let lines = text.lines().count();
    // Allocated: the chip's words, its size written in them.
    let words = match lines {
        0 | 1 => s::pasted_chars().replace("{chars}", &text.chars().count().to_string()),
        _ => s::pasted_lines().replace("{lines}", &lines.to_string()),
    };
    // Allocated once per chip: the label the field holds.
    format!("\u{2002}{words}\u{2002}")
}

impl Composer {
    /// Words pasted: a long paste folds into a chip, the same one pasted again with nothing
    /// selected unfolds in place (the nearest to the caret), a short one goes in as it is.
    pub(super) fn paste_words(&mut self, text: String, cx: &mut Context<Self>) {
        // Line ends as the field keeps them (a folded paste is journaled as one kept in line).
        // Allocated: only for a text with a carriage return.
        let text = match text.contains('\r') {
            true => text.replace("\r\n", "\n").replace('\r', "\n"),
            false => text,
        };
        if !folds_up(&text) {
            self.input.update(cx, |i, cx| i.paste_text(&text, cx));
            return;
        }
        let field = self.input.read(cx);
        let caret = field.selection();
        let same = match caret.is_empty() {
            true => field
                .pieces()
                .iter()
                .enumerate()
                .filter(|(_, p)| *p.text == *text)
                .min_by_key(|(_, p)| p.range.start.abs_diff(caret.start))
                .map(|(ix, _)| ix),
            false => None,
        };
        if let Some(ix) = same {
            self.input.update(cx, |i, cx| i.unfold_piece(ix, cx));
            return;
        }
        let label = label(&text);
        // Moved into a shared text (copied once): the field's chip, its undo steps and the known
        // pastes hold it without copying it again.
        let text: Rc<str> = text.into();
        cx.default_global::<Known>()
            .remember(self.draft_of.as_deref(), Rc::clone(&text));
        self.input
            .update(cx, |i, cx| i.insert_piece(&label, text, cx));
    }

    /// Cmd/Ctrl+Shift+V: the clipboard's words alone, in line, never folded. Read beside the UI
    /// thread where the clipboard may hold a picture's bytes too (`alpaa_engine::clip`).
    pub fn paste_plain(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        #[cfg(windows)]
        {
            let this = cx.entity().downgrade();
            window
                .spawn(cx, async move |cx| {
                    let pasted = cx
                        .background_spawn(async { alpaa_engine::clip::read() })
                        .await;
                    this.update_in(cx, |c, _, cx| c.paste_in_line(pasted, cx))
                        .ok();
                })
                .detach();
        }
        #[cfg(not(windows))]
        {
            let _ = window;
            let pasted = super::clipboard::read(cx);
            self.paste_in_line(pasted, cx);
        }
    }

    fn paste_in_line(&mut self, pasted: alpaa_engine::clip::Pasted, cx: &mut Context<Self>) {
        if let alpaa_engine::clip::Pasted::Text(text) = pasted {
            self.input.update(cx, |i, cx| i.paste_text(&text, cx));
        }
    }
    /// The palette's "Unfold pasted text": the field's paste beside the caret, or every one, the
    /// focus in the field.
    pub fn unfold_pastes(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.focus(window, cx);
        self.input.update(cx, |i, cx| i.unfold_here(cx));
    }

    /// The pastes the user unfolded (a click, Enter, the menu, the palette, the same pasted
    /// again) are forgotten for the conversation: unfolded on purpose, they stay so when its
    /// text comes back. At each change of the field.
    pub(super) fn forget_unfolded(&mut self, cx: &mut Context<Self>) {
        let gone = self.input.update(cx, |i, _| i.take_unfolded());
        if gone.is_empty() {
            return;
        }
        let known = cx.default_global::<Known>();
        for text in gone {
            known.forget(self.draft_of.as_deref(), &text);
        }
    }
}

/// The pastes the window's composers folded, by conversation ("" for the empty screen, whose
/// text a new conversation takes), the oldest first.
#[derive(Default)]
pub(super) struct Known {
    kept: Vec<(String, Rc<str>)>,
    bytes: usize,
}

impl Global for Known {}

impl Known {
    /// A paste folded in conversation `of`'s field (None: the empty screen).
    pub(super) fn remember(&mut self, of: Option<&str>, text: Rc<str>) {
        let of = of.unwrap_or("");
        if let Some(at) = self.kept.iter().position(|(c, t)| c == of && *t == text) {
            // Known already: it becomes the newest.
            let entry = self.kept.remove(at);
            self.kept.push(entry);
            return;
        }
        self.bytes += text.len();
        // Owned: the conversation's id outlives its field.
        self.kept.push((of.to_string(), text));
        while self.bytes > KEPT && self.kept.len() > 1 {
            let (_, gone) = self.kept.remove(0);
            self.bytes -= gone.len();
        }
    }

    /// A paste unfolded on purpose in conversation `of`'s field: no longer folded there (nor
    /// where the empty screen's text went).
    pub(super) fn forget(&mut self, of: Option<&str>, text: &str) {
        let of = of.unwrap_or("");
        let bytes = &mut self.bytes;
        self.kept.retain(|(c, t)| {
            let gone = (c == of || c.is_empty()) && **t == *text;
            if gone {
                *bytes -= t.len();
            }
            !gone
        });
    }

    /// The runs of `text` that conversation `of`'s field shows folded: each paste known for it
    /// (or for the empty screen) found whole in it, the longest first, wherever it is, apart from
    /// the others, in the text's order.
    pub(super) fn fold(&self, of: Option<&str>, text: &str) -> Vec<Fold> {
        let of = of.unwrap_or("");
        // Borrowed: a few pastes, the longest first (one held in another folds as the larger).
        let mut known: Vec<&Rc<str>> = self
            .kept
            .iter()
            .filter(|(c, _)| c == of || c.is_empty())
            .map(|(_, t)| t)
            .collect();
        known.sort_by(|a, b| (Reverse(a.len()), a).cmp(&(Reverse(b.len()), b)));
        known.dedup();
        // Each place a paste is found, apart from the others: a few per text that comes back.
        let mut found: Vec<(Range<usize>, &Rc<str>)> = Vec::new();
        for paste in known {
            for (at, _) in text.match_indices(&**paste) {
                let range = at..at + paste.len();
                let apart = found
                    .iter()
                    .all(|(f, _)| f.end <= range.start || range.end <= f.start);
                if apart {
                    found.push((range, paste));
                }
            }
        }
        found.sort_by_key(|(range, _)| range.start);
        found
            .into_iter()
            .map(|(range, paste)| Fold {
                range,
                // Allocated once per chip shown: its words.
                label: label(paste),
                // Shared: the field and the known pastes hold the same text.
                text: Rc::clone(paste),
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A long paste folds; text that comes back to a conversation's field folds the pastes known
    /// for it again, the larger first, wherever they are, and leaves the rest as it is.
    #[test]
    fn text_coming_back_folds_the_pastes_known_for_it() {
        assert!(!folds_up("one line"));
        assert!(!folds_up(&"a line\n".repeat(400)), "under 32 KiB: in line");
        assert!(folds_up(&"x".repeat(32 << 10)));
        let big: Rc<str> = "fn main() {\n    run();\n}\n".into();
        let inner: Rc<str> = "    run();\n}\n".into();
        let other: Rc<str> = "elsewhere\nnot\nhere".into();
        let mut known = Known::default();
        known.remember(Some("a"), Rc::clone(&inner));
        known.remember(Some("a"), Rc::clone(&big));
        known.remember(Some("b"), Rc::clone(&other));
        let text = format!("Look: {big} and again {big}, {other}.");
        let folds = known.fold(Some("a"), &text);
        assert_eq!(
            folds.len(),
            2,
            "both places, the larger paste, not the other's"
        );
        assert!(
            folds
                .iter()
                .all(|f| f.text == big && text[f.range.clone()] == *big)
        );
        assert!(folds[0].range.end <= folds[1].range.start);
        assert!(known.fold(Some("c"), "plain").is_empty());
        // Unfolded on purpose: no longer folded when the text comes back.
        known.forget(Some("a"), &big);
        let folds = known.fold(Some("a"), &text);
        assert!(
            folds.iter().all(|f| f.text == inner),
            "the smaller one is still known"
        );
    }

    /// The known pastes stay under their bound, the oldest going first; one known again is the
    /// newest.
    #[test]
    fn known_pastes_stay_under_their_bound() {
        let mut known = Known::default();
        let of = |c: &str, n: usize| -> Rc<str> { c.repeat(n).into() };
        let (x, y) = (of("x", 10), of("y", 10));
        known.remember(Some("a"), Rc::clone(&x));
        known.remember(Some("a"), Rc::clone(&y));
        known.remember(Some("a"), Rc::clone(&x));
        known.remember(None, of("B", KEPT - 15));
        let folds = |t: &str| known.fold(Some("a"), t).len();
        assert_eq!(folds(&x), 1, "known again, so kept");
        assert_eq!(folds(&y), 0, "the oldest went");
    }
}
