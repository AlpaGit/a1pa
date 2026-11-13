//! The words of the terminal's settings dialog, in French and in English (AGENTS.md §9): its
//! hints and the values only the terminal has (its colors, its layout). The settings' own titles
//! and values are the engine's (`alpaa_engine::setting_list::words`), the same as the window's.

alpaa_engine::texts! {
    /// The terminal's colors: a1pa's theme, or the terminal's own.
    settings_colors { fr: "Couleurs", en: "Colors" }
    settings_colors_own { fr: "Celles d'a1pa", en: "a1pa's" }
    settings_colors_terminal { fr: "Celles du terminal", en: "The terminal's" }
    /// The terminal on a screen of its own, or in its own scrollback.
    settings_layout { fr: "Affichage", en: "Layout" }
    settings_layout_full { fr: "Plein écran", en: "Full screen" }
    settings_layout_inline { fr: "Dans le défilement", en: "In the scrollback" }
    /// The keys under the list and under a section.
    settings_open { fr: "Ouvrir", en: "Open" }
    settings_change { fr: "Changer", en: "Change" }
    settings_close { fr: "Fermer", en: "Close" }
    settings_to_sections { fr: "Sections", en: "Sections" }
}
