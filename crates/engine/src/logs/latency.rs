//! Bounded latency diagnostics, appended off the caller thread within a quarter second.

use super::*;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

pub(super) const FILE: &str = "a1pa-latency.log";
const MAX: u64 = 8 * 1024 * 1024;
const FLUSH: Duration = Duration::from_millis(250);
const BATCH: usize = 64 * 1024;
static DROPPED: AtomicU64 = AtomicU64::new(0);

pub(super) fn keeps(target: &str) -> bool {
    matches!(
        target,
        "alpaa_connectors::cli::claude_run::timing"
            | "alpaa_connectors::cli::account::timing"
            | "alpaa_engine::compactor::timing"
    )
}

pub(super) fn dropped() {
    DROPPED.fetch_add(1, Ordering::Relaxed);
}

pub(super) fn write(path: &Path, rx: &Receiver<String>) {
    // Reused across batches; one bounded buffer avoids an allocation for every flush.
    let mut batch = String::with_capacity(BATCH + LINE_MAX);
    while let Ok(first) = rx.recv() {
        let closed = fill(
            &mut batch,
            &first,
            |wait| rx.recv_timeout(wait),
            Instant::now,
        );
        let lost = DROPPED.swap(0, Ordering::Relaxed);
        if lost > 0 {
            // A timestamp is built only on overflow, so gaps remain attributable across processes.
            let _ = writeln!(
                batch,
                "{} dropped={lost} pid={}",
                stamped(now(), "WARN logs: latency lines lost"),
                std::process::id()
            );
        }
        append(path, MAX, &batch);
        batch.clear();
        if closed {
            break;
        }
    }
}

/// The fixed deadline also ends a batch under continuous traffic. Clock and receive are
/// injected so the timing contract is tested without sleeping or slowing the test suite.
fn fill(
    batch: &mut String,
    first: &str,
    mut receive: impl FnMut(Duration) -> Result<String, RecvTimeoutError>,
    mut now: impl FnMut() -> Instant,
) -> bool {
    batch.push_str(first);
    batch.push('\n');
    let until = now() + FLUSH;
    while batch.len() < BATCH {
        match receive(until.saturating_duration_since(now())) {
            Ok(line) => {
                batch.push_str(&line);
                batch.push('\n');
            }
            Err(RecvTimeoutError::Timeout) => break,
            Err(RecvTimeoutError::Disconnected) => return true,
        }
        if now() >= until {
            break;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn continuous_traffic_cannot_postpone_the_flush_deadline() {
        let now = std::cell::Cell::new(Instant::now());
        let start = now.get();
        let mut waits = Vec::new();
        let mut batch = String::new();
        let closed = fill(
            &mut batch,
            "first",
            |wait| {
                waits.push(wait);
                now.set(now.get() + Duration::from_millis(50));
                Ok("next".into())
            },
            || now.get(),
        );
        assert!(!closed, "the channel is still open");
        assert_eq!(now.get() - start, FLUSH);
        assert_eq!(waits, [250, 200, 150, 100, 50].map(Duration::from_millis));
        assert_eq!(batch.lines().count(), 6);
    }

    #[test]
    fn queued_latency_lines_are_flushed_when_the_writer_closes() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(FILE);
        let (tx, rx) = sync_channel(4);
        tx.send("DEBUG timing: waiting call=1".into()).unwrap();
        tx.send("DEBUG timing: granted call=1".into()).unwrap();
        drop(tx);
        write(&path, &rx);
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            "DEBUG timing: waiting call=1\nDEBUG timing: granted call=1\n"
        );
    }
}
