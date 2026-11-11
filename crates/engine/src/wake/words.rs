//! What the user types after `/wake` (`/reveil`): a cadence, in either language (`10m`,
//! `10 min`, `toutes les 2 heures`, `every day`, `1j`, or a cron line of five fields), then in
//! any order a count (`3 fois`, `3 times`, `3x`) and an end (`jusqu'à 18h`, `until 18:30`), then
//! the instruction, which names the wake-up. Words that read as neither a count nor an end start
//! the instruction: `until the build passes, ...` stays the user's words.

use super::cadence::{self, Every, Zone};

/// A wake-up as `/wake` words ask for it.
#[derive(Debug, PartialEq, Eq)]
pub struct Words {
    /// The instruction's first 60 characters: its line says what it asks.
    pub name: String,
    /// The cadence as written (`cadence::parse` reads it).
    pub every: String,
    pub text: String,
    pub runs: Option<u32>,
    /// No run after this moment (ms).
    pub until: Option<i64>,
}

impl Words {
    /// The wake-up these words ask for.
    pub(crate) fn asked(&self) -> super::Asked<'_> {
        super::Asked {
            name: &self.name,
            every: &self.every,
            text: &self.text,
            runs: self.runs,
            until: self.until,
        }
    }
}

/// The longest a cadence phrase runs, in words (`toutes les 10 min` is four).
const PHRASE: usize = 4;

/// What `words` ask for at `now`, in `zone`; None: no cadence read at their head.
pub fn read(words: &str, now: i64, zone: &impl Zone) -> Option<Words> {
    let parts: Vec<&str> = words.split_whitespace().collect();
    let (every, mut rest) = cadence_of(&parts)?;
    let (mut runs, mut until) = (None, None);
    loop {
        if runs.is_none()
            && let Some((n, used)) = count_of(rest)
        {
            (runs, rest) = (Some(n), &rest[used..]);
            continue;
        }
        if until.is_none()
            && let Some((at, used)) = end_of(rest, now, zone)
        {
            (until, rest) = (Some(at), &rest[used..]);
            continue;
        }
        break;
    }
    // Allocated: the instruction, kept in the meta.
    let text = rest.join(" ");
    Some(Words {
        // Allocated: the name, kept in the meta.
        name: text.chars().take(60).collect(),
        every,
        text,
        runs,
        until,
    })
}

/// The cadence at the head of `parts`, as written, and the words after it: a cron line of five
/// fields first, else the shortest phrase that reads.
pub(crate) fn cadence_of<'a, 'b>(parts: &'b [&'a str]) -> Option<(String, &'b [&'a str])> {
    if let Some(five) = parts.get(..5) {
        // Allocated: the line, tried whole.
        let line = five.join(" ");
        if matches!(cadence::parse(&line), Some(Every::Cron(_))) {
            return Some((line, &parts[5..]));
        }
    }
    (1..=PHRASE.min(parts.len())).find_map(|n| {
        // Allocated: each phrase tried, a few words.
        let phrase = parts[..n].join(" ");
        cadence::parse(&phrase).map(|_| (phrase, &parts[n..]))
    })
}

/// A count at the head of `parts` (`3 fois`, `3 times`, `3x`, `3fois`), and the words it used.
pub(crate) fn count_of(parts: &[&str]) -> Option<(u32, usize)> {
    let unit = |u: &str| {
        ["fois", "times", "x"]
            .iter()
            .any(|w| u.eq_ignore_ascii_case(w))
    };
    let first = parts.first()?;
    let digits = first
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(first.len());
    let (n, glued) = first.split_at(digits);
    let n: u32 = n.parse().ok().filter(|n| *n > 0)?;
    if unit(glued) {
        return Some((n, 1));
    }
    (glued.is_empty() && parts.get(1).is_some_and(|u| unit(u))).then_some((n, 2))
}

/// An end at the head of `parts` (`jusqu'à 18h`, `jusqu'a 18:30`, `until 18h30`, `till 9:00`,
/// with or without a space before `h`), the next such moment after `now`, and the words used.
pub(crate) fn end_of(parts: &[&str], now: i64, zone: &impl Zone) -> Option<(i64, usize)> {
    // Allocated: the word folded, a few letters (a typed apostrophe reads as a straight one).
    let word = parts.first()?.to_lowercase().replace('\u{2019}', "'");
    match word.as_str() {
        "until" | "till" | "jusqu'à" | "jusqu'a" | "jusqua" => {}
        w => {
            // `jusqu'à18h`, written without a space.
            let glued = w
                .strip_prefix("jusqu'à")
                .or_else(|| w.strip_prefix("jusqu'a"))?;
            return Some((at_time(glued, now, zone)?, 1));
        }
    }
    let one = parts.get(1)?;
    if let Some(at) = at_time(one, now, zone) {
        return Some((at, 2));
    }
    // `18 h`, `18 h 30`: the hour, then its unit apart.
    let two = parts.get(2).filter(|h| h.eq_ignore_ascii_case("h"))?;
    // Allocated: the time glued back, a few characters.
    let mut t = format!("{one}{two}");
    if let Some(m) = parts
        .get(3)
        .filter(|m| m.len() == 2 && m.parse::<u8>().is_ok())
    {
        t.push_str(m);
        return Some((at_time(&t, now, zone)?, 4));
    }
    Some((at_time(&t, now, zone)?, 3))
}

/// Local time `t` (`18:30`, `18h30`, `18h`, `9h`), the next such moment after `now`.
fn at_time(t: &str, now: i64, zone: &impl Zone) -> Option<i64> {
    // Allocated: the time folded, a few characters.
    let t = t.trim_end_matches(['.', ',', ';']).to_lowercase();
    let (h, m) = t.split_once([':', 'h'])?;
    let h: u32 = h.parse().ok()?;
    let m: u32 = if m.is_empty() { 0 } else { m.parse().ok()? };
    let time = chrono::NaiveTime::from_hms_opt(h, m, 0)?;
    let today = zone.local(now).date();
    match zone.utc(today.and_time(time)) {
        Some(at) if at > now => Some(at),
        _ => zone.utc(today.succ_opt()?.and_time(time)),
    }
}
