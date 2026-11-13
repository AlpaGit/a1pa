//! The reviews a1pa started in the terminal's Analytics (`alpaa_engine::tally::Reviews`): a title,
//! then those started, their findings and those an answer addressed by changing files, on one
//! line. After the ranking, as in the window and on the phone: the ranking never moves when they
//! come or go. Nothing for a period without any.
//!
//! Allocations: every `String` here is a span of the frame being drawn, built only while the
//! dialog shows.

use alpaa_engine::tally::{Reviews, said};
use ratatui::text::{Line, Span};

use crate::{theme, wrap};

/// The period's reviews, a line of air before them; none for a period without any.
pub fn period(r: &Reviews, w: usize) -> Vec<Line<'static>> {
    if r.is_empty() {
        return Vec::new();
    }
    let mut counts = format!(
        "  {} {}   {} {}   {} {}",
        said::reviews_started(),
        said::count(r.started),
        said::reviews_findings(),
        said::count(r.findings),
        said::reviews_addressed(),
        said::count(r.addressed),
    );
    // What "addressed" means, after it where the line has room: " (", the words, ")".
    let about = said::reviews_addressed_about();
    if wrap::width(&counts) + wrap::width(about) + 3 <= w {
        counts.push_str(" (");
        counts.push_str(about);
        counts.push(')');
    }
    vec![
        Line::raw(""),
        Line::from(Span::styled(said::reviews_title(), theme::text())),
        Line::styled(counts, theme::faint()),
    ]
}
