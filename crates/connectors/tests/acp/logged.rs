//! Every line this test binary logs, with its level: what the app's own subscriber would keep in
//! its ring (from `debug` up) and what it drops (`trace`).

use std::fmt::Write as _;
use std::sync::Mutex;

use tracing::field::{Field, Visit};
use tracing::span::{Attributes, Id, Record};
use tracing::{Event, Level, Metadata, Subscriber};

static LINES: Mutex<Vec<(Level, String)>> = Mutex::new(Vec::new());

/// Captures every line from now on, for the whole binary.
pub fn capture() {
    let _ = tracing::subscriber::set_global_default(Logged);
}

/// The lines logged so far at `level` or above it (more verbose levels are below).
pub fn at_least(level: Level) -> Vec<String> {
    LINES
        .lock()
        .expect("lines")
        .iter()
        .filter(|(l, _)| *l <= level)
        .map(|(_, text)| text.clone())
        .collect()
}

struct Logged;

struct Line<'a>(&'a mut String);

impl Visit for Line<'_> {
    fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
        let _ = write!(self.0, " {}={value:?}", field.name());
    }

    fn record_str(&mut self, field: &Field, value: &str) {
        let _ = write!(self.0, " {}={value}", field.name());
    }
}

impl Subscriber for Logged {
    /// As the app's: a1pa's own crates only.
    fn enabled(&self, meta: &Metadata<'_>) -> bool {
        meta.target().starts_with("alpaa_") || meta.target().starts_with("a1pa")
    }

    fn new_span(&self, _: &Attributes<'_>) -> Id {
        Id::from_u64(1)
    }

    fn record(&self, _: &Id, _: &Record<'_>) {}

    fn record_follows_from(&self, _: &Id, _: &Id) {}

    fn event(&self, event: &Event<'_>) {
        let mut text = String::new();
        event.record(&mut Line(&mut text));
        LINES
            .lock()
            .expect("lines")
            .push((*event.metadata().level(), text));
    }

    fn enter(&self, _: &Id) {}

    fn exit(&self, _: &Id) {}
}
