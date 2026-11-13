//! The words of what is left to do, in French and in English (AGENTS.md §9), the same in each
//! interface.

/// The texts of this module, as functions in the interface's language, and the same table by
/// name.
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
    /// The list's head, in the git panel, the palettes and the terminal's dialog.
    title { fr: "Reste à faire", en: "Left to do" }
    title_count { fr: "Reste à faire ({n})", en: "Left to do ({n})" }
    /// The count beside the folder chip, and what it is about.
    count { fr: "{n} à faire", en: "{n} to do" }
    count_tip {
        fr: "Ce que les agents ont laissé en attente dans les dossiers de cette conversation (marques TEMP)",
        en: "What agents left waiting in this conversation's folders (TEMP markers)",
    }
    /// What a marker waits for, after its words.
    waits { fr: "attend : {what}", en: "waits for: {what}" }
    /// Its two actions.
    copy_place { fr: "Copier l'emplacement", en: "Copy the place" }
    open { fr: "Ouvrir dans l'éditeur", en: "Open in the editor" }
    copied { fr: "Emplacement copié", en: "Place copied" }
    /// The editor did not start: its name, and its words when it said some.
    not_opened { fr: "{name} ne s'est pas ouvert", en: "{name} did not open" }
    not_opened_why { fr: "{name} ne s'est pas ouvert : {why}", en: "{name} did not open: {why}" }
    /// The markers past those a1pa keeps.
    more { fr: "et {n} de plus", en: "and {n} more" }
    /// The terminal's dialog: its keys.
    keys { fr: "Entrée ouvre, C copie l'emplacement", en: "Enter opens, C copies the place" }
}

/// The line said when the editor `name` did not start, with its words (`why`) when it said some.
/// Allocated: one line, once per editor that did not start.
pub fn not_opened_line(name: &str, why: &str) -> String {
    match why.trim() {
        "" => not_opened().replace("{name}", name),
        why => not_opened_why()
            .replace("{name}", name)
            .replace("{why}", why),
    }
}

/// `{n}` and `{what}` filled. Allocated: one short line, where it is drawn.
pub fn fill(text: &str, n: usize, what: &str) -> String {
    text.replace("{n}", &n.to_string()).replace("{what}", what)
}

#[cfg(test)]
mod tests {
    #[test]
    fn both_languages_carry_the_same_placeholders() {
        let holes = |s: &str| -> Vec<String> {
            s.split('{')
                .skip(1)
                .filter_map(|r| r.split('}').next().map(str::to_string))
                .collect()
        };
        for (name, fr, en) in super::WORDS {
            assert_eq!(holes(fr), holes(en), "{name}");
        }
    }
}
