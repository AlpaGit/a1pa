//! An export's words, in French and in English (AGENTS.md §9), the same in every interface: who
//! wrote each message in a Markdown export (the kinds' names the phone shows, where they exist),
//! and the export's dialog.

use alpaa_core::Kind;

crate::texts! {
    export_you { fr: "Toi", en: "You" }
    export_tool { fr: "Appel d'outil", en: "Tool call" }
    export_echo { fr: "Résultat d'outil", en: "Tool result" }
    /// Where a message held a picture (its file is not in the export).
    export_image { fr: "[image]", en: "[image]" }
    /// In place of a message whose page the disk refuses.
    export_unreadable {
        fr: "[message illisible sur le disque]",
        en: "[message the disk does not read]",
    }
    export_untitled { fr: "Conversation sans titre", en: "Untitled conversation" }
    /// The palette's entry and the conversation's menu.
    export_action { fr: "Exporter la conversation", en: "Export the conversation" }
    /// The dialog's title, naming the conversation.
    export_title { fr: "Exporter « {title} »", en: "Export “{title}”" }
    export_markdown { fr: "Markdown", en: "Markdown" }
    export_json { fr: "JSON", en: "JSON" }
    export_steps { fr: "Avec les étapes d'outils", en: "With the tool steps" }
    export_copy { fr: "Copier", en: "Copy" }
    export_save { fr: "Enregistrer…", en: "Save…" }
    /// In the terminal, the folder it runs in follows.
    export_save_here { fr: "Enregistrer ici", en: "Save here" }
    /// While the export is made, until it is copied or saved.
    export_reading { fr: "Export de la conversation…", en: "Exporting the conversation…" }
    export_copied { fr: "Conversation copiée", en: "Conversation copied" }
    /// Why a copy failed: what follows "Nothing exported".
    export_clipboard {
        fr: "le presse-papiers n'a rien pris",
        en: "the clipboard took nothing",
    }
    export_saved { fr: "Enregistrée dans {file}", en: "Saved to {file}" }
    /// The system's words follow.
    export_failed { fr: "Rien d'exporté : {why}", en: "Nothing exported: {why}" }
    export_unread {
        fr: "Rien d'exporté : la conversation ne s'ouvre pas.",
        en: "Nothing exported: the conversation does not open.",
    }
    /// A terminal whose a1pa did not answer in time (gone meanwhile).
    export_no_answer {
        fr: "Rien d'exporté : l'a1pa ouvert n'a pas répondu.",
        en: "Nothing exported: the a1pa that is open did not answer.",
    }
}

/// Who wrote a message of `kind`, as a Markdown export names them.
pub fn who(kind: Kind) -> &'static str {
    match kind {
        Kind::User => export_you(),
        Kind::Agent => "a1pa",
        Kind::Ai => kind_name("ai_kind"),
        Kind::Note => kind_name("note_kind"),
        Kind::Work => kind_name("work_kind"),
        Kind::Tool => export_tool(),
        Kind::Echo => export_echo(),
    }
}

/// A kind's name as the phone's texts give it, in the interface's language (the one table of
/// them in the engine). A name the table lacks is a bug a test catches: it reads as itself.
fn kind_name(name: &'static str) -> &'static str {
    crate::phone::texts::ALL
        .iter()
        .find(|(n, _, _)| *n == name)
        .map_or(name, |(_, fr, en)| match crate::lang::current() {
            crate::lang::Lang::Fr => fr,
            crate::lang::Lang::En => en,
        })
}
