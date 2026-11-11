//! Styled text cut into lines of a given width, on word boundaries: a word is never split unless
//! it is wider than a whole line. Widths are terminal cells (wide characters count two).

use ratatui::style::Style;
use ratatui::text::{Line, Span};
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

/// Cells taken by `s` on screen.
pub fn width(s: &str) -> usize {
    UnicodeWidthStr::width(s)
}

/// `spans` cut into lines of `width` cells at most, prefixes included: `first` starts the first
/// line, `rest` each of the others. A `\n` in the text starts a new line; spaces at the start of a
/// line the text itself starts are kept (indentation), those at a cut are dropped.
pub fn wrap(
    spans: &[Span<'_>],
    width: usize,
    first: &[Span<'static>],
    rest: &[Span<'static>],
) -> Vec<Line<'static>> {
    wrap_tagged(spans.iter().map(|s| (s, None)), width, first, rest).lines
}

/// Where a tagged piece of text landed once cut into lines: its line, its first cell (prefix
/// included) and how many cells it takes there. A piece cut over several lines has a place on
/// each. Copied: a few numbers, moved by their line when lines are put together.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Place {
    pub line: usize,
    pub x: u16,
    pub w: u16,
    pub tag: u16,
}

/// A line that goes on in the next one: the text was cut there for the width, not at a new line,
/// and a space between two words was dropped at the cut (else a word wider than a line was cut).
/// Copied: a number and a flag.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cut {
    pub line: usize,
    pub space: bool,
}

/// Text cut into lines: the lines, where each tagged piece landed, the lines cut for the width.
pub struct Wrapped {
    pub lines: Vec<Line<'static>>,
    pub places: Vec<Place>,
    pub cuts: Vec<Cut>,
}

/// The same as `wrap`, each span with a tag or none (a link's number): the lines, where each
/// tagged piece landed, and where they were cut for the width.
pub fn wrap_tagged<'s, 'a: 's>(
    spans: impl IntoIterator<Item = (&'s Span<'a>, Option<u16>)>,
    width: usize,
    first: &[Span<'static>],
    rest: &[Span<'static>],
) -> Wrapped {
    let mut w = Wrapper {
        width,
        first,
        rest,
        lines: Vec::new(),
        places: Vec::new(),
        cuts: Vec::new(),
        cur: Vec::new(),
        cur_w: 0,
        word: Vec::new(),
        word_w: 0,
        space: Vec::new(),
        space_w: 0,
        fresh: true,
    };
    for (span, tag) in spans {
        w.push(&span.content, span.style, tag);
    }
    w.finish()
}

/// Plain text cut the same way, in one style.
pub fn wrap_plain(
    text: &str,
    style: Style,
    width: usize,
    first: &[Span<'static>],
    rest: &[Span<'static>],
) -> Vec<Line<'static>> {
    wrap(&[Span::styled(text.to_string(), style)], width, first, rest)
}

/// `s` cut to `max` cells, ending with "…" when cut.
pub fn truncate(s: &str, max: usize) -> String {
    if width(s) <= max {
        return s.to_string();
    }
    if max == 0 {
        return String::new();
    }
    let mut out = String::new();
    let mut w = 0;
    for g in s.graphemes(true) {
        let gw = width(g);
        if w + gw + 1 > max {
            break;
        }
        out.push_str(g);
        w += gw;
    }
    out.push('…');
    out
}

/// `s` cut to `max` cells from its start, beginning with "…" when cut: for a text whose end
/// tells it apart (a path, its file).
pub fn truncate_start(s: &str, max: usize) -> String {
    if width(s) <= max {
        return s.to_string();
    }
    if max == 0 {
        return String::new();
    }
    // The graphemes kept, from the end; then laid back in order (one short line).
    let mut kept: Vec<&str> = Vec::new();
    let mut w = 0;
    for g in s.graphemes(true).rev() {
        let gw = width(g);
        if w + gw + 1 > max {
            break;
        }
        kept.push(g);
        w += gw;
    }
    let mut out = String::from('…');
    out.extend(kept.into_iter().rev());
    out
}

/// A piece of text with its style and its tag.
type Piece = (String, Style, Option<u16>);

struct Wrapper<'p> {
    width: usize,
    first: &'p [Span<'static>],
    rest: &'p [Span<'static>],
    lines: Vec<Line<'static>>,
    /// Where the tagged pieces landed, and the lines cut for the width.
    places: Vec<Place>,
    cuts: Vec<Cut>,
    /// The line being filled, without its prefix: each span with its tag.
    cur: Vec<(Span<'static>, Option<u16>)>,
    cur_w: usize,
    /// The word being read (it may change style midway: "**bold**,"), and the spaces before it.
    word: Vec<Piece>,
    word_w: usize,
    space: Vec<Piece>,
    space_w: usize,
    /// Nothing placed since the text started a line: its spaces are indentation.
    fresh: bool,
}

impl Wrapper<'_> {
    fn prefix(&self) -> &[Span<'static>] {
        if self.lines.is_empty() {
            self.first
        } else {
            self.rest
        }
    }

    fn room(&self) -> usize {
        let p: usize = self.prefix().iter().map(|s| width(&s.content)).sum();
        self.width.saturating_sub(p).max(1)
    }

    fn push(&mut self, text: &str, style: Style, tag: Option<u16>) {
        for g in text.graphemes(true) {
            match g {
                "\n" | "\r\n" => {
                    self.place_word();
                    self.space.clear();
                    self.space_w = 0;
                    self.end_line();
                    self.fresh = true;
                }
                "\r" => {}
                " " | "\t" => {
                    self.place_word();
                    let s = if g == "\t" { "    " } else { " " };
                    if self.fresh {
                        if self.cur_w + s.len() <= self.room() {
                            add(&mut self.cur, s, style, tag);
                            self.cur_w += s.len();
                        }
                    } else {
                        add_pair(&mut self.space, s, style, tag);
                        self.space_w += s.len();
                    }
                }
                _ => {
                    add_pair(&mut self.word, g, style, tag);
                    self.word_w += width(g);
                }
            }
        }
    }

    fn place_word(&mut self) {
        if self.word.is_empty() {
            return;
        }
        let word = std::mem::take(&mut self.word);
        let word_w = std::mem::replace(&mut self.word_w, 0);
        let space = std::mem::take(&mut self.space);
        let space_w = std::mem::replace(&mut self.space_w, 0);
        self.fresh = false;
        if self.cur_w + space_w + word_w <= self.room() {
            for (s, st, tag) in space {
                add(&mut self.cur, &s, st, tag);
            }
            self.cur_w += space_w;
            self.put(word, word_w);
            return;
        }
        if self.cur_w > 0 {
            self.cut(space_w > 0);
        }
        if word_w <= self.room() {
            self.put(word, word_w);
            return;
        }
        // Wider than a line: cut where the line ends.
        for (s, st, tag) in word {
            for g in s.graphemes(true) {
                let gw = width(g);
                if self.cur_w + gw > self.room() && self.cur_w > 0 {
                    self.cut(false);
                }
                add(&mut self.cur, g, st, tag);
                self.cur_w += gw;
            }
        }
    }

    fn put(&mut self, word: Vec<Piece>, w: usize) {
        for (s, st, tag) in word {
            add(&mut self.cur, &s, st, tag);
        }
        self.cur_w += w;
    }

    /// Ends the line for the width: it goes on in the next one.
    fn cut(&mut self, space: bool) {
        self.cuts.push(Cut {
            line: self.lines.len(),
            space,
        });
        self.end_line();
    }

    fn end_line(&mut self) {
        let mut x: usize = self.prefix().iter().map(|s| width(&s.content)).sum();
        // Allocated: the line's spans, its prefix copied in front (a line kept for the frames).
        let mut spans: Vec<Span<'static>> = self.prefix().to_vec();
        for (span, tag) in self.cur.drain(..) {
            let w = width(&span.content);
            if let Some(tag) = tag
                && w > 0
            {
                self.places.push(Place {
                    line: self.lines.len(),
                    x: u16::try_from(x).unwrap_or(u16::MAX),
                    w: u16::try_from(w).unwrap_or(u16::MAX),
                    tag,
                });
            }
            x += w;
            spans.push(span);
        }
        self.lines.push(Line::from(spans));
        self.cur_w = 0;
    }

    fn finish(mut self) -> Wrapped {
        self.place_word();
        if self.cur_w > 0 || self.lines.is_empty() {
            self.end_line();
        }
        Wrapped {
            lines: self.lines,
            places: self.places,
            cuts: self.cuts,
        }
    }
}

/// Appends `s` to the last span if it has the same style and tag, else as a new span.
fn add(spans: &mut Vec<(Span<'static>, Option<u16>)>, s: &str, style: Style, tag: Option<u16>) {
    if let Some((last, t)) = spans.last_mut()
        && last.style == style
        && *t == tag
    {
        last.content.to_mut().push_str(s);
        return;
    }
    // Allocated: the span owns its text, kept with its line.
    spans.push((Span::styled(s.to_string(), style), tag));
}

fn add_pair(pairs: &mut Vec<Piece>, s: &str, style: Style, tag: Option<u16>) {
    if let Some((text, st, t)) = pairs.last_mut()
        && *st == style
        && *t == tag
    {
        text.push_str(s);
        return;
    }
    // Allocated: a piece of the word being read, placed on a line once the word ends.
    pairs.push((s.to_string(), style, tag));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(lines: &[Line<'_>]) -> Vec<String> {
        lines
            .iter()
            .map(|l| l.spans.iter().map(|s| s.content.as_ref()).collect())
            .collect()
    }

    #[test]
    fn cuts_on_words_and_keeps_styles_together() {
        let bold = Style::new().add_modifier(ratatui::style::Modifier::BOLD);
        let spans = [
            Span::raw("one two "),
            Span::styled("three", bold),
            Span::raw(", four five"),
        ];
        let lines = wrap(&spans, 10, &[], &[]);
        assert_eq!(text(&lines), vec!["one two", "three,", "four five"]);
        // "three" stays bold, the comma plain, on the same line.
        assert_eq!(lines[1].spans.len(), 2);
    }

    #[test]
    fn prefixes_count_in_the_width() {
        let lines = wrap_plain(
            "aaa bbb ccc",
            Style::new(),
            6,
            &[Span::raw("› ")],
            &[Span::raw("  ")],
        );
        assert_eq!(text(&lines), vec!["› aaa", "  bbb", "  ccc"]);
    }

    #[test]
    fn long_words_newlines_and_indentation() {
        let lines = wrap_plain("abcdefghij\n  x\n\ny", Style::new(), 4, &[], &[]);
        assert_eq!(text(&lines), vec!["abcd", "efgh", "ij", "  x", "", "y"]);
        assert_eq!(text(&wrap_plain("", Style::new(), 4, &[], &[])), vec![""]);
    }

    #[test]
    fn wide_characters_count_two() {
        let lines = wrap_plain("日本語 テキスト", Style::new(), 8, &[], &[]);
        assert_eq!(text(&lines), vec!["日本語", "テキスト"]);
        assert_eq!(truncate("conversation", 6), "conve…");
        assert_eq!(truncate("court", 6), "court");
        assert_eq!(truncate_start("src/日本.rs", 8), "…日本.rs");
        assert_eq!(truncate_start("src/日本.rs", 7), "…本.rs");
        assert_eq!(truncate_start("a.rs", 4), "a.rs");
    }

    /// A tagged piece cut over lines has a place on each, past the prefix; a space at the cut
    /// is no part of it.
    #[test]
    fn a_tagged_piece_has_a_place_on_each_line() {
        let spans = [Span::raw("see "), Span::raw("abcdefghij"), Span::raw(" ok")];
        let tags = [None, Some(3), None];
        let Wrapped {
            lines,
            places,
            cuts,
        } = wrap_tagged(
            spans.iter().zip(tags),
            8,
            &[Span::raw("> ")],
            &[Span::raw("  ")],
        );
        assert_eq!(text(&lines), vec!["> see", "  abcdef", "  ghij", "  ok"]);
        let at = |line, x, w| Place { line, x, w, tag: 3 };
        assert_eq!(places, vec![at(1, 2, 6), at(2, 2, 4)]);
        // Each line but the last goes on in the next: after a space dropped, then inside a word.
        let cut = |line, space| Cut { line, space };
        assert_eq!(cuts, vec![cut(0, true), cut(1, false), cut(2, true)]);
    }
}
