//! A fork's words, in French and in English (AGENTS.md §9), the same in the window and the
//! terminal: its actions, its title, and why none was made.

/// The fork's title, in each language: also the heads a fork of a fork drops.
const NAMED_FR: &str = "Fork : {title}";
const NAMED_EN: &str = "Fork: {title}";

crate::texts! {
    /// The palette's and the list menu's action, on the conversation as it stands.
    fork_action { fr: "Forker la conversation", en: "Fork the conversation" }
    /// A message's action: the fork keeps the messages up to that one, included.
    fork_through { fr: "Forker jusqu'à ce message", en: "Fork up to this message" }
    /// The fork's title, made at once from the original's (no model call).
    fork_named { fr: NAMED_FR, en: NAMED_EN }
    /// The notice once the fork opened, with Undo.
    fork_made { fr: "Conversation forkée", en: "Conversation forked" }
    fork_made_many { fr: "{n} conversations forkées", en: "{n} conversations forked" }
    fork_failed {
        fr: "La conversation n'a pas pu être forkée. Réessaie dans un instant.",
        en: "The conversation could not be forked. Try again in a moment.",
    }
}

/// The title of a fork of a conversation titled `old`, in the interface's language: `old` with
/// the head that says so, once (a fork of a fork keeps one head, in either language). An
/// untitled one gives none: the fork is titled as any other conversation.
pub fn named(old: &str) -> String {
    let mut old = old.trim();
    let heads = [NAMED_FR, NAMED_EN].map(|w| w.trim_end_matches("{title}"));
    while let Some(rest) = heads.iter().find_map(|h| old.strip_prefix(h)) {
        old = rest.trim_start();
    }
    if old.is_empty() {
        return String::new();
    }
    // Allocated: the title, kept by the conversation.
    fork_named().replace("{title}", old)
}

#[cfg(test)]
mod tests {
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
        for (name, fr, en) in super::ALL {
            assert_eq!(holes(fr), holes(en), "{name}");
        }
    }

    /// A fork of a fork keeps one head, whatever the language it was made in.
    #[test]
    fn a_fork_title_says_it_once() {
        let named = super::named("Fork: Fork : Plan");
        assert!(
            named.ends_with("Plan") && named.matches("Fork").count() == 1,
            "{named}"
        );
        assert_eq!(super::named("  "), "");
    }
}
