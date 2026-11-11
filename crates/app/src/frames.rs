//! Frame times, for the budget of AGENTS.md §8 (60 frames a second, while replies are written in
//! several panes): when `A1PA_FRAMES` names a file, each frame of the window is timed on its
//! thread, from the window's `render` to the end of its paint, and when a script ends (`script`)
//! their count, the frames a second drawn and the slowest are written there. Nothing is timed
//! otherwise: one look at a value read once.

use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use gpui::{IntoElement, Styled, canvas, deferred};

thread_local! {
    /// When the frame being drawn began, and the frames timed so far: (when it began, how long).
    static BEGAN: Cell<Option<Instant>> = const { Cell::new(None) };
    static TIMES: RefCell<Vec<(Instant, Duration)>> = const { RefCell::new(Vec::new()) };
}

/// The file the measures go to, read once.
fn file() -> Option<&'static PathBuf> {
    static FILE: OnceLock<Option<PathBuf>> = OnceLock::new();
    FILE.get_or_init(|| {
        std::env::var_os("A1PA_FRAMES")
            .filter(|f| !f.is_empty())
            .map(PathBuf::from)
    })
    .as_ref()
}

/// A frame begins: the window's `render` is called.
pub fn begin() {
    if file().is_some() {
        BEGAN.set(Some(Instant::now()));
    }
}

/// Laid down last in the window, and painted after all it defers (menus, popovers, at the
/// highest priority): its paint ends the frame's time. None when nothing is timed.
pub fn end() -> Option<impl IntoElement> {
    file()?;
    Some(
        deferred(
            canvas(
                |_, _, _| {},
                |_, _, _, _| {
                    if let Some(began) = BEGAN.take() {
                        TIMES.with_borrow_mut(|t| t.push((began, began.elapsed())));
                    }
                },
            )
            .absolute()
            .size_0(),
        )
        .with_priority(usize::MAX),
    )
}

/// What the frames timed say, in a few lines: how many, a second, the median and the slowest.
pub fn summary(times: &[(Instant, Duration)]) -> String {
    let (Some(first), Some(last)) = (times.first(), times.last()) else {
        return "frames: 0\n".to_string();
    };
    // Allocated: the durations sorted once, for the quantiles.
    let mut d: Vec<Duration> = times.iter().map(|(_, d)| *d).collect();
    d.sort();
    let at = |q: f64| d[((d.len() - 1) as f64 * q).round() as usize];
    let span = (last.0 + last.1).duration_since(first.0).as_secs_f64();
    let rate = if span > 0. {
        times.len() as f64 / span
    } else {
        0.
    };
    let over = d
        .iter()
        .filter(|d| **d > Duration::from_micros(16_667))
        .count();
    format!(
        "frames: {}\nper second: {rate:.1}\nmedian: {:.2} ms\np95: {:.2} ms\np99: {:.2} ms\nslowest: {:.2} ms\nover 16.7 ms: {over}\n",
        d.len(),
        at(0.5).as_secs_f64() * 1e3,
        at(0.95).as_secs_f64() * 1e3,
        at(0.99).as_secs_f64() * 1e3,
        at(1.).as_secs_f64() * 1e3,
    )
}

/// The measures so far, to their file (a script ended).
pub fn write() {
    let Some(path) = file() else {
        return;
    };
    let text = TIMES.with_borrow(|t| summary(t));
    if let Err(e) = std::fs::write(path, text) {
        tracing::warn!("the frame times could not be written: {e}");
    }
}
