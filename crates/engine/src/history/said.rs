//! The history's words, in French and in English (AGENTS.md §9), the same in every interface.

crate::texts! {
    /// The palette's entry, and the list's title.
    recall_action { fr: "Rappeler un message envoyé", en: "Recall a sent message" }
    /// The terminal's dialog, named.
    recall_title { fr: "Historique", en: "History" }
    recall_filter {
        fr: "Chercher dans les messages envoyés et effacés…",
        en: "Search the messages sent and cleared…",
    }
    /// Beside a text cleared from a field, where a message names its conversation.
    recall_cleared { fr: "effacé du champ", en: "cleared from the field" }
    recall_reading { fr: "Lecture…", en: "Reading…" }
    recall_none {
        fr: "Rien encore : un message envoyé ou un texte effacé du champ revient d'ici.",
        en: "Nothing yet: a message sent or a text cleared from the field comes back from here.",
    }
    recall_nothing { fr: "Rien de trouvé.", en: "Nothing found." }
    /// The index catching up with the journals.
    recall_partial {
        fr: "La recherche se met à jour : d'autres messages viendront.",
        en: "The search is catching up: more messages will come.",
    }
}
