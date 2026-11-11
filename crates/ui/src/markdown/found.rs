//! The words a search found in a reply: their runs on the theme's mark, and where the first one
//! is painted, so a search lands on the word and not only on its message.

use gpui::{AnyElement, Hsla, IntoElement, ParentElement, Styled, TextRun, canvas, div};

use super::Found;

/// The runs with `marks` (sorted byte ranges of the text) on `bg`: a run that a mark covers in
/// part is cut where the mark begins and ends, so only the words found get the background.
pub(super) fn mark_runs(
    runs: Vec<TextRun>,
    marks: &[std::ops::Range<usize>],
    bg: Hsla,
) -> Vec<TextRun> {
    if marks.is_empty() {
        return runs;
    }
    let mut out = Vec::with_capacity(runs.len() + marks.len() * 2);
    let mut at = 0;
    for run in runs {
        let (start, end) = (at, at + run.len);
        at = end;
        // The points inside this run where marking starts or stops.
        let mut cuts: Vec<usize> = marks
            .iter()
            .flat_map(|m| [m.start, m.end])
            .filter(|&k| k > start && k < end)
            .collect();
        cuts.sort_unstable();
        cuts.dedup();
        let mut from = start;
        for to in cuts.into_iter().chain(std::iter::once(end)) {
            let marked = marks.iter().any(|m| m.start <= from && to <= m.end);
            // A run per piece, each with its own length and background: the style is copied.
            let mut piece = run.clone();
            piece.len = to - from;
            if marked {
                piece.background_color = Some(bg);
            }
            out.push(piece);
            from = to;
        }
    }
    out
}

/// A code block's highlights (sorted, apart, as `tint::styles` gives them) with `marks` on `bg`
/// where nothing else colors the background (the selection keeps its own): each highlight is cut
/// where a mark begins and ends, and the marked stretches with no highlight get one.
pub(super) fn mark_highlights(
    highlights: impl Iterator<Item = (std::ops::Range<usize>, gpui::HighlightStyle)>,
    marks: &[std::ops::Range<usize>],
    bg: Hsla,
) -> Vec<(std::ops::Range<usize>, gpui::HighlightStyle)> {
    // Collected: the stretches are walked with the marks (built only while a search shows).
    let styled: Vec<_> = highlights.collect();
    if marks.is_empty() {
        return styled;
    }
    // Every point where a style or a mark begins or ends, in order.
    let mut points: Vec<usize> = styled
        .iter()
        .flat_map(|(r, _)| [r.start, r.end])
        .chain(marks.iter().flat_map(|m| [m.start, m.end]))
        .collect();
    points.sort_unstable();
    points.dedup();
    let mut out = Vec::with_capacity(points.len());
    // The highlight and the mark that may hold the stretch, walked once with it.
    let (mut h, mut m) = (0, 0);
    for pair in points.windows(2) {
        let (from, to) = (pair[0], pair[1]);
        while h < styled.len() && styled[h].0.end <= from {
            h += 1;
        }
        while m < marks.len() && marks[m].end <= from {
            m += 1;
        }
        let style = styled
            .get(h)
            .filter(|(r, _)| r.start <= from && to <= r.end)
            .map(|(_, s)| *s);
        let marked = marks.get(m).is_some_and(|k| k.start <= from && to <= k.end);
        let style = match (style, marked) {
            (Some(s), true) if s.background_color.is_none() => Some(gpui::HighlightStyle {
                background_color: Some(bg),
                ..s
            }),
            (None, true) => Some(gpui::HighlightStyle {
                background_color: Some(bg),
                ..Default::default()
            }),
            (style, _) => style,
        };
        if let Some(style) = style {
            out.push((from..to, style));
        }
    }
    out
}

/// `text`, measured where it is painted for `found`: its bounds, and how far into it the first
/// word found starts (`at` of its `len` bytes, a share of its height).
pub(super) fn landing(found: Found, text: AnyElement, at: usize, len: usize) -> AnyElement {
    let share = at as f32 / len.max(1) as f32;
    div()
        .relative()
        .child(text)
        .child(
            canvas(
                move |bounds, _, _| found.set(Some((bounds, share))),
                |_, _, _, _| {},
            )
            .absolute()
            .top_0()
            .left_0()
            .size_full(),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(len: usize) -> TextRun {
        TextRun {
            len,
            font: gpui::font("x"),
            color: gpui::black(),
            background_color: None,
            underline: None,
            strikethrough: None,
        }
    }

    /// Only the words found get the background, across the runs they fall in.
    #[test]
    fn marks_cut_runs_at_the_words_found() {
        let bg = gpui::white();
        // "hello world again": two runs, "hello wor" and "ld again"; marks on "world", "again".
        let out = mark_runs(vec![run(9), run(8)], &[6..11, 12..17], bg);
        let spans: Vec<(usize, bool)> = out
            .iter()
            .map(|r| (r.len, r.background_color.is_some()))
            .collect();
        assert_eq!(
            spans,
            vec![(6, false), (3, true), (2, true), (1, false), (5, true)]
        );
        assert_eq!(out.iter().map(|r| r.len).sum::<usize>(), 17);
        assert_eq!(mark_runs(vec![run(4)], &[], bg).len(), 1);
    }
}
