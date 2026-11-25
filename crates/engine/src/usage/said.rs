//! The Usage page's words, the same in every front end (AGENTS.md §9: both languages): a
//! window's name, what is left, the pace of the week, a key's spending, the banked resets.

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

/// The windows a provider names, in full, by their name (the phone's page has them too); the
/// others are told from their name (`window`).
pub const WINDOWS: &[(&str, &str, &str)] = &[
    ("five_hour", "5 heures", "5 hours"),
    ("seven_day", "7 jours", "7 days"),
    ("seven_day_opus", "Opus, 7 jours", "Opus, 7 days"),
    ("seven_day_sonnet", "Sonnet, 7 jours", "Sonnet, 7 days"),
    // A Google account's groups (`usage::whole`).
    ("five_hour_gemini", "Gemini, 5 heures", "Gemini, 5 hours"),
    ("seven_day_gemini", "Gemini, 7 jours", "Gemini, 7 days"),
    (
        "five_hour_3p",
        "Claude et GPT, 5 heures",
        "Claude and GPT, 5 hours",
    ),
    (
        "seven_day_3p",
        "Claude et GPT, 7 jours",
        "Claude and GPT, 7 days",
    ),
    ("overage", "Usage en plus", "Extra usage"),
    ("limit", "Limite", "Limit"),
];

/// What finds the page in a palette, besides its name: words in French and in English, without
/// accents (as the palettes fold what is typed).
pub const FOUND_BY: &str = "utilisation limites limits restant left quota fenetres windows 5 heures hours 7 jours days reset reinitialisation depense spend mois month";

words! {
    /// The page's name: its button at the foot of the list, its title, the palette.
    title { fr: "Usage", en: "Usage" }
    /// The windows a name tells (`window`): a model's week, a model's limit, a length.
    window_week { fr: "{model}, 7 jours", en: "{model}, 7 days" }
    window_limit { fr: "Limite, {model}", en: "Limit, {model}" }
    window_days { fr: "{n} jours", en: "{n} days" }
    window_hours { fr: "{n} heures", en: "{n} hours" }
    window_minutes { fr: "{n} min", en: "{n} min" }
    /// What a window has left, and how much is used.
    left { fr: "{left} % restants", en: "{left}% left" }
    resets_in { fr: "réinitialisé dans {in}", en: "resets in {in}" }
    /// What a window has used, and when it is reset, as the model list's accounts say it
    /// (`reset_when`).
    used_reset { fr: "{used} % utilisés, réinitialisé {when}", en: "{used}% used, resets {when}" }
    reset_today { fr: "à {t}", en: "at {t}" }
    reset_tomorrow { fr: "demain à {t}", en: "tomorrow at {t}" }
    reset_day { fr: "{day} {n} à {t}", en: "{day} {n} at {t}" }
    /// The week's pace (`pace`): where the use is headed, and a week used faster than it goes.
    pace_left { fr: "À ce rythme : {left} % restants au reset", en: "At this pace: {left}% left at the reset" }
    pace_out { fr: "À ce rythme : épuisé dans {in}", en: "At this pace: used up in {in}" }
    ahead { fr: "en avance", en: "ahead" }
    /// The account the conversation shown runs on.
    in_use { fr: "en cours", en: "in use" }
    /// No window told yet (an account not read since it was added).
    unread { fr: "Fenêtres pas encore lues", en: "Windows not read yet" }
    /// A key's spending.
    today { fr: "Aujourd'hui", en: "Today" }
    month { fr: "Ce mois-ci", en: "This month" }
    fast_share { fr: "dont {fast} en rapide", en: "{fast} of it fast" }
    tokens_today { fr: "{tokens} tokens aujourd'hui", en: "{tokens} tokens today" }
    nothing_today { fr: "Rien d'utilisé aujourd'hui", en: "Nothing used today" }
    /// No account and no key: what to do.
    empty {
        fr: "Les comptes et les clés de tes connecteurs s'afficheront ici, avec ce qu'il leur reste.",
        en: "Your connectors' accounts and keys will show here, with what they have left.",
    }
    add_connector { fr: "Ajouter un connecteur", en: "Add a connector" }
    /// A ChatGPT account's banked resets (docs/CONNECTORS.md §3).
    resets_one { fr: "1 reset en réserve", en: "1 banked reset" }
    resets_many { fr: "{n} resets en réserve", en: "{n} banked resets" }
    use_reset { fr: "Utiliser un reset", en: "Use a reset" }
    /// The countdown before a reset is spent, with "Undo".
    reset_soon { fr: "Un reset de {name} va être utilisé", en: "A reset of {name} is about to be used" }
    reset_soon_in { fr: "Reset de {name} dans {s} s", en: "Reset of {name} in {s} s" }
    /// What spending it came to.
    reset_done { fr: "Limites de {name} réinitialisées", en: "{name}'s limits were reset" }
    reset_nothing {
        fr: "Rien à réinitialiser sur {name} : le reset est gardé",
        en: "Nothing to reset on {name}: the reset was kept",
    }
    reset_none { fr: "Plus de reset en réserve sur {name}", en: "No banked reset left on {name}" }
    reset_already { fr: "Limites de {name} réinitialisées", en: "{name}'s limits were reset" }
    reset_failed {
        fr: "Le reset de {name} n'a pas pu être utilisé : {why}",
        en: "The reset of {name} could not be used: {why}",
    }
    /// The automatic switch's moves of the day (docs/CONNECTORS.md §4), one line each.
    moves_title { fr: "Bascules d'aujourd'hui", en: "Today's switches" }
    moved { fr: "{at}, de {from} à {to} : {why}", en: "{at}, from {from} to {to}: {why}" }
}

/// The automatic switch's moves of the day, across every connector, the latest first: one line
/// each, its time on the machine's clock, the connectors by their names, why in a1pa's words.
pub fn moves(views: &[crate::ConnectorView]) -> Vec<String> {
    fn name<'a>(views: &'a [crate::ConnectorView], id: &'a str) -> &'a str {
        views
            .iter()
            .find(|v| v.config.id == id)
            .map_or(id, |v| v.config.name.as_str())
    }
    let today = crate::usage::today();
    // Allocated: the day's moves, a few, once per drawing of the page.
    let mut all: Vec<(i64, &str, &crate::usage::Moved)> = views
        .iter()
        .filter(|v| v.usage.day == today)
        .flat_map(|v| {
            v.usage
                .today_moves
                .iter()
                .map(|m| (m.0, v.config.id.as_str(), m))
        })
        .collect();
    all.sort_by_key(|(at, _, _)| std::cmp::Reverse(*at));
    all.into_iter()
        .map(|(at, from, m)| {
            let at = chrono::DateTime::from_timestamp_millis(at)
                .map(|t| t.with_timezone(&chrono::Local).format("%H:%M").to_string())
                .unwrap_or_default();
            // Allocated: the line, once per move drawn.
            moved()
                .replace("{at}", &at)
                .replace("{from}", name(views, from))
                .replace("{to}", name(views, &m.1))
                .replace("{why}", &crate::marks::switch_why(&m.2))
        })
        .collect()
}

/// "1 banked reset", "3 banked resets".
pub fn resets(n: u32) -> String {
    match n {
        1 => resets_one().to_string(),
        n => resets_many().replace("{n}", &n.to_string()),
    }
}

/// What spending a reset of `name` came to, in one line.
pub fn reset_said(name: &str, said: &crate::resets::ResetSaid) -> String {
    use alpaa_connectors::ResetOutcome;
    let text = match said {
        Ok(ResetOutcome::Reset) => reset_done(),
        Ok(ResetOutcome::NothingToReset) => reset_nothing(),
        Ok(ResetOutcome::NoCredit) => reset_none(),
        Ok(ResetOutcome::AlreadyRedeemed) => reset_already(),
        Err(why) => {
            return reset_failed()
                .replace("{name}", name)
                .replace("{why}", &crate::words::plain(why));
        }
    };
    text.replace("{name}", name)
}

/// A window, by the name its provider gives it, in full: "5 heures", "7 jours", "Opus, 7 jours",
/// a length in minutes as a length.
pub fn window(name: &str) -> String {
    if let Some((_, f, e)) = WINDOWS.iter().find(|(n, _, _)| *n == name) {
        return if current() == Lang::Fr { f } else { e }.to_string();
    }
    // Owned: the name is built from the model's (a model's week, a model's limit) or a length.
    if let Some(model) = name.strip_prefix("seven_day_overage_included:") {
        return window_week().replace("{model}", &crate::connect::model_label(model, model));
    }
    if let Some(model) = name.strip_prefix("limit:") {
        return window_limit().replace("{model}", &crate::connect::model_label(model, model));
    }
    match name
        .strip_suffix("_minutes")
        .and_then(|m| m.parse::<i64>().ok())
    {
        Some(m) if m % 1440 == 0 => window_days().replace("{n}", &(m / 1440).to_string()),
        Some(m) if m % 60 == 0 => window_hours().replace("{n}", &(m / 60).to_string()),
        Some(m) => window_minutes().replace("{n}", &m.to_string()),
        None => name.replace('_', " "),
    }
}

/// When a window is reset (`at`, ms since the epoch), on the machine's clock: "at 14:30" today,
/// "tomorrow at 09:00", else "Thursday 26 at 14:00". Allocated: drawn where it is made.
pub fn reset_when(at: i64, now: i64) -> String {
    let local = |ms: i64| {
        chrono::DateTime::from_timestamp_millis(ms)
            .map(|t| t.with_timezone(&chrono::Local).naive_local())
    };
    match (local(at), local(now)) {
        (Some(at), Some(now)) => when(at, now.date()),
        // Past what a clock can say: never a window's reset.
        _ => String::new(),
    }
}

fn when(at: chrono::NaiveDateTime, today: chrono::NaiveDate) -> String {
    use chrono::Datelike;
    // Allocated: the time said, put in the words below.
    let t = at.format("%H:%M").to_string();
    let days = (at.date() - today).num_days();
    match days {
        ..=0 => reset_today().replace("{t}", &t),
        1 => reset_tomorrow().replace("{t}", &t),
        _ => reset_day()
            .replace(
                "{day}",
                crate::schedules::said::day_name(at.weekday().num_days_from_sunday() as usize),
            )
            .replace("{n}", &at.day().to_string())
            .replace("{t}", &t),
    }
}

#[cfg(test)]
mod tests {
    /// A reset today says its time; tomorrow, the word and its time; further, its day of the
    /// week and of the month.
    #[test]
    fn a_reset_is_said_by_its_day_and_time() {
        use chrono::Datelike;
        // This thread's language only: the tests beside it keep theirs.
        let before = crate::lang::tests_here(Some(crate::lang::Lang::Fr));
        let today = chrono::NaiveDate::from_ymd_opt(2026, 11, 19).unwrap();
        let at = |d: u32, h: u32, m: u32| today.with_day(d).unwrap().and_hms_opt(h, m, 0).unwrap();
        let said = [
            super::when(at(19, 14, 30), today),
            super::when(at(20, 9, 5), today),
            super::when(at(26, 14, 0), today),
        ];
        crate::lang::tests_here(before);
        assert_eq!(said, ["à 14:30", "demain à 09:05", "jeudi 26 à 14:00"]);
    }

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
        for (name, fr, en) in super::TEXTS.iter().chain(super::WINDOWS) {
            assert!(!fr.is_empty() && !en.is_empty(), "{name}");
            assert_eq!(holes(fr), holes(en), "{name}");
        }
    }
}
