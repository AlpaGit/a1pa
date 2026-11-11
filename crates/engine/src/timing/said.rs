//! The words of an agent's time, the same in every front end (AGENTS.md §9: both languages).

use super::Part;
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

words! {
    /// The Analytics' part on it: its title.
    title { fr: "Temps des agents", en: "Agents' time" }
    part_build { fr: "Build et tests", en: "Build and tests" }
    part_code { fr: "Écrire du code", en: "Writing code" }
    part_read { fr: "Lire et chercher", en: "Reading and searching" }
    part_other { fr: "Autres commandes", en: "Other commands" }
    part_think { fr: "Réfléchir et répondre", en: "Thinking and answering" }
    /// The period's whole time, by its bar.
    total { fr: "{time} au total", en: "{time} in all" }
    /// A period in which no agent worked.
    nothing { fr: "Aucun temps d'agent sur cette période.", en: "No agent time in this period." }
    /// The two orders of the conversations' ranking.
    rank_tokens { fr: "Tokens", en: "Tokens" }
    rank_build { fr: "Build et tests", en: "Build and tests" }
    /// The ranking's title, in the order by build and tests.
    top_build {
        fr: "Conversations qui ont passé le plus de temps en build et tests",
        en: "Conversations that spent the most time building and testing",
    }
    /// That order, when no conversation built anything in the period.
    none_built {
        fr: "Aucune conversation n'a lancé de build ni de tests sur cette période.",
        en: "No conversation built or ran tests in this period.",
    }
    /// A part and its time, said in a row's name for a screen reader (the phone's page).
    part_time { fr: "{part} {time}", en: "{part} {time}" }
    /// The palette's two orders of the Analytics' ranking.
    palette_by_build {
        fr: "Analytics : classer par temps en build et tests",
        en: "Analytics: rank by time in build and tests",
    }
    palette_by_tokens {
        fr: "Analytics : classer par tokens",
        en: "Analytics: rank by tokens",
    }
}

/// A part's name.
pub fn part(p: Part) -> &'static str {
    match p {
        Part::Build => part_build(),
        Part::Code => part_code(),
        Part::Read => part_read(),
        Part::Other => part_other(),
        Part::Think => part_think(),
    }
}

/// A time as the Analytics say it: "8 s", "12 min", "3 h 05" (less than a second: "< 1 s").
pub fn duration(ms: u64) -> String {
    let s = (ms + 500) / 1000;
    let m = (s + 30) / 60;
    // A few characters, made for a line or a row.
    match (s, m) {
        (0, _) if ms > 0 => "< 1 s".to_string(),
        (0..60, _) => format!("{s} s"),
        (_, 0..60) => format!("{m} min"),
        _ => format!("{} h {:02}", m / 60, m % 60),
    }
}

#[cfg(test)]
mod tests {
    /// Each text exists in both languages, with the same placeholders; a time reads in seconds,
    /// minutes, then hours and minutes.
    #[test]
    fn both_languages_and_times() {
        let holes = |s: &str| {
            let mut v: Vec<String> = s
                .split('{')
                .skip(1)
                .filter_map(|p| p.split_once('}').map(|(h, _)| h.to_string()))
                .collect();
            v.sort();
            v
        };
        for (name, fr, en) in super::TEXTS {
            assert!(!fr.is_empty() && !en.is_empty(), "{name}");
            assert_eq!(holes(fr), holes(en), "{name}");
        }
        assert_eq!(super::duration(0), "0 s");
        assert_eq!(super::duration(300), "< 1 s");
        assert_eq!(super::duration(8_400), "8 s");
        assert_eq!(super::duration(12 * 60_000 + 20_000), "12 min");
        assert_eq!(super::duration(3 * 3_600_000 + 5 * 60_000), "3 h 05");
    }
}
