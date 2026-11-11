//! A side question's words, in French and in English (AGENTS.md §9), the same in every
//! interface: its dialog, its states, and why a question got no answer.

use std::borrow::Cow;

use super::SideFailure;

crate::texts! {
    side_title { fr: "Question à côté", en: "Side question" }
    side_empty {
        fr: "Pose une question à côté de la conversation : elle n'en garde rien, sauf si tu ramènes la réponse.",
        en: "Ask a question beside the conversation: it keeps nothing of it, unless you bring the answer back.",
    }
    side_placeholder { fr: "Ta question…", en: "Your question…" }
    side_settling { fr: "Lecture de la conversation…", en: "Reading the conversation…" }
    side_answering { fr: "Réponse en cours…", en: "Answering…" }
    side_stop { fr: "Arrêter", en: "Stop" }
    side_bring { fr: "Ramener dans la conversation", en: "Bring back to the conversation" }
    side_clear { fr: "Effacer", en: "Clear" }
    side_cleared { fr: "Question à côté effacée", en: "Side question cleared" }
    side_cleared_many { fr: "{n} questions à côté effacées", en: "{n} side questions cleared" }
    side_no_connector { fr: "Aucun connecteur ne peut répondre : ajoutes-en un dans les réglages.", en: "No connector can answer: add one in the settings." }
    side_limit { fr: "Ce modèle a atteint sa limite d'usage : choisis-en un autre, ou redemande plus tard.", en: "This model reached its usage limit: pick another, or ask again later." }
    side_limit_at { fr: "Ce modèle a atteint sa limite d'usage jusqu'à {at} : choisis-en un autre, ou redemande alors.", en: "This model reached its usage limit until {at}: pick another, or ask again then." }
    side_settings { fr: "Réglages", en: "Settings" }
    side_signed_out { fr: "{name} est déconnecté : reconnecte-le, puis redemande.", en: "{name} is signed out: sign in again, then ask again." }
    side_credit { fr: "La clé de {name} n'a plus de crédit.", en: "{name}'s key is out of credit." }
    side_refused { fr: "Le modèle n'a pas répondu à cette question.", en: "The model did not answer this question." }
    side_down { fr: "Pas de réponse pour le moment : redemande dans un instant.", en: "No answer for now: ask again in a moment." }
}

/// Why a question got no answer, as the dialog says it: when a limit lifts (local time), the
/// provider's own words for a refusal that has some (made plain, `words::plain`).
pub fn why(f: &SideFailure) -> Cow<'static, str> {
    // The fixed sentences borrowed; the ones with a name, a time or words made when drawn.
    match f {
        SideFailure::NoConnector => Cow::Borrowed(side_no_connector()),
        SideFailure::Limit(Some(at)) => match chrono::DateTime::from_timestamp_millis(*at) {
            Some(t) => {
                let at = t.with_timezone(&chrono::Local).format("%H:%M").to_string();
                Cow::Owned(side_limit_at().replace("{at}", &at))
            }
            None => Cow::Borrowed(side_limit()),
        },
        SideFailure::Limit(None) => Cow::Borrowed(side_limit()),
        SideFailure::SignedOut(name) => Cow::Owned(side_signed_out().replace("{name}", name)),
        SideFailure::Credit(name) => Cow::Owned(side_credit().replace("{name}", name)),
        SideFailure::Refused(words) if !words.trim().is_empty() => {
            Cow::Owned(crate::words::plain(words.trim()))
        }
        SideFailure::Refused(_) => Cow::Borrowed(side_refused()),
        SideFailure::Down => Cow::Borrowed(side_down()),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn both_languages_carry_the_same_placeholders() {
        fn holes(s: &str) -> Vec<&str> {
            let mut v: Vec<&str> = s
                .split('{')
                .skip(1)
                .filter_map(|p| p.split_once('}').map(|(h, _)| h))
                .collect();
            v.sort_unstable();
            v
        }
        for (name, fr, en) in super::ALL {
            assert!(!fr.trim().is_empty() && !en.trim().is_empty(), "{name}");
            assert_eq!(holes(fr), holes(en), "{name}: placeholders differ");
        }
    }
}
