//! A line of text cut with an ellipsis when it does not fit, in the parent's text style.
//!
//! GPUI's own ellipsis (`text_ellipsis`, `truncate`) keeps the text runs it cut for one width
//! and lays out the next, wider measure of the same frame with them: a run that then ends in
//! the middle of a character (`…`, `é`) makes the text system panic. This element measures the
//! whole line once, and cuts it only at paint, at its final width, from the glyphs it already
//! shaped, with runs made for the cut text alone.
//!
//! Its parent is a flex container (`.flex()`), never a plain block, when that parent sits in a
//! row: a row measures each of its items at their least width, and a block item measured so
//! lays its children out for good at that width, where a line has none (its least width is 0,
//! so that it can be cut). The layout's cache can then keep that write, and the line draws as
//! "…" alone. A flex item measures without laying out. The same holds for a `Button`, whose
//! label is a line.

use std::ops::Range;

use gpui::{
    App, AvailableSpace, Bounds, Element, ElementId, GlobalElementId, HighlightStyle,
    InspectorElementId, IntoElement, LayoutId, Pixels, ShapedLine, SharedString, Style, TextRun,
    TextStyle, Window, px, size,
};

const ELLIPSIS: &str = "…";

/// A line of text, cut with "…" to the width it is given; it never takes more than its text.
pub struct OneLine {
    text: SharedString,
    /// Parts of the text drawn otherwise (words found), in order, apart.
    highlights: Vec<(Range<usize>, HighlightStyle)>,
    fixed: bool,
    /// Cut at its start, the end kept (`keep_end`).
    end: bool,
}

impl OneLine {
    pub fn new(text: impl Into<SharedString>) -> OneLine {
        let text: SharedString = text.into();
        // One line: a line break (a server's error body, a hook's `\r`) reads as a space; only
        // such a text is copied (the same length: the highlights still fall on it).
        let text = if text.contains(['\n', '\r']) {
            SharedString::from(text.replace(['\n', '\r'], " "))
        } else {
            text
        };
        // Empty: no allocation for the lines without highlights.
        let highlights = Vec::new();
        OneLine {
            text,
            highlights,
            fixed: false,
            end: false,
        }
    }

    /// Cut at its start, "…" first: for a text whose end tells it apart (a path, its file).
    pub fn keep_end(mut self) -> OneLine {
        self.end = true;
        self
    }

    /// Parts of the text drawn in their own style, given in order and apart (byte ranges).
    pub fn highlights(
        mut self,
        highlights: impl IntoIterator<Item = (Range<usize>, HighlightStyle)>,
    ) -> OneLine {
        // Kept for the element's life: it shapes the line, then cuts it, after this returns.
        self.highlights = highlights.into_iter().collect();
        self
    }

    /// Never shrinks in a row: the others give way first.
    pub fn fixed(mut self) -> OneLine {
        self.fixed = true;
        self
    }
}

/// The line as wide as its text, and how tall a line is.
pub struct Measured {
    full: ShapedLine,
    line_height: Pixels,
}

/// The line to paint: its text whole, or cut to the bytes `kept` (with "…" before or after
/// them); and the style it was shaped and cut in (a hover's colour is known only at paint, and
/// only the colour is taken then).
pub struct Painted {
    line: ShapedLine,
    kept: Option<Range<usize>>,
    style: TextStyle,
}

fn font_size(style: &TextStyle, window: &Window) -> Pixels {
    style.font_size.to_pixels(window.rem_size())
}

/// `at`, or the start of the character it falls in.
fn floor(text: &str, at: usize) -> usize {
    let mut at = at.min(text.len());
    while !text.is_char_boundary(at) {
        at -= 1;
    }
    at
}

/// `at`, or the start of the character after the one it falls in.
fn ceil(text: &str, at: usize) -> usize {
    let mut at = at.min(text.len());
    while !text.is_char_boundary(at) {
        at += 1;
    }
    at
}

/// The runs over the bytes `kept` of `text` (character boundaries), in `style`, with the
/// highlights over their parts (cut to `kept` and to whole characters), and nothing outside.
fn runs(
    text: &str,
    kept: Range<usize>,
    style: &TextStyle,
    highlights: &[(Range<usize>, HighlightStyle)],
) -> Vec<TextRun> {
    // The text system takes a list; at most one run before each highlight, and one after.
    let mut runs = Vec::with_capacity(2 * highlights.len() + 1);
    let mut at = kept.start;
    for (range, highlight) in highlights {
        let start = floor(text, range.start.clamp(kept.start, kept.end)).max(at);
        let end = floor(text, range.end.min(kept.end));
        if end <= start {
            continue;
        }
        if start > at {
            runs.push(style.to_run(start - at));
        }
        // The highlight's style is the line's with its changes: a style of its own, for this run.
        runs.push(style.clone().highlight(*highlight).to_run(end - start));
        at = end;
    }
    if kept.end > at {
        runs.push(style.to_run(kept.end - at));
    }
    runs
}

/// The runs of a line cut to `kept`, the ellipsis before it (`end`) or after it.
fn cut_runs(
    text: &str,
    kept: Range<usize>,
    end: bool,
    style: &TextStyle,
    highlights: &[(Range<usize>, HighlightStyle)],
) -> Vec<TextRun> {
    let mut out = Vec::with_capacity(2 * highlights.len() + 2);
    if end {
        out.push(style.to_run(ELLIPSIS.len()));
    }
    out.extend(runs(text, kept, style, highlights));
    if !end {
        out.push(style.to_run(ELLIPSIS.len()));
    }
    out
}

/// The text a line holds, its parts drawn otherwise, and whether it is cut at its start.
struct Cut<'a> {
    text: &'a str,
    highlights: &'a [(Range<usize>, HighlightStyle)],
    end: bool,
}

/// What a line `width` wide paints: `None` when its whole text fits (`whole` wide; a pixel of
/// rounding is no reason to cut); otherwise its text up to the glyph that would cross into the
/// ellipsis' room, then "…", with the runs that text is shaped with, made for it alone.
/// `glyphs`: where each glyph of the whole line starts (its byte in `text`, its x), in order.
fn fit(
    line: Cut<'_>,
    whole: Pixels,
    mut glyphs: impl Iterator<Item = (usize, Pixels)>,
    width: Pixels,
    ellipsis: impl FnOnce() -> Pixels,
    style: &TextStyle,
) -> Option<(SharedString, Vec<TextRun>, Range<usize>)> {
    let Cut {
        text,
        highlights,
        end,
    } = line;
    if whole <= width + px(1.) {
        return None;
    }
    let room = width - ellipsis();
    // No room even for the ellipsis: nothing is painted (a folder beside a long name).
    if room < px(0.) {
        return Some((SharedString::default(), Vec::new(), 0..0));
    }
    // A glyph starts on a character; kept on one whatever the glyphs say. A space next to the
    // ellipsis only widens the gap.
    let kept = if end {
        // Kept from the first glyph that starts far enough from the end for the rest to fit.
        let from = glyphs
            .find(|&(_, x)| x >= whole - room)
            .map_or(text.len(), |(index, _)| index);
        let kept = &text[ceil(text, from)..];
        let kept = kept.trim_start();
        text.len() - kept.len()..text.len()
    } else {
        // The glyph that starts past the room's end, or reaches into it, is the first one left
        // out.
        let mut to = 0;
        for (index, x) in glyphs {
            if x > room {
                break;
            }
            to = index;
        }
        0..text[..floor(text, to)].trim_end().len()
    };
    // The painted text is new: the kept part and the ellipsis, built once per paint of a line
    // too wide (a borrowed slice cannot carry the ellipsis).
    let mut cut = String::with_capacity(kept.len() + ELLIPSIS.len());
    if end {
        cut.push_str(ELLIPSIS);
    }
    // A range is two numbers, copied (`Range` is not `Copy`).
    cut.push_str(&text[kept.clone()]);
    if !end {
        cut.push_str(ELLIPSIS);
    }
    let runs = cut_runs(text, kept.clone(), end, style, highlights);
    Some((SharedString::from(cut), runs, kept))
}

impl IntoElement for OneLine {
    type Element = Self;

    fn into_element(self) -> Self {
        self
    }
}

impl Element for OneLine {
    type RequestLayoutState = Measured;
    type PrepaintState = Painted;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        _cx: &mut App,
    ) -> (LayoutId, Measured) {
        let style = window.text_style();
        let font_size = font_size(&style, window);
        let line_height = style.line_height_in_pixels(window.rem_size());
        let runs = runs(&self.text, 0..self.text.len(), &style, &self.highlights);
        // A share of the text (a shared string), which the shaped line keeps.
        let full = window
            .text_system()
            .shape_line(self.text.clone(), font_size, &runs, None);
        // Whole pixels up: the layout rounds sizes, and a line rounded down would be cut.
        let natural = full.width.ceil();
        let fixed = self.fixed;
        let mut layout = Style::default();
        // It may shrink to nothing in a row, unless fixed; its text is cut at paint.
        layout.min_size.width = px(0.).into();
        layout.flex_shrink = if self.fixed { 0. } else { 1. };
        // As wide as its text; asked how narrow it can be, nothing, unless fixed: a row or a
        // column shrinks it, and its text is cut. Nothing is cut here: a measure only sizes.
        let id = window.request_measured_layout(layout, move |known, available, _, _| {
            let width = match (known.width, available.width) {
                (Some(w), _) => w,
                (None, AvailableSpace::MinContent) if !fixed => px(0.),
                _ => natural,
            };
            size(width, line_height)
        });
        (id, Measured { full, line_height })
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        measured: &mut Measured,
        window: &mut Window,
        _cx: &mut App,
    ) -> Painted {
        let style = window.text_style();
        let font_size = font_size(&style, window);
        let full = &measured.full;
        let glyphs = full
            .runs
            .iter()
            .flat_map(|run| run.glyphs.iter().map(|g| (g.index, g.position.x)));
        // "…" in the line's style, shaped only for a line that is cut (the frame's line cache
        // keeps it for the next row).
        let ellipsis = || {
            window
                .text_system()
                .shape_line(
                    SharedString::new_static(ELLIPSIS),
                    font_size,
                    &[style.to_run(ELLIPSIS.len())],
                    None,
                )
                .width
        };
        let width = bounds.size.width;
        let line = Cut {
            text: &self.text,
            highlights: &self.highlights,
            end: self.end,
        };
        let painted = match fit(line, full.width, glyphs, width, ellipsis, &style) {
            Some((cut, runs, kept)) => {
                // Nothing to paint: an empty line, not shaped.
                let line = if cut.is_empty() {
                    ShapedLine::default()
                } else {
                    window.text_system().shape_line(cut, font_size, &runs, None)
                };
                (line, Some(kept))
            }
            // The line measured is painted as is: taken, not copied (nothing else reads it).
            None => (std::mem::take(&mut measured.full), None),
        };
        // The style moves in: it was made for this frame.
        Painted {
            line: painted.0,
            kept: painted.1,
            style,
        }
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        measured: &mut Measured,
        painted: &mut Painted,
        window: &mut Window,
        cx: &mut App,
    ) {
        // Hovered, the text takes its colour only now: its runs are made again in it (the same
        // glyphs: the line cache does not key on colour), with fresh runs as ever.
        let color = window.text_style().color;
        if color != painted.style.color && !painted.line.text.is_empty() {
            painted.style.color = color;
            let style = &painted.style;
            let font_size = font_size(style, window);
            let runs = match &painted.kept {
                // A range is two numbers, copied (`Range` is not `Copy`).
                Some(kept) => cut_runs(&self.text, kept.clone(), self.end, style, &self.highlights),
                None => runs(&self.text, 0..self.text.len(), style, &self.highlights),
            };
            // A share of the text already painted.
            let text = painted.line.text.clone();
            painted.line = window
                .text_system()
                .shape_line(text, font_size, &runs, None);
        }
        // A glyph the system cannot draw leaves its place empty; nothing else to do. Left-aligned
        // only: `text_align` is not read.
        let (origin, height) = (bounds.origin, measured.line_height);
        let _ = painted.line.paint_background(origin, height, window, cx);
        let _ = painted.line.paint(origin, height, window, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::FontWeight;

    const GLYPH: f32 = 8.;

    /// Where each glyph of `text` starts, every character a glyph `GLYPH` wide; a character of
    /// several bytes said to start one byte in, as a text system's cluster may.
    fn glyphs(text: &str) -> impl Iterator<Item = (usize, Pixels)> + '_ {
        text.char_indices().enumerate().map(|(n, (index, c))| {
            let index = if c.len_utf8() > 1 { index + 1 } else { index };
            (index, px(GLYPH * n as f32))
        })
    }

    /// A cut falling on "…" or an accent is what crashed the text system (runs that ended
    /// inside a character). At every width, the line paints whole characters, within its room,
    /// in runs that each end on a character of the very text they are shaped with, and a word
    /// found keeps its own run up to the cut.
    #[test]
    fn a_label_cut_on_an_ellipsis_or_an_accent_paints_whole_characters_at_any_width() {
        let style = TextStyle::default();
        let ellipsis = px(GLYPH);
        let bold = HighlightStyle {
            font_weight: Some(FontWeight::BOLD),
            ..HighlightStyle::default()
        };
        // A word found that the cut can split: "Clé…" in the second, "é…é" in the last; in the
        // third, a range that ends inside "é".
        type Highlights = Vec<(Range<usize>, HighlightStyle)>;
        let labels: [(&str, Highlights); 4] = [
            ("Connecting…", vec![]),
            ("Connexion à Clé… prête", vec![(13..20, bold)]),
            ("Réglages élémentaires", vec![(0..9, bold), (10..14, bold)]),
            ("…é…é", vec![(3..10, bold)]),
        ];
        // Cut at the end, then at the start (a path keeps its file).
        for ((label, highlights), end) in labels.iter().flat_map(|l| [(l, false), (l, true)]) {
            let chars = label.chars().count();
            let whole = px(GLYPH * chars as f32);
            let widest = (GLYPH as usize) * (chars + 2);
            for width in (0..=widest).map(|w| px(w as f32)) {
                let glyphs = glyphs(label);
                let line = Cut {
                    text: label,
                    highlights,
                    end,
                };
                let painted = fit(line, whole, glyphs, width, || ellipsis, &style);
                let Some((cut, runs, range)) = painted else {
                    assert!(whole <= width + px(1.), "{label} at {width:?} is cut");
                    continue;
                };
                assert!(whole > width + px(1.), "{label} at {width:?} fits whole");
                if cut.is_empty() {
                    assert!(width < ellipsis, "{label} at {width:?} paints nothing");
                    continue;
                }
                let kept = if end {
                    cut.strip_prefix(ELLIPSIS)
                } else {
                    cut.strip_suffix(ELLIPSIS)
                }
                .expect("a cut line has its ellipsis");
                assert_eq!(&label[range.clone()], kept, "{cut}");
                if end {
                    assert!(label.ends_with(kept), "{cut} is not the end of {label}");
                } else {
                    assert!(label.starts_with(kept), "{cut} is not the start of {label}");
                }
                let painted = px(GLYPH * kept.chars().count() as f32) + ellipsis;
                assert!(
                    kept.is_empty() || painted <= width,
                    "{cut} overflows {width:?}"
                );
                // Where the kept text starts in the cut line, and in the label.
                let shift = if end { ELLIPSIS.len() } else { 0 };
                let mut at = 0;
                for run in &runs {
                    let start = at;
                    at += run.len;
                    assert!(
                        cut.is_char_boundary(at),
                        "a run of {cut} ends inside a character"
                    );
                    // "Clé" in the second label: bold from its first byte kept to the cut or
                    // its end.
                    let from = (start + range.start).saturating_sub(shift);
                    let hit = 13.max(range.start);
                    if label.starts_with("Connexion")
                        && from == hit
                        && start >= shift
                        && hit < 20.min(range.end)
                    {
                        assert_eq!(run.font.weight, FontWeight::BOLD, "{cut}");
                        assert_eq!(at + range.start - shift, range.end.min(20), "{cut}");
                    }
                }
                assert_eq!(at, cut.len(), "the runs of {cut} do not cover it");
            }
        }
    }
}
