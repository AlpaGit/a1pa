//! What the interfaces say on a coding agent's approval card (docs/CONNECTORS.md §6.3), in the
//! interface's language (AGENTS.md §9), the same in the window, the terminal and the phone's page.

/// The texts as functions in the interface's language, and the same table by name for the
/// phone's page (`phone::web`).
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
    /// Under the card the keys answer: a message the user writes answers it too, declined (the
    /// request refused, the message in the same turn); several cards shown, all of them.
    approval_instead {
        fr: "Ou écris ce que l'agent doit faire à la place : ton message refuse la demande et part dans ce tour.",
        en: "Or write what the agent should do instead: your message declines the request and goes in this turn.",
    }
    approval_instead_many {
        fr: "Ou écris ce que l'agent doit faire à la place : ton message refuse ces demandes et part dans ce tour.",
        en: "Or write what the agent should do instead: your message declines these requests and goes in this turn.",
    }
    /// What allowing it for the turn covers until the call ends (`Covers`): the agent's own
    /// patterns, every request of its tool, or every request of its need.
    approval_turn_patterns { fr: "Pour tout ce tour : {patterns}", en: "For this whole turn: {patterns}" }
    approval_turn_tool { fr: "Pour tout ce tour : chaque demande de l'outil {tool}", en: "For this whole turn: every request of the {tool} tool" }
    approval_turn_command { fr: "Pour tout ce tour : toutes les commandes", en: "For this whole turn: every command" }
    approval_turn_edit { fr: "Pour tout ce tour : toutes les modifications de fichiers", en: "For this whole turn: every file change" }
    approval_turn_read { fr: "Pour tout ce tour : toutes les lectures hors des dossiers", en: "For this whole turn: every read outside the folders" }
    approval_turn_other { fr: "Pour tout ce tour : toutes les demandes de ce genre", en: "For this whole turn: every request of this kind" }
}

/// What allowing `a` for the turn covers, in the interface's language, for its card; None when
/// a1pa does not know it (`Covers::Unknown`): the card then claims nothing.
pub fn covers(a: &alpaa_core::Approval) -> Option<std::borrow::Cow<'static, str>> {
    use alpaa_core::{Covers, Need};
    use std::borrow::Cow;
    Some(match &a.covers {
        Covers::Unknown => return None,
        // Owned: the card's line with the agent's own words in it, once per drawing.
        Covers::Patterns(p) => {
            Cow::Owned(approval_turn_patterns().replace("{patterns}", &p.join(", ")))
        }
        // Owned: the same, with the tool's name.
        Covers::Tool => Cow::Owned(approval_turn_tool().replace("{tool}", &a.tool)),
        Covers::Need => Cow::Borrowed(match a.need {
            Need::Command => approval_turn_command(),
            Need::Edit => approval_turn_edit(),
            Need::Read => approval_turn_read(),
            Need::Other => approval_turn_other(),
        }),
    })
}

#[cfg(test)]
mod tests {
    use alpaa_core::{Approval, Covers, Need};

    /// The card says what the turn's leave covers when a1pa knows it, the agent's patterns as
    /// it writes them, and nothing when it does not.
    #[test]
    fn the_turns_leave_says_what_it_covers() {
        crate::lang::set(crate::lang::Lang::En);
        let mut a = Approval {
            id: "1".into(),
            need: Need::Command,
            tool: "Bash".into(),
            what: "git tag one".into(),
            why: None,
            input: serde_json::Value::Null,
            covers: Covers::Patterns(vec!["git tag *".into(), "Read(//d/work/**)".into()]),
        };
        let said = super::covers(&a).expect("a line");
        assert!(said.ends_with("git tag *, Read(//d/work/**)"), "{said}");
        a.covers = Covers::Unknown;
        assert_eq!(super::covers(&a), None);
    }

    #[test]
    fn every_word_has_the_same_holes_in_both_languages() {
        let holes = |s: &'static str| -> Vec<&'static str> {
            s.split('{')
                .skip(1)
                .filter_map(|r| r.split('}').next())
                .collect()
        };
        for (name, fr, en) in super::WORDS {
            assert_eq!(holes(fr), holes(en), "{name}");
        }
    }
}
