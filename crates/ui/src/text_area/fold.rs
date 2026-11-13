//! The field's pieces (`buffer::pieces`): runs of its text that stand for a longer one, drawn
//! as a chip and acting as one character. The owner puts one in (`insert_piece`), reads the text
//! they stand for (`full_text`), loads a text with runs of it folded (`set_text_folded`), and
//! hears which pastes the user unfolded (`take_unfolded`). The user unfolds one in place by a
//! click on it, Enter while it is selected, the field's menu, or whatever the owner offers
//! (`unfold_here`); copying or cutting gives the text it stands for.

use std::borrow::Cow;
use std::ops::Range;
use std::rc::Rc;

use gpui::{Bounds, Context, Pixels, Point, TextRun, Window};

use crate::theme::space;

use super::TextArea;
use super::buffer::{Fold, Piece};
use super::keymap::UnfoldPiece;
use super::layout::TextLayout;
use super::styles::Paint;

impl TextArea {
    /// The field's text with every piece unfolded: what it holds for everything but its display
    /// (borrowed when it holds no piece).
    pub fn full_text(&self) -> Cow<'_, str> {
        self.buffer.full_text()
    }

    /// When the user's deletions just left the field blank: the text they began on, each piece
    /// unfolded, taken (once). None otherwise, and after an undo that emptied it.
    pub fn take_emptied(&mut self) -> Option<String> {
        self.buffer.take_emptied()
    }

    /// The field's text up to byte `at` of what it shows, each piece unfolded.
    pub fn full_before(&self, at: usize) -> Cow<'_, str> {
        self.buffer.full_of(0..at)
    }

    /// The field's pieces, in its order.
    pub fn pieces(&self) -> &[Piece] {
        self.buffer.pieces()
    }

    /// Puts `label` over the selection as a piece standing for `text`, as a paste would (its
    /// own undo step).
    pub fn insert_piece(&mut self, label: &str, text: Rc<str>, cx: &mut Context<Self>) {
        if label.is_empty() {
            return;
        }
        self.buffer.insert_piece(label, text);
        self.edited(cx);
    }

    /// Replaces the text with `full`, each of `folds` folded into its piece, as `set_text` does
    /// (caret at the end, history cleared, nothing emitted). A fold that does not stand for its
    /// place stays unfolded: nothing of `full` is ever lost.
    pub fn set_text_folded(&mut self, full: &str, folds: Vec<Fold>, cx: &mut Context<Self>) {
        self.set_text(String::new(), cx);
        self.buffer.set_text_folded(full, folds);
    }

    /// The pastes the user unfolded since the last call (the owner forgets them: unfolded on
    /// purpose, they stay so when the text comes back).
    pub fn take_unfolded(&mut self) -> Vec<Rc<str>> {
        std::mem::take(&mut self.unfolded)
    }

    /// Unfolds piece `ix` in place, the caret kept where it was in the text around it (the same
    /// text pasted again).
    pub fn unfold_piece(&mut self, ix: usize, cx: &mut Context<Self>) {
        let pieces = self.buffer.pieces().len();
        if ix < pieces {
            self.note_unfolded(&[ix]);
        }
        if self.buffer.unfold(ix).is_some() {
            self.edited(cx);
        }
    }

    /// Keeps what pieces `ixs` stand for, as unfolded by the user.
    fn note_unfolded(&mut self, ixs: &[usize]) {
        let pieces = self.buffer.pieces();
        // Shared: the owner reads them once, the field has let them go.
        let texts = ixs
            .iter()
            .filter_map(|&ix| pieces.get(ix))
            .map(|p| Rc::clone(&p.text));
        self.unfolded.extend(texts);
    }

    /// Unfolds what an unfold asked here acts on: the pieces the selection takes, else the one
    /// beside the caret, else every one; the caret at the start of the first, where its text
    /// begins. False: the field holds none.
    pub fn unfold_here(&mut self, cx: &mut Context<Self>) -> bool {
        let ixs = self.buffer.pieces_to_unfold();
        self.unfold_to_start(&ixs, cx)
    }

    fn unfold_to_start(&mut self, ixs: &[usize], cx: &mut Context<Self>) -> bool {
        // Noted before the pieces go, kept only if they did.
        let before = self.unfolded.len();
        self.note_unfolded(ixs);
        let Some(range) = self.buffer.unfold_all(ixs) else {
            self.unfolded.truncate(before);
            return false;
        };
        self.buffer.move_to(range.start);
        self.edited(cx);
        true
    }

    /// Enter while exactly one piece is selected: it unfolds (the piece's own Enter, as a chip
    /// opens with it). True: it did.
    pub(super) fn unfold_selected(&mut self, cx: &mut Context<Self>) -> bool {
        let selection = self.buffer.selection();
        let Some(ix) = self
            .buffer
            .pieces()
            .iter()
            .position(|p| p.range == selection)
        else {
            return false;
        };
        self.unfold_to_start(&[ix], cx)
    }

    /// The piece whose chip is at `point` (content space): its rows, less the gap kept on each
    /// side for the caret (`chip_rects`).
    pub(super) fn piece_at(&self, point: Point<Pixels>, layout: &TextLayout) -> Option<usize> {
        self.buffer.pieces().iter().position(|p| {
            chip_rects(layout, p)
                .iter()
                .any(|rect| rect.contains(&point))
        })
    }

    /// A click at `point` (content space) on a piece: it unfolds. True: it did.
    pub(super) fn unfold_clicked(
        &mut self,
        point: Point<Pixels>,
        layout: &TextLayout,
        cx: &mut Context<Self>,
    ) -> bool {
        match self.piece_at(point, layout) {
            Some(ix) => self.unfold_to_start(&[ix], cx),
            None => false,
        }
    }

    pub(super) fn unfold_action(
        &mut self,
        _: &UnfoldPiece,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.unfold_here(cx);
    }
}

/// A piece's chip, row by row (content space, each row's full height): its label's bounds less
/// a gap on each side, where a click places the caret beside it and what is typed there keeps
/// apart from it. A few per piece.
pub(super) fn chip_rects(layout: &TextLayout, piece: &Piece) -> Vec<Bounds<Pixels>> {
    // Copied: a range, two offsets.
    let mut rects = layout.selection_bounds(piece.range.clone());
    for rect in &mut rects {
        let inset = CHIP_GAP.min(rect.size.width / 4.);
        rect.origin.x += inset;
        rect.size.width -= inset * 2.;
    }
    rects
}

/// The gap kept on each side of a chip, inside its label's padding (`label` puts an en space at
/// each end).
const CHIP_GAP: Pixels = space::S1;

/// The runs of a field's text of `len` bytes: the input method's composition underlined, the
/// pieces in their own color, its Markdown drawn (`paints`, in order and apart).
/// `run(len, underlined, piece, paint)` makes each.
pub(super) fn runs(
    len: usize,
    marked: Option<Range<usize>>,
    pieces: &[Piece],
    paints: &[(Range<usize>, Paint)],
    run: impl Fn(usize, bool, bool, Paint) -> TextRun,
) -> Vec<TextRun> {
    if marked.is_none() && pieces.is_empty() && paints.is_empty() {
        // One run, the whole text: what every field but a folded paste's needs.
        return vec![run(len, false, false, Paint::default())];
    }
    // The edges where a run changes, a few per mark.
    let mut edges: Vec<usize> = vec![0, len];
    edges.extend(marked.iter().flat_map(|m| [m.start, m.end]));
    edges.extend(pieces.iter().flat_map(|p| [p.range.start, p.range.end]));
    edges.extend(paints.iter().flat_map(|(r, _)| [r.start, r.end]));
    edges.retain(|&e| e <= len);
    edges.sort_unstable();
    edges.dedup();
    // The paints are walked once, in step with the edges.
    let mut next = 0;
    edges
        .windows(2)
        .map(|w| {
            let (a, b) = (w[0], w[1]);
            let underlined = marked.as_ref().is_some_and(|m| m.start <= a && b <= m.end);
            let piece = pieces
                .iter()
                .any(|p| p.range.start <= a && b <= p.range.end);
            while next < paints.len() && paints[next].0.end <= a {
                next += 1;
            }
            let paint = paints
                .get(next)
                .filter(|(r, _)| r.start <= a && b <= r.end)
                .map_or(Paint::default(), |(_, p)| *p);
            run(b - a, underlined, piece, paint)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Runs change where a piece, a composition or a paint starts and ends, and cover the text
    /// once.
    #[test]
    fn runs_follow_the_pieces_the_composition_and_the_paints() {
        let font = gpui::font("x");
        let make = |len, underline: bool, piece: bool, paint: Paint| TextRun {
            len,
            font: gpui::Font {
                weight: if paint.bold {
                    gpui::FontWeight::BOLD
                } else {
                    gpui::FontWeight::NORMAL
                },
                ..font.clone()
            },
            color: if piece { gpui::black() } else { gpui::white() },
            background_color: None,
            underline: underline.then(Default::default),
            strikethrough: None,
        };
        let pieces = [Piece {
            range: 2..5,
            text: "abc".into(),
        }];
        let got: Vec<(usize, bool, bool)> = runs(9, Some(6..8), &pieces, &[], make)
            .iter()
            .map(|r| (r.len, r.underline.is_some(), r.color == gpui::black()))
            .collect();
        assert_eq!(
            got,
            vec![
                (2, false, false),
                (3, false, true),
                (1, false, false),
                (2, true, false),
                (1, false, false)
            ]
        );
        assert_eq!(runs(4, None, &[], &[], make).len(), 1);
        let bold = Paint {
            bold: true,
            ..Paint::default()
        };
        let got: Vec<(usize, bool)> = runs(9, None, &pieces, &[(1..3, bold), (6..8, bold)], make)
            .iter()
            .map(|r| (r.len, r.font.weight == gpui::FontWeight::BOLD))
            .collect();
        assert_eq!(
            got,
            vec![
                (1, false),
                (1, true),
                (1, true),
                (2, false),
                (1, false),
                (2, true),
                (1, false)
            ]
        );
    }
}
