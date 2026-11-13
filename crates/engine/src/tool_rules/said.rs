//! The rules kept in one tool, in words, in French and in English (AGENTS.md §9), the same in
//! every interface.

crate::texts! {
    /// One rule offered, in the palettes and the folder's menu: `{rule}` its heading.
    add_rule { fr: "Ajouter à AGENTS.md : {rule}", en: "Add to AGENTS.md: {rule}" }
    /// Every rule offered at once, `{n}` how many.
    add_rules { fr: "Ajouter les {n} règles à AGENTS.md", en: "Add the {n} rules to AGENTS.md" }
    /// What adding did, in the notice that offers Undo.
    added_one { fr: "1 règle ajoutée à AGENTS.md", en: "1 rule added to AGENTS.md" }
    /// The same for several, `{n}` how many.
    added_many { fr: "{n} règles ajoutées à AGENTS.md", en: "{n} rules added to AGENTS.md" }
    /// Several adds in the window's notice, counted.
    added_notices { fr: "Règles ajoutées", en: "Rules added" }
    /// The file could not be written, `{why}` the system's words.
    add_failed {
        fr: "AGENTS.md n'a pas pu être écrit : {why}",
        en: "AGENTS.md could not be written: {why}",
    }
    /// Undo found the file changed since: left as it is.
    undo_left {
        fr: "AGENTS.md a changé depuis : laissé tel quel",
        en: "AGENTS.md changed since: left as it is",
    }
}

/// What adding did, `n` rules.
pub fn added(n: usize) -> String {
    match n {
        // Owned: the notice keeps its words.
        1 => added_one().to_string(),
        n => added_many().replace("{n}", &n.to_string()),
    }
}

/// The entry that adds every rule, `n` of them.
pub fn add_all(n: usize) -> String {
    add_rules().replace("{n}", &n.to_string())
}

/// The entry that adds one rule, its heading in plain words (a memory's description may hold any
/// character; the file gets it as it is).
pub fn add_one(rule: &super::ToolRule) -> String {
    add_rule().replace("{rule}", &crate::words::plain(rule.heading()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every text has its two languages, with the same holes.
    #[test]
    fn both_languages_say_every_text() {
        fn holes(s: &str) -> Vec<&str> {
            let mut h: Vec<&str> = s
                .split('{')
                .skip(1)
                .filter_map(|p| p.split_once('}').map(|(n, _)| n))
                .collect();
            h.sort_unstable();
            h
        }
        for (name, fr, en) in ALL {
            assert!(!fr.is_empty() && !en.is_empty(), "{name}");
            assert_eq!(holes(fr), holes(en), "{name}");
        }
    }
}
