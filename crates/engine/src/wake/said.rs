//! What the interfaces say of wake-ups, in the interface's language: their line over the
//! composer, its "Stop", the notice after it, and why one asked for is not set. The same in every
//! interface.

use super::{Every, Refused, Wake};

/// The texts of wake-ups, as functions in the interface's language, and the same table by name
/// for the phone's page (`phone::web`).
macro_rules! words {
    ($($(#[$meta:meta])* $name:ident { fr: $fr:expr, en: $en:expr $(,)? })*) => {
        $(
            $(#[$meta])*
            pub fn $name() -> &'static str {
                match crate::lang::current() {
                    crate::lang::Lang::Fr => $fr,
                    crate::lang::Lang::En => $en,
                }
            }
        )*

        /// Every text by name, in French and in English.
        pub const WORDS: &[(&str, &str, &str)] = &[$((stringify!($name), $fr, $en)),*];
    };
}

words! {
    /// The line: `{name}` wakes the conversation `{every}` (with its end after it).
    wake_line { fr: "Réveil « {name} » {every}", en: "Wake-up “{name}” {every}" }
    wake_until { fr: ", jusqu'à {at}", en: ", until {at}" }
    wake_runs { fr: ", encore {n} fois", en: ", {n} more times" }
    wake_last { fr: ", une dernière fois", en: ", one last time" }
    /// After its line: the one that waits for the turn to end, the one that came late.
    wake_waiting { fr: " (à la fin du tour)", en: " (when the turn ends)" }
    wake_late { fr: " (manqué pendant la fermeture, parti à la réouverture)", en: " (missed while a1pa was closed, run when it opened)" }
    wake_minutes { fr: "toutes les {n} min", en: "every {n} min" }
    wake_minute { fr: "chaque minute", en: "every minute" }
    wake_hour { fr: "toutes les heures", en: "every hour" }
    wake_hours { fr: "toutes les {n} h", en: "every {n} h" }
    wake_day { fr: "chaque jour", en: "every day" }
    wake_days { fr: "tous les {n} jours", en: "every {n} days" }
    wake_cron { fr: "selon « {line} »", en: "on “{line}”" }
    /// Its line's action, and the notice after it.
    wake_stop { fr: "Arrêter", en: "Stop" }
    wake_stop_entry_plain { fr: "Arrêter le réveil", en: "Stop the wake-up" }
    /// A palette entry: stop wake-up `{name}` of the conversation shown.
    wake_stop_entry { fr: "Arrêter le réveil « {name} »", en: "Stop the wake-up “{name}”" }
    wake_stopped { fr: "Réveil arrêté", en: "Wake-up stopped" }
    wakes_stopped_many { fr: "{n} réveils arrêtés", en: "{n} wake-ups stopped" }
    /// Why one the user asked for (`/wake`) is not set.
    wake_no_name { fr: "Donne un nom au réveil.", en: "Give the wake-up a name." }
    wake_no_text { fr: "Écris ce que le réveil doit demander.", en: "Write what the wake-up should ask." }
    wake_bad_cadence {
        fr: "Écris d'abord une cadence (10 min, 2 h, chaque jour, ou une ligne cron de cinq champs), puis la consigne.",
        en: "Start with a cadence (10m, 2h, every day, or a cron line of five fields), then the instruction."
    }
    wake_never { fr: "Ce réveil ne viendrait jamais.", en: "That wake-up would never come." }
    wake_gone { fr: "Cette conversation n'est plus là.", en: "That conversation is gone." }
}

/// Why a wake-up the user asked for is not set.
pub fn refused(why: &Refused) -> &'static str {
    match why {
        Refused::NoName => wake_no_name(),
        Refused::NoText => wake_no_text(),
        Refused::Cadence => wake_bad_cadence(),
        Refused::Never => wake_never(),
        Refused::NoChat => wake_gone(),
    }
}

/// A cadence in the interface's words. Allocated: drawn where it is made.
pub fn every(e: &Every) -> String {
    let n = |text: &str, n: u32| text.replace("{n}", &n.to_string());
    match e {
        Every::Minutes(m) if m % (60 * 24) == 0 => match m / (60 * 24) {
            1 => wake_day().to_string(),
            d => n(wake_days(), d),
        },
        Every::Minutes(m) if m % 60 == 0 => match m / 60 {
            1 => wake_hour().to_string(),
            h => n(wake_hours(), h),
        },
        Every::Minutes(1) => wake_minute().to_string(),
        Every::Minutes(m) => n(wake_minutes(), *m),
        Every::Cron(line) => wake_cron().replace("{line}", line),
    }
}

/// A moment as a wake-up's line says it: its time today, else its date and time. Allocated:
/// drawn where it is made.
pub fn moment(at: i64) -> String {
    use super::cadence::Zone as _;
    let zone = super::cadence::System;
    let t = zone.local(at);
    if t.date() == zone.local(crate::conversations::now_ms()).date() {
        t.format("%H:%M").to_string()
    } else {
        t.format("%d/%m %H:%M").to_string()
    }
}

/// Wake-up `w`'s line over the composer: its name, cadence and end, and whether it waits for
/// the turn or came late; `at` writes a moment as the interface does (a time, a date and time).
/// Allocated: drawn where it is made.
pub fn line(w: &Wake, at: impl Fn(i64) -> String) -> String {
    let mut s = wake_line()
        .replace("{name}", &w.name)
        .replace("{every}", &every(&w.every));
    if let Some(u) = w.until {
        s.push_str(&wake_until().replace("{at}", &at(u)));
    }
    match w.left {
        Some(1) => s.push_str(wake_last()),
        Some(n) => s.push_str(&wake_runs().replace("{n}", &n.to_string())),
        None => {}
    }
    if w.waiting {
        s.push_str(wake_waiting());
    } else if w.late {
        s.push_str(wake_late());
    }
    s
}
