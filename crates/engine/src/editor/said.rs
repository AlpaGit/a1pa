//! The editor's selection in words, in French and in English (AGENTS.md §9), the same in the
//! window and the terminal.

crate::texts! {
    attach_editor { fr: "Joindre la sélection de l'éditeur", en: "Attach the editor's selection" }
    /// The gesture found no editor that can be read.
    editor_none {
        fr: "Aucun éditeur\u{a0}: ouvre le fichier dans Zed ou VS Code avec Claude Code.",
        en: "No editor: open the file in Zed or VS Code with Claude Code.",
    }
    /// The editor answered with no file open, or its settings share none.
    editor_nothing {
        fr: "{editor} n'a aucun fichier ouvert à partager.",
        en: "{editor} has no file open to share.",
    }
    /// The same, from an editor that gives no name.
    editor_nothing_unnamed {
        fr: "L'éditeur n'a aucun fichier ouvert à partager.",
        en: "The editor has no file open to share.",
    }
    /// The editor has a client linked to its extension already (a `claude` in its terminal):
    /// not read, so that link stays.
    editor_linked {
        fr: "L'éditeur est relié à Claude Code\u{a0}: sélection non lue.",
        en: "The editor is linked to Claude Code: selection not read.",
    }
    /// Under the composer while the editor is read (a live one answers at once).
    editor_reading { fr: "Lecture de l'éditeur…", en: "Reading the editor…" }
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
}
