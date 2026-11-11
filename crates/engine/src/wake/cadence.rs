//! When a wake-up comes back: every so many minutes, or at the times a five-field cron line
//! names (minute, hour, day of the month, month, day of the week), in the machine's local time.
//! Local time skips an hour in spring and lives one twice in autumn: a time in the gap never
//! comes, and one in the hour lived twice comes once, the first time.

use chrono::{Datelike, NaiveDate, NaiveDateTime, Timelike};
use serde::{Deserialize, Serialize};

/// How often a wake-up comes back, as written: `10m`, `2h`, `1d` (`every 10 minutes` reads as
/// `10m`), or a cron line. Cloned with the meta it is part of.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Every {
    /// Minutes between two runs, one at least.
    Minutes(u32),
    /// A cron line's five fields, as written.
    Cron(String),
}

/// The local time of a zone, both ways: what the machine says, or a test's own.
pub trait Zone {
    /// The local time at `utc_ms`.
    fn local(&self, utc_ms: i64) -> NaiveDateTime;
    /// The moment local time `t` names, the first of two in an hour lived twice; None for a
    /// time in the hour skipped.
    fn utc(&self, t: NaiveDateTime) -> Option<i64>;
}

/// The machine's own local time.
pub struct System;

impl Zone for System {
    fn local(&self, utc_ms: i64) -> NaiveDateTime {
        use chrono::TimeZone as _;
        match chrono::Local.timestamp_millis_opt(utc_ms) {
            chrono::LocalResult::Single(t) | chrono::LocalResult::Ambiguous(t, _) => {
                t.naive_local()
            }
            chrono::LocalResult::None => chrono::DateTime::from_timestamp_millis(utc_ms)
                .map(|t| t.naive_utc())
                .unwrap_or_default(),
        }
    }

    fn utc(&self, t: NaiveDateTime) -> Option<i64> {
        use chrono::TimeZone as _;
        chrono::Local
            .from_local_datetime(&t)
            .earliest()
            .map(|t| t.timestamp_millis())
    }
}

/// Reads a cadence: a number and a unit, in either language (`s`, `m`/`min`/`minutes`,
/// `h`/`hours`/`heures`, `d`/`days`/`j`/`jours`), `every`, `each`, `chaque`, `toutes les` or `tous
/// les` before it allowed, and then no number is one (`every hour`, `chaque jour`); or a
/// five-field cron line. Seconds count as whole minutes, one at least: a wake-up is looked at
/// once a minute. None: neither.
pub fn parse(text: &str) -> Option<Every> {
    let t = text.trim();
    if t.split_whitespace().count() == 5 && Cron::parse(t).is_some() {
        // Owned: the meta keeps it as written.
        return Some(Every::Cron(
            t.split_whitespace().collect::<Vec<_>>().join(" "),
        ));
    }
    // Allocated: the words folded, a few letters.
    let lower = t.to_lowercase();
    let lead = ["every", "each", "chaque", "toutes les", "tous les"]
        .iter()
        .find_map(|p| lower.strip_prefix(p).filter(|t| t.starts_with(' ')));
    let t = lead.map_or(lower.as_str(), str::trim);
    let split = t.find(|c: char| !c.is_ascii_digit()).unwrap_or(t.len());
    let (n, unit) = t.split_at(split);
    let n: u64 = match (n, lead) {
        ("", Some(_)) => 1,
        (n, _) => n.parse().ok().filter(|n| *n > 0)?,
    };
    let minutes = match unit.trim() {
        "s" | "sec" | "secs" | "second" | "seconds" | "seconde" | "secondes" => n.div_ceil(60),
        "m" | "mn" | "min" | "mins" | "minute" | "minutes" => n,
        "h" | "hr" | "hrs" | "hour" | "hours" | "heure" | "heures" => n.checked_mul(60)?,
        "d" | "day" | "days" | "j" | "jour" | "jours" => n.checked_mul(60 * 24)?,
        _ => return None,
    };
    Some(Every::Minutes(u32::try_from(minutes.max(1)).ok()?))
}

/// The first moment after `after` (ms) a wake-up of cadence `every` comes back, in `zone`;
/// None: a cron line that never matches (the 31st of February).
pub fn next(every: &Every, after: i64, zone: &impl Zone) -> Option<i64> {
    match every {
        Every::Minutes(m) => Some(after + i64::from(*m) * 60_000),
        Every::Cron(line) => Cron::parse(line)?.next(after, zone),
    }
}

/// The first time after `now` a wake-up of cadence `every`, last due at `due`, comes back: whole
/// periods on from `due`, so a run that came late (the alarm's latency, a turn that worked)
/// never shifts the ones after it, and whole days keep their local time across a change of
/// hour. A cron line reads from `now`. None: a cron line that never matches.
pub fn after(every: &Every, due: i64, now: i64, zone: &impl Zone) -> Option<i64> {
    const DAY: i64 = 86_400_000;
    match every {
        Every::Minutes(m) if m % (60 * 24) == 0 => {
            let days = i64::from(m / (60 * 24));
            let start = zone.local(due);
            // From the last whole step before now: a wake-up missed for a year steps a few times.
            let mut k = (now - due).max(0) / DAY / days * days;
            // Bounded: each step moves a day or more, and a local time a day on always exists
            // but in an hour skipped, never twice in a row.
            for _ in 0..8 {
                let t = start.checked_add_signed(chrono::TimeDelta::days(k))?;
                if let Some(at) = zone.utc(t).filter(|at| *at > now) {
                    return Some(at);
                }
                k += days;
            }
            None
        }
        Every::Minutes(m) => {
            let p = i64::from(*m) * 60_000;
            Some(due + ((now - due).max(0) / p + 1) * p)
        }
        Every::Cron(_) => next(every, now, zone),
    }
}

/// A cron line, each field the values it takes.
struct Cron {
    minutes: [bool; 60],
    hours: [bool; 24],
    days: [bool; 32],
    months: [bool; 13],
    weekdays: [bool; 7],
    /// Both day fields restrict: either matches (as cron reads them).
    either: bool,
}

impl Cron {
    fn parse(line: &str) -> Option<Cron> {
        let f: Vec<&str> = line.split_whitespace().collect();
        let [mi, h, d, mo, w] = f.as_slice() else {
            return None;
        };
        let mut weekdays = [false; 8];
        field(w, 0, 7, &mut weekdays)?;
        // 7 is Sunday too.
        weekdays[0] |= weekdays[7];
        let mut c = Cron {
            minutes: [false; 60],
            hours: [false; 24],
            days: [false; 32],
            months: [false; 13],
            weekdays: [false; 7],
            either: !d.starts_with('*') && !w.starts_with('*'),
        };
        c.weekdays.copy_from_slice(&weekdays[..7]);
        field(mi, 0, 59, &mut c.minutes)?;
        field(h, 0, 23, &mut c.hours)?;
        field(d, 1, 31, &mut c.days)?;
        field(mo, 1, 12, &mut c.months)?;
        Some(c)
    }

    fn day_matches(&self, d: NaiveDate) -> bool {
        let day = self.days[d.day() as usize];
        let weekday = self.weekdays[d.weekday().num_days_from_sunday() as usize];
        if self.either {
            day || weekday
        } else {
            day && weekday
        }
    }

    /// The first local minute after `after` that matches and exists, within five years.
    fn next(&self, after: i64, zone: &impl Zone) -> Option<i64> {
        let start = zone.local(after);
        // The next whole minute.
        let mut t = start.with_second(0)?.with_nanosecond(0)? + chrono::Duration::minutes(1);
        let end = start + chrono::Duration::days(366 * 5);
        while t < end {
            if !self.months[t.month() as usize] {
                // The first day of the next month.
                let (y, m) = if t.month() == 12 {
                    (t.year() + 1, 1)
                } else {
                    (t.year(), t.month() + 1)
                };
                t = NaiveDate::from_ymd_opt(y, m, 1)?.and_hms_opt(0, 0, 0)?;
                continue;
            }
            if !self.day_matches(t.date()) {
                t = t.date().succ_opt()?.and_hms_opt(0, 0, 0)?;
                continue;
            }
            if !self.hours[t.hour() as usize] {
                t = t.with_minute(0)? + chrono::Duration::hours(1);
                continue;
            }
            if !self.minutes[t.minute() as usize] {
                t += chrono::Duration::minutes(1);
                continue;
            }
            match zone.utc(t) {
                Some(at) if at > after => return Some(at),
                // In the hour skipped, or before `after` in the hour lived twice: the next one.
                _ => t += chrono::Duration::minutes(1),
            }
        }
        None
    }
}

/// Marks in `out` the values field `f` takes, from `lo` to `hi`: `*`, a value, a range `a-b`,
/// a step `/n` after either, and lists of them by commas. None: unreadable.
fn field(f: &str, lo: u32, hi: u32, out: &mut [bool]) -> Option<()> {
    for part in f.split(',') {
        let (range, step) = match part.split_once('/') {
            Some((r, s)) => (r, s.parse::<u32>().ok().filter(|s| *s > 0)?),
            None => (part, 1),
        };
        let (a, b) = match range {
            "*" => (lo, hi),
            r => match r.split_once('-') {
                Some((a, b)) => (a.parse().ok()?, b.parse().ok()?),
                // `5/10`: from 5 to the end by 10.
                None if step > 1 => (r.parse().ok()?, hi),
                None => {
                    let v = r.parse().ok()?;
                    (v, v)
                }
            },
        };
        if a < lo || b > hi || a > b {
            return None;
        }
        let mut v = a;
        while v <= b {
            *out.get_mut(v as usize)? = true;
            v += step;
        }
    }
    Some(())
}
