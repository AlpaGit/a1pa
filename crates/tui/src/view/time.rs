//! The agents' time in the terminal's Analytics (`alpaa_engine::timing`): the period's bar of the
//! five parts and a line per part that took any (its name, its time, its share), and the small
//! bar of a conversation's time in the ranking. Each part has its own character, the build's
//! the fullest and the thinking's the thinnest, so that the bar reads without its colors; with
//! a1pa's palette, each also has its tone (`Palette::parts`).
//!
//! Allocations: every `String` here is a span of the frame being drawn, built only while the
//! dialog shows.

use alpaa_engine::tally::said as asaid;
use alpaa_engine::timing::{Part, Times, said};
use ratatui::style::Style;
use ratatui::text::{Line, Span};

use crate::{theme, wrap};

/// Each part's character, in `Part::ALL`'s order; also the steps of the context's parts
/// (`context::said::step`), strongest first.
pub(super) const MARKS: [&str; 5] = ["\u{2588}", "\u{2593}", "\u{2592}", "\u{2591}", "\u{2581}"];

/// A part's style: its tone in a1pa's palette, else the text's (its character tells it apart).
fn style(p: Part) -> Style {
    tone(p.index())
}

/// The style of the ramp's step `i` (`Palette::parts`, strongest first), else the text's.
pub(super) fn tone(i: usize) -> Style {
    match theme::current().palette {
        Some(palette) => {
            let c = palette.parts[i.min(4)].over(palette.bg_app);
            Style::new().fg(theme::Rgb(c.red(), c.green(), c.blue()).color())
        }
        None => theme::text(),
    }
}

/// A bar of `t`'s parts over `width` columns, each as wide as its share (one column at least for
/// a part that took any).
pub fn bar(t: &Times, width: usize) -> Vec<Span<'static>> {
    let all = t.total();
    if all == 0 || width == 0 {
        return Vec::new();
    }
    let mut shown: Vec<Part> = Part::ALL.into_iter().filter(|p| t.of(*p) > 0).collect();
    // Fewer columns than parts: the largest parts, a column each, never past the width.
    if shown.len() > width {
        // Copied: five parts at most, ordered by their time.
        let mut by_size = shown.clone();
        by_size.sort_by_key(|p| std::cmp::Reverse(t.of(*p)));
        by_size.truncate(width);
        shown.retain(|p| by_size.contains(p));
    }
    let mut left = width;
    let mut out = Vec::with_capacity(shown.len());
    for (k, p) in shown.iter().enumerate() {
        let rest = shown.len() - k - 1;
        let share = (t.of(*p) as f64 / all as f64 * width as f64).round() as usize;
        // One column each for those after it; the last takes what is left.
        let n = if rest == 0 {
            left
        } else {
            share.clamp(1, left.saturating_sub(rest).max(1))
        };
        left = left.saturating_sub(n);
        out.push(Span::styled(MARKS[p.index()].repeat(n), style(*p)));
    }
    out
}

/// A time's parts that took any, each as its mark and its time: short enough for a line.
pub fn marks(t: &Times) -> Vec<Span<'static>> {
    let mut out = Vec::new();
    for p in Part::ALL.into_iter().filter(|p| t.of(*p) > 0) {
        out.push(Span::styled(MARKS[p.index()], style(p)));
        out.push(Span::styled(
            format!(" {}   ", said::duration(t.of(p))),
            theme::faint(),
        ));
    }
    out
}

/// The period's agents' time: its title and total, its bar, a line per part that took any.
pub fn period(t: &Times, w: usize) -> Vec<Line<'static>> {
    let mut lines = vec![Line::from(vec![
        Span::styled(said::title(), theme::text()),
        Span::raw("   "),
        Span::styled(
            said::total().replace("{time}", &said::duration(t.total())),
            theme::faint(),
        ),
    ])];
    if t.is_empty() {
        lines.push(Line::styled(said::nothing(), theme::faint()));
        return lines;
    }
    let mut row = vec![Span::raw("  ")];
    row.extend(bar(t, w.saturating_sub(2)));
    lines.push(Line::from(row));
    // A line of air: the rows' marks would join the bar's blocks above them.
    lines.push(Line::raw(""));
    let all = t.total() as f64;
    for p in Part::ALL.into_iter().filter(|p| t.of(*p) > 0) {
        let pct = asaid::percent().replace("{n}", &format!("{:.0}", t.of(p) as f64 / all * 100.0));
        let right = format!("{}   {pct:>4}", said::duration(t.of(p)));
        let name = wrap::width(MARKS[p.index()]) + 1 + wrap::width(said::part(p));
        let pad = w.saturating_sub(2 + name + wrap::width(&right));
        lines.push(Line::from(vec![
            Span::raw("  "),
            Span::styled(MARKS[p.index()], style(p)),
            Span::styled(format!(" {}", said::part(p)), theme::text()),
            Span::raw(" ".repeat(pad)),
            Span::styled(right, theme::faint()),
        ]));
    }
    lines
}
