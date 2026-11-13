//! The Analytics' words, the same in every front end (AGENTS.md §9: both languages).

use super::{DayNo, Grouping, date, weekday};
use crate::lang::{Lang, current};

/// The texts, as functions in the interface's language, and the same table by name.
macro_rules! words {
    ($($(#[$meta:meta])* $name:ident { fr: $fr:expr, en: $en:expr $(,)? })*) => {
        $(
            $(#[$meta])*
            pub fn $name() -> &'static str {
                match current() {
                    Lang::Fr => $fr,
                    Lang::En => $en,
                }
            }
        )*

        /// Every text by name, in French and in English, for the phone's page (`phone::web`).
        pub const TEXTS: &[(&str, &str, &str)] = &[$((stringify!($name), $fr, $en)),*];
    };
}

/// What finds the page in a palette, besides its name: words in French and in English, without
/// accents (as the palettes fold what is typed).
pub const FOUND_BY: &str = "statistiques statistics consommation consumption tokens jetons historique history annee year jours days graphique chart cout cost depenses spending economie savings cache temps time agents build tests revues reviews relectures";

/// What the cache saved is said from a cent on, in micro-USD: less would read as nothing.
pub const SAVED_FROM: u64 = 10_000;

words! {
    /// The page's name: its button at the foot of the list, its title, the palette.
    title { fr: "Analytics", en: "Analytics" }
    grouping_days { fr: "Jours", en: "Days" }
    grouping_weeks { fr: "Semaines", en: "Weeks" }
    grouping_months { fr: "Mois", en: "Months" }
    /// The period shown before a cell is chosen.
    last_30 { fr: "30 derniers jours", en: "Last 30 days" }
    /// Back to it, once a cell is chosen.
    back_to_30 { fr: "Revenir aux 30 derniers jours", en: "Back to the last 30 days" }
    /// The parts of a day's tokens, as the chart stacks them.
    part_input { fr: "Entrée", en: "Input" }
    part_cache { fr: "Lu du cache", en: "Read from cache" }
    part_output { fr: "Sortie", en: "Output" }
    /// What the tokens went to.
    purpose_turns { fr: "Tours", en: "Turns" }
    purpose_summaries { fr: "Smart-Compact", en: "Smart-Compact" }
    purpose_other { fr: "Autres", en: "Other" }
    purpose_other_about {
        fr: "Titres, questions à côté, messages de commit",
        en: "Titles, side questions, commit messages",
    }
    by_model { fr: "Par modèle", en: "By model" }
    by_purpose { fr: "Ce qui a consommé", en: "What used them" }
    top { fr: "Conversations qui ont le plus consommé", en: "Conversations that used the most" }
    /// A conversation of the ranking that is in the trash, or gone.
    in_trash { fr: "dans la corbeille", en: "in the trash" }
    gone { fr: "Conversation retirée", en: "Removed conversation" }
    /// The grid's legend, at its two ends.
    less { fr: "Moins", en: "Less" }
    more { fr: "Plus", en: "More" }
    /// A count of tokens, and the year's.
    tokens_n { fr: "{n} tokens", en: "{n} tokens" }
    year_total { fr: "{n} tokens sur l'année", en: "{n} tokens this year" }
    /// A cell or a bar under the pointer or the keys.
    cell_tokens { fr: "{when} : {n} tokens", en: "{when}: {n} tokens" }
    cell_cost { fr: "{when} : {n} tokens, {cost}", en: "{when}: {n} tokens, {cost}" }
    cell_none { fr: "{when} : rien", en: "{when}: nothing" }
    /// A bar of the chart: its day, then its parts and their tokens.
    bar_line { fr: "{when} : {parts}", en: "{when}: {parts}" }
    /// A share of the whole.
    percent { fr: "{n} %", en: "{n}%" }
    /// The period's details, when nothing was used in it.
    nothing_then { fr: "Rien de consommé sur cette période.", en: "Nothing used in this period." }
    /// Before any call was ever counted.
    empty {
        fr: "Les tokens de chaque appel s'afficheront ici, jour par jour.",
        en: "Each call's tokens will show here, day by day.",
    }
    /// Only some of a period's tokens have a price (accounts and servers have none).
    some_unpriced { fr: "{cost} pour ce qui a un prix", en: "{cost} for what has a price" }
    /// What the cache saved in the period: under its cost.
    saved_by_cache {
        fr: "{cost} d'économie grâce au cache",
        en: "{cost} saved by the cache",
    }
    /// The same, for a model: under its row.
    saved { fr: "{cost} d'économie", en: "{cost} saved" }
    week_of { fr: "Semaine du {date}", en: "Week of {date}" }
    reading { fr: "Lecture…", en: "Reading…" }
    /// The reviews a1pa started after an agent's work in the period (`Reviews`): how many, the
    /// findings their reviewers counted, and those an answer took up by changing files.
    reviews_title { fr: "Revues adversariales", en: "Adversarial reviews" }
    reviews_started { fr: "Lancées", en: "Started" }
    reviews_findings { fr: "Points trouvés", en: "Findings" }
    reviews_addressed { fr: "Traités", en: "Addressed" }
    reviews_addressed_about {
        fr: "la réponse a modifié des fichiers",
        en: "the answer changed files",
    }
    /// What one conversation used, as the tally counted it (`Used`): the memory's inspector,
    /// the terminal's and the phone's context.
    used_tokens { fr: "Consommé : {n} tokens", en: "Used: {n} tokens" }
    used_cached { fr: "{n} lus depuis le cache", en: "{n} read from the cache" }
    used_none { fr: "Rien de consommé pour l'instant.", en: "Nothing used yet." }
    used_summaries { fr: "Résumés", en: "Summaries" }
    /// The conversations it started, and a1pa's reviews of its turns.
    used_subchats { fr: "Sous-conversations", en: "Sub-conversations" }
    used_reviews { fr: "Relectures", en: "Reviews" }
}

/// What a conversation took, in one line: its tokens, the share read from the cache where a
/// cache was used, and its cost (`cost`, the interface's way to say micro-USD) where a call had a
/// price, said as the cost of what has one when other calls had none; nothing used says so.
pub fn used(t: &super::Used, cost: impl Fn(u64) -> String) -> String {
    let n = t.total.tokens.total();
    if n == 0 && t.total.micros == 0 {
        return used_none().to_string();
    }
    // Allocated: the line said, a few dozen bytes, each time it is drawn.
    let mut out = used_tokens().replace("{n}", &tokens(n));
    if let Some(p) = t.cached_percent() {
        out.push_str(", ");
        let p = percent().replace("{n}", &p.to_string());
        out.push_str(&used_cached().replace("{n}", &p));
    }
    if t.priced {
        out.push_str(", ");
        match t.unpriced {
            true => out.push_str(&some_unpriced().replace("{cost}", &cost(t.total.micros))),
            false => out.push_str(&cost(t.total.micros)),
        }
    }
    out
}

/// Where a conversation's tokens went, in one line: its turns, its summaries, the rest, the
/// conversations it started and its reviews, those that took any ("Tours : 1,2 M, Résumés :
/// 80 k, Relectures : 40 k"). Empty when only its turns took any.
pub fn used_parts(t: &super::Used) -> String {
    let parts = [
        (purpose_turns(), t.turns),
        (used_summaries(), t.summaries),
        (purpose_other(), t.other),
        (used_subchats(), t.subchats),
        (used_reviews(), t.reviewers),
    ];
    if parts[1..].iter().all(|(_, s)| s.tokens.total() == 0) {
        return String::new();
    }
    let sep = match current() {
        Lang::Fr => " : ",
        Lang::En => ": ",
    };
    // Allocated: the line said, a few parts, each time it is drawn.
    let mut out = String::new();
    for (name, s) in parts.iter().filter(|(_, s)| s.tokens.total() > 0) {
        if !out.is_empty() {
            out.push_str(", ");
        }
        out.push_str(name);
        out.push_str(sep);
        out.push_str(&tokens(s.tokens.total()));
    }
    out
}

const MONTHS_FR: [&str; 12] = [
    "janvier",
    "février",
    "mars",
    "avril",
    "mai",
    "juin",
    "juillet",
    "août",
    "septembre",
    "octobre",
    "novembre",
    "décembre",
];
const MONTHS_EN: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];
/// The months' and the weekdays' short names, by name: the grid's labels, its days, and the
/// phone's year (`phone::web`, the same words), months from January, days from Monday.
pub const WORDS: &[(&str, &str, &str)] = &[
    ("month_0", "janv.", "Jan"),
    ("month_1", "févr.", "Feb"),
    ("month_2", "mars", "Mar"),
    ("month_3", "avr.", "Apr"),
    ("month_4", "mai", "May"),
    ("month_5", "juin", "Jun"),
    ("month_6", "juil.", "Jul"),
    ("month_7", "août", "Aug"),
    ("month_8", "sept.", "Sep"),
    ("month_9", "oct.", "Oct"),
    ("month_10", "nov.", "Nov"),
    ("month_11", "déc.", "Dec"),
    ("weekday_0", "lun.", "Mon"),
    ("weekday_1", "mar.", "Tue"),
    ("weekday_2", "mer.", "Wed"),
    ("weekday_3", "jeu.", "Thu"),
    ("weekday_4", "ven.", "Fri"),
    ("weekday_5", "sam.", "Sat"),
    ("weekday_6", "dim.", "Sun"),
];

/// A short name of the table, in the interface's language (`at`: its place in `WORDS`).
fn short(at: usize) -> &'static str {
    let (_, fr, en) = WORDS[at];
    match current() {
        Lang::Fr => fr,
        Lang::En => en,
    }
}

/// A month's short name, as the grid's labels say it (`month0`: 0 for January).
pub fn month_short(month0: u32) -> &'static str {
    short((month0 % 12) as usize)
}

/// A day, short: "mar. 3 nov.", "Tue, Nov 3".
pub fn day(d: DayNo) -> String {
    use chrono::Datelike;
    let at = date(d);
    let (wd, m) = (weekday(d) as usize, at.month0() as usize);
    match current() {
        Lang::Fr => format!("{} {} {}", short(12 + wd), at.day(), short(m)),
        Lang::En => format!("{}, {} {}", short(12 + wd), short(m), at.day()),
    }
}

/// A day, in full for a title: "mardi 3 novembre 2026", "Tuesday, November 3, 2026".
fn day_long(d: DayNo) -> String {
    use chrono::Datelike;
    let at = date(d);
    let m = at.month0() as usize;
    match current() {
        Lang::Fr => format!(
            "{} {} {} {}",
            DAYS_FR_LONG[weekday(d) as usize],
            at.day(),
            MONTHS_FR[m],
            at.year()
        ),
        Lang::En => format!(
            "{}, {} {}, {}",
            DAYS_EN_LONG[weekday(d) as usize],
            MONTHS_EN[m],
            at.day(),
            at.year()
        ),
    }
}

const DAYS_FR_LONG: [&str; 7] = [
    "Lundi", "Mardi", "Mercredi", "Jeudi", "Vendredi", "Samedi", "Dimanche",
];
const DAYS_EN_LONG: [&str; 7] = [
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
    "Sunday",
];

/// A month and its year: "novembre 2026", "November 2026".
fn month_long(d: DayNo) -> String {
    use chrono::Datelike;
    let at = date(d);
    let m = at.month0() as usize;
    match current() {
        Lang::Fr => {
            // Capitalized at the head of a title.
            let name = MONTHS_FR[m];
            let mut c = name.chars();
            let first: String = c
                .next()
                .map(|f| f.to_uppercase().collect())
                .unwrap_or_default();
            format!("{first}{} {}", c.as_str(), at.year())
        }
        Lang::En => format!("{} {}", MONTHS_EN[m], at.year()),
    }
}

/// What a cell of the grid stands for, as its line says it: a day, a week, a month.
pub fn span(from: DayNo, grouping: Grouping) -> String {
    match grouping {
        Grouping::Days => day(from),
        Grouping::Weeks => week_of().replace("{date}", &day(from)),
        Grouping::Months => month_long(from),
    }
}

/// The title of a chosen period: a day in full, a week, a month; None: the last 30 days.
pub fn period(chosen: Option<(DayNo, DayNo)>, grouping: Grouping) -> String {
    match chosen {
        None => last_30().to_string(),
        Some((from, _)) if grouping == Grouping::Days => day_long(from),
        Some((from, _)) => span(from, grouping),
    }
}

/// A count of tokens, as people read it: `840`, `12,5 k`, `3,1 M`, `1,2 Md`.
pub fn tokens(n: u64) -> String {
    let fr = current() == Lang::Fr;
    let dec = |x: f64| {
        let t = format!("{x:.1}");
        if fr { t.replace('.', ",") } else { t }
    };
    match n {
        0..1_000 => n.to_string(),
        1_000..1_000_000 => format!("{} k", dec(n as f64 / 1e3)),
        1_000_000..1_000_000_000 => format!("{} M", dec(n as f64 / 1e6)),
        _ if fr => format!("{} Md", dec(n as f64 / 1e9)),
        _ => format!("{} B", dec(n as f64 / 1e9)),
    }
}

/// A count as people read it, its thousands apart: `1 043` in French, `1,043` in English.
pub fn count(n: u64) -> String {
    let sep = match current() {
        Lang::Fr => ' ',
        Lang::En => ',',
    };
    // Allocated: a few characters, once per count drawn.
    let digits = n.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (k, c) in digits.chars().enumerate() {
        if k > 0 && (digits.len() - k).is_multiple_of(3) {
            out.push(sep);
        }
        out.push(c);
    }
    out
}

/// A size in bytes as people read it: `512 o`, `1,5 Ko` in French, `1.5 KB` in English.
pub fn bytes(n: u64) -> String {
    let fr = current() == Lang::Fr;
    let units = if fr {
        ["o", "Ko", "Mo", "Go"]
    } else {
        ["B", "KB", "MB", "GB"]
    };
    let dec = |x: f64| {
        let t = format!("{x:.1}");
        if fr { t.replace('.', ",") } else { t }
    };
    match n {
        0..1_000 => format!("{n} {}", units[0]),
        1_000..1_000_000 => format!("{} {}", dec(n as f64 / 1e3), units[1]),
        1_000_000..1_000_000_000 => format!("{} {}", dec(n as f64 / 1e6), units[2]),
        _ => format!("{} {}", dec(n as f64 / 1e9), units[3]),
    }
}

/// The name of a grouping.
pub fn grouping(g: Grouping) -> &'static str {
    match g {
        Grouping::Days => grouping_days(),
        Grouping::Weeks => grouping_weeks(),
        Grouping::Months => grouping_months(),
    }
}

#[cfg(test)]
mod tests {
    /// Each text and name exists in both languages, with the same placeholders.
    #[test]
    fn both_languages_carry_the_same_placeholders() {
        let holes = |s: &str| {
            let mut v: Vec<String> = s
                .split('{')
                .skip(1)
                .filter_map(|p| p.split_once('}').map(|(h, _)| h.to_string()))
                .collect();
            v.sort();
            v
        };
        for (name, fr, en) in super::TEXTS.iter().chain(super::WORDS) {
            assert!(!fr.is_empty() && !en.is_empty(), "{name}");
            assert_eq!(holes(fr), holes(en), "{name}");
        }
    }
}
