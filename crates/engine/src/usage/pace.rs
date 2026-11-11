//! A plan window's pace: how much of its time is gone (where its use would be at an even pace),
//! and where its use is headed at the rate so far: what is left when it resets, or when it runs
//! out before that. Only windows whose length is known have one (`five_hour`, `seven_day…`,
//! `<n>_minutes`); a stand-in (`limit`) has none.

use super::Window;

/// Too early in a window to say where it is headed: its first few minutes say little.
const TOO_EARLY: f32 = 0.05;

/// A window's length (ms), from its name; None when unknown.
pub fn window_length(name: &str) -> Option<i64> {
    const HOUR: i64 = 3_600_000;
    if name.starts_with("five_hour") {
        return Some(5 * HOUR);
    }
    if name.starts_with("seven_day") {
        return Some(7 * 24 * HOUR);
    }
    name.strip_suffix("_minutes")
        .and_then(|m| m.parse::<i64>().ok())
        .filter(|m| *m > 0)
        .map(|m| m * 60_000)
}

/// Where a window stands and is headed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pace {
    /// The share of its time gone (0..1): where its use would be at an even pace.
    pub elapsed: f32,
    /// At this rate, the share left when it resets (0..1); 0 when it runs out first.
    pub left_at_reset: f32,
    /// At this rate, when it runs out (ms since the epoch), if before it resets.
    pub runs_out_at: Option<i64>,
}

/// The pace of window `name` at `now`; None when its length or reset is unknown, it is over,
/// or it has barely begun.
pub fn pace(name: &str, w: &Window, now: i64) -> Option<Pace> {
    let length = window_length(name)?;
    let reset = w.resets_at.filter(|r| *r > now)?;
    let start = reset - length;
    let elapsed = ((now - start) as f32 / length as f32).clamp(0.0, 1.0);
    if elapsed < TOO_EARLY {
        return None;
    }
    let used = w.used.clamp(0.0, 1.0);
    // At the rate so far, the window's use when it resets.
    let headed = used / elapsed;
    let runs_out_at = (headed > 1.0 && used < 1.0).then(|| start + (length as f32 / headed) as i64);
    Some(Pace {
        elapsed,
        left_at_reset: (1.0 - headed).clamp(0.0, 1.0),
        runs_out_at,
    })
}

/// How far ahead of an even pace a week's use runs before it is said (15 points).
const AHEAD: f32 = 0.15;

/// Whether week-long window `name` is used faster than it goes: more than 15 points past the
/// share of the week gone (40 % used a fifth of the way). Never in the day after it reset (a
/// morning's work is no pace yet), never on the five hours (they come back within hours).
pub fn ahead(name: &str, w: &Window, now: i64) -> bool {
    const DAY: i64 = 86_400_000;
    let Some(length) = window_length(name).filter(|l| *l >= 7 * DAY) else {
        return false;
    };
    let Some(p) = pace(name, w, now) else {
        return false;
    };
    let gone = (p.elapsed * length as f32) as i64;
    gone >= DAY && w.used.clamp(0.0, 1.0) - p.elapsed > AHEAD
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOUR: i64 = 3_600_000;

    fn w(used: f32, resets_in: i64, now: i64) -> Window {
        Window {
            used,
            resets_at: Some(now + resets_in),
            seen_at: now,
        }
    }

    /// Halfway through five hours at 25 %: half is left at the reset. At 75 %, it runs out
    /// before, at the point the rate says.
    #[test]
    fn a_window_is_headed_where_its_rate_says() {
        let now = 1_000 * HOUR;
        let p = pace("five_hour", &w(0.25, 5 * HOUR / 2, now), now).unwrap();
        assert!((p.elapsed - 0.5).abs() < 1e-4);
        assert!((p.left_at_reset - 0.5).abs() < 1e-4);
        assert_eq!(p.runs_out_at, None);

        let p = pace("five_hour", &w(0.75, 5 * HOUR / 2, now), now).unwrap();
        assert_eq!(p.left_at_reset, 0.0);
        // 1.5 windows' worth: it runs out at two thirds of the window.
        let start = now - 5 * HOUR / 2;
        let at = p.runs_out_at.unwrap();
        assert!((at - (start + 5 * HOUR * 2 / 3)).abs() < 1_000, "{at}");
    }

    /// A week used past its even pace by more than 15 points is ahead; not in its first day,
    /// not by 15 points or less, and never the five hours.
    #[test]
    fn a_week_used_faster_than_it_goes_is_ahead() {
        let now = 1_000 * HOUR;
        let week = 7 * 24 * HOUR;
        // A fifth of the week gone: 40 % is ahead, 30 % is not.
        let gone = week / 5;
        assert!(ahead("seven_day", &w(0.40, week - gone, now), now));
        assert!(!ahead("seven_day", &w(0.30, week - gone, now), now));
        assert!(ahead("seven_day_opus", &w(0.40, week - gone, now), now));
        // Twelve hours in: too early, however much.
        assert!(!ahead("seven_day", &w(0.90, week - 12 * HOUR, now), now));
        assert!(!ahead("five_hour", &w(0.95, HOUR, now), now));
    }

    /// Only windows of a known length that are live and under way have a pace.
    #[test]
    fn a_pace_needs_a_length_a_reset_and_some_time() {
        let now = 1_000 * HOUR;
        assert_eq!(window_length("seven_day_opus"), Some(7 * 24 * HOUR));
        assert_eq!(window_length("300_minutes"), Some(5 * HOUR));
        assert_eq!(window_length("limit"), None);
        assert!(pace("limit", &w(0.5, HOUR, now), now).is_none());
        assert!(pace("five_hour", &w(0.5, -1, now), now).is_none(), "over");
        assert!(
            pace("five_hour", &w(0.01, 5 * HOUR - 60_000, now), now).is_none(),
            "just begun"
        );
        let unknown_reset = Window {
            used: 0.5,
            resets_at: None,
            seen_at: now,
        };
        assert!(pace("five_hour", &unknown_reset, now).is_none());
    }
}
