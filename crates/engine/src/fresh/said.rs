//! A fresh start's words, in French and in English (AGENTS.md §9), the same in every interface:
//! its action, its preview, why no brief came, and the links between the two conversations.

use std::borrow::Cow;

use crate::side::SideFailure;

/// The texts, as functions in the interface's language, and the same table by name for the
/// phone's page (`phone::web`).
macro_rules! said {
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

said! {
    fresh_action { fr: "Repartir à neuf avec l'essentiel", en: "Start fresh with the key points" }
    /// The preview's title, naming the conversation it starts from.
    fresh_title { fr: "Les points clés de « {title} »", en: "The key points of “{title}”" }
    fresh_writing { fr: "Préparation des points clés…", en: "Preparing the key points…" }
    fresh_hint {
        fr: "Modifie-les si tu veux : la nouvelle conversation s'ouvrira avec eux.",
        en: "Change them if you like: the new conversation opens with them.",
    }
    fresh_start { fr: "Commencer", en: "Start" }
    fresh_again { fr: "Réécrire", en: "Write again" }
    /// Over the new conversation's composer, and over the old one's.
    fresh_from { fr: "Reprise de « {title} »", en: "Carries on from “{title}”" }
    fresh_next { fr: "Suite dans « {title} »", en: "Continued in “{title}”" }
    fresh_untitled { fr: "Nouvelle conversation", en: "New conversation" }
    /// The new conversation's title, made at once from the old one's (no model call).
    fresh_named { fr: "Suite : {title}", en: "Continued: {title}" }
    /// The palette's ways to the two.
    fresh_open_from { fr: "Ouvrir la conversation d'origine", en: "Open the original conversation" }
    fresh_open_next { fr: "Ouvrir la suite", en: "Open the continuation" }
    /// The head of the note that opens the new conversation, as the interfaces show it.
    fresh_note_head { fr: "Points clés de « {title} »", en: "Key points of “{title}”" }
    /// Why no brief came, where the side question's words would not fit.
    fresh_refused { fr: "Le modèle n'a pas écrit les points clés.", en: "The model did not write the key points." }
    fresh_limit {
        fr: "Ce modèle a atteint sa limite d'usage : réécris plus tard, ou change de modèle dans la conversation.",
        en: "This model reached its usage limit: write again later, or change the conversation's model.",
    }
    fresh_limit_at {
        fr: "Ce modèle a atteint sa limite d'usage jusqu'à {at} : réécris alors, ou change de modèle dans la conversation.",
        en: "This model reached its usage limit until {at}: write again then, or change the conversation's model.",
    }
    fresh_down { fr: "Pas de réponse pour le moment : réécris dans un instant.", en: "No answer for now: write again in a moment." }
}

/// The title of a conversation that carries on from one titled `old`, in the interface's language:
/// `old` with the head that says so, once (a continuation of a continuation keeps one head, in
/// either language). An untitled one gives none: the new conversation is titled as any other.
pub fn named(old: &str) -> String {
    let mut old = old.trim();
    for (_, fr, en) in WORDS.iter().filter(|(name, ..)| *name == "fresh_named") {
        for head in [fr, en].map(|w| w.trim_end_matches("{title}")) {
            old = old.strip_prefix(head).map_or(old, str::trim_start);
        }
    }
    if old.is_empty() {
        return String::new();
    }
    // Allocated: the title, kept by the conversation.
    fresh_named().replace("{title}", old)
}

/// Why no brief came, as the preview says it: the side question's words where they fit (a
/// connector, a sign-in, a key's credit), the brief's own otherwise.
pub fn why(f: &SideFailure) -> Cow<'static, str> {
    match f {
        SideFailure::Limit(Some(at)) => match chrono::DateTime::from_timestamp_millis(*at) {
            Some(t) => {
                // Allocated: the time said, once per drawing of the failure.
                let at = t.with_timezone(&chrono::Local).format("%H:%M").to_string();
                Cow::Owned(fresh_limit_at().replace("{at}", &at))
            }
            None => Cow::Borrowed(fresh_limit()),
        },
        SideFailure::Limit(None) => Cow::Borrowed(fresh_limit()),
        SideFailure::Refused(words) if !words.trim().is_empty() => {
            Cow::Owned(crate::words::plain(words.trim()))
        }
        SideFailure::Refused(_) => Cow::Borrowed(fresh_refused()),
        SideFailure::Down => Cow::Borrowed(fresh_down()),
        other => crate::side::said::why(other),
    }
}
