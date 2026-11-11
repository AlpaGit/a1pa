//! Time without a tick (AGENTS.md §8): a label that shows a time is drawn again when its text
//! changes, never on a beat; a count-down counts only the time it is seen.

use std::time::{Duration, Instant};

/// How long a copy button says it copied, before it offers to copy again.
pub const COPIED_FOR: Duration = Duration::from_millis(1500);

/// A count-down that only runs while it is seen: paused, its time is kept.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Countdown {
    left: Duration,
    /// Running since then; None: paused.
    since: Option<Instant>,
}

impl Countdown {
    /// Paused, with `total` to count.
    pub fn new(total: Duration) -> Countdown {
        Countdown {
            left: total,
            since: None,
        }
    }

    pub fn running(&self) -> bool {
        self.since.is_some()
    }

    /// What is left to count at `now`.
    pub fn left(&self, now: Instant) -> Duration {
        match self.since {
            Some(since) => self
                .left
                .saturating_sub(now.saturating_duration_since(since)),
            None => self.left,
        }
    }

    pub fn resume(&mut self, now: Instant) {
        if self.since.is_none() {
            self.since = Some(now);
        }
    }

    pub fn pause(&mut self, now: Instant) {
        self.left = self.left(now);
        self.since = None;
    }
}

/// From `now` to the next local midnight: when "Today" becomes "Yesterday".
pub fn until_midnight(now: chrono::DateTime<chrono::Local>) -> Duration {
    let next = now
        .date_naive()
        .succ_opt()
        .and_then(|d| d.and_hms_opt(0, 0, 0))
        .and_then(|t| t.and_local_timezone(chrono::Local).earliest());
    match next {
        Some(next) => (next - now).to_std().unwrap_or(Duration::from_secs(60)),
        // A day that has no midnight (a time zone's jump): looked at again in an hour.
        None => Duration::from_secs(3600),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Only the time it runs is counted: paused, nothing goes; resumed, it goes on from there.
    #[test]
    fn a_countdown_counts_only_the_time_it_runs() {
        let t0 = Instant::now();
        let s = Duration::from_secs;
        let mut c = Countdown::new(s(5));
        assert!(!c.running());
        assert_eq!(c.left(t0 + s(60)), s(5), "paused from the start");
        c.resume(t0);
        assert_eq!(c.left(t0 + s(2)), s(3));
        c.pause(t0 + s(2));
        assert_eq!(c.left(t0 + s(600)), s(3), "nothing goes while paused");
        c.resume(t0 + s(600));
        c.resume(t0 + s(601));
        assert_eq!(c.left(t0 + s(601)), s(2), "a second resume changes nothing");
        assert_eq!(c.left(t0 + s(603)), Duration::ZERO);
        assert_eq!(c.left(t0 + s(700)), Duration::ZERO);
    }

    #[test]
    fn midnight_is_the_next_one() {
        use chrono::TimeZone;
        let at = |h, m, sec| {
            chrono::Local
                .with_ymd_and_hms(2026, 11, 8, h, m, sec)
                .earliest()
                .expect("a time")
        };
        let left = until_midnight(at(23, 59, 30));
        assert!(
            left <= Duration::from_secs(30) && left > Duration::ZERO,
            "{left:?}"
        );
        let noon = until_midnight(at(12, 0, 0));
        // 12 h, give or take a change of clocks that night.
        assert!(noon >= Duration::from_secs(11 * 3600) && noon <= Duration::from_secs(13 * 3600));
    }
}
