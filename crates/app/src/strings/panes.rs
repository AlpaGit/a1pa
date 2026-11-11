//! The texts of the panes side by side, in French and in English (AGENTS.md §9).

alpaa_engine::texts! {
    /// A pane's close button, its key and the palette.
    pane_close { fr: "Fermer le volet", en: "Close pane" }
    /// The notice of a pane closed, and of several in a row.
    pane_closed { fr: "Volet fermé", en: "Pane closed" }
    panes_closed_many { fr: "{n} volets fermés", en: "{n} panes closed" }
    /// A conversation's row menu, and the palette's entry for each conversation.
    open_beside { fr: "Ouvrir à côté", en: "Open beside" }
    open_beside_of { fr: "Ouvrir à côté : {title}", en: "Open beside: {title}" }
    /// A conversation dragged over a side of the panes, or over a pane.
    drop_beside { fr: "Ouvrir à côté", en: "Open beside" }
    drop_here { fr: "Ouvrir ici", en: "Open here" }
    /// The palette's way to the panes, by their number (Alt+1 to 4).
    pane_go { fr: "Aller au volet {n}", en: "Go to pane {n}" }
    /// The palette: the splits back in the middle, and the pane alone on its row sent to the
    /// other row (three panes).
    panes_even { fr: "Égaliser les volets", en: "Even out the panes" }
    pane_alone_top { fr: "Volet seul en haut", en: "Lone pane at the top" }
    pane_alone_bottom { fr: "Volet seul en bas", en: "Lone pane at the bottom" }
}
