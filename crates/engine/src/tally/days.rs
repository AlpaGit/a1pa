//! The days of the machine's calendar the tally counts in: a day as a number (days since
//! 1970-01-01, local time), its date, its weekday, its month, and the year file it is sealed in.

use std::path::{Path, PathBuf};

use chrono::{Datelike, NaiveDate};

/// A day of the machine's calendar: days since 1970-01-01, local time.
pub type DayNo = i32;

/// 1970-01-01, the day numbered 0 (`NaiveDate`'s default).
fn epoch() -> NaiveDate {
    NaiveDate::default()
}

/// The day number of a date. INVARIANT: chrono's dates span about 262,000 years each way,
/// fewer days than an `i32` holds, so the conversion never fails.
fn number(d: NaiveDate) -> DayNo {
    DayNo::try_from(d.signed_duration_since(epoch()).num_days()).unwrap_or(0)
}

/// The day of the machine's calendar `at` falls on.
pub fn day_of(at: chrono::DateTime<chrono::Local>) -> DayNo {
    number(at.date_naive())
}

/// Today, in the machine's calendar.
pub fn today() -> DayNo {
    day_of(chrono::Local::now())
}

/// When day `day` starts on the machine's clock, in ms since the epoch: its first moment in
/// local time (a day that starts in a gap of the clocks, its first moment after it).
pub fn day_start_ms(day: DayNo) -> i64 {
    use chrono::TimeZone;
    let midnight = date(day).and_time(chrono::NaiveTime::MIN);
    // Midnight skipped by a change of the clocks: an hour later is past the gap. A time no zone
    // can place is taken as UTC.
    [midnight, midnight + chrono::Duration::hours(1)]
        .into_iter()
        .find_map(|t| chrono::Local.from_local_datetime(&t).earliest())
        .map_or_else(
            || midnight.and_utc().timestamp_millis(),
            |t| t.timestamp_millis(),
        )
}

/// The date of a day.
pub fn date(day: DayNo) -> NaiveDate {
    epoch() + chrono::Duration::days(i64::from(day))
}

/// Its weekday, Monday 0.
pub fn weekday(day: DayNo) -> u32 {
    date(day).weekday().num_days_from_monday()
}

/// A month as one number (year × 12 + month − 1), to compare and step.
pub fn month_of(day: DayNo) -> i32 {
    let d = date(day);
    d.year() * 12 + d.month0() as i32
}

/// The first day of a month (`month_of`). INVARIANT: the month is 1 to 12 and the year one a
/// `DayNo` reaches, so the date exists.
pub fn month_start(month: i32) -> DayNo {
    let (y, m) = (month.div_euclid(12), month.rem_euclid(12) as u32 + 1);
    number(NaiveDate::from_ymd_opt(y, m, 1).unwrap_or_default())
}

/// The file a day is sealed in: its year's.
pub(super) fn year_path(dir: &Path, day: DayNo) -> PathBuf {
    // Built for the read or the append: a few bytes.
    dir.join(format!("{}.bin", date(day).year()))
}
