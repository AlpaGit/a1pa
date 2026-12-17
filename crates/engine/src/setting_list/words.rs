//! The words of the settings that both the window's page and the terminal's dialog show, in
//! French and in English (AGENTS.md §9): their titles and their values. What only the window
//! shows (a setting's hint, its controls) stays in its strings.

crate::texts! {
    settings { fr: "Réglages", en: "Settings" }
    inactive_setting { fr: "Conversations inactives", en: "Inactive conversations" }
    inactive_after { fr: "Après {n} jours", en: "After {n} days" }
    inactive_never { fr: "Jamais", en: "Never" }
    /// After how many days a settled conversation goes to the trash (`Config::trash_settled_days`);
    /// its values are those of the inactive conversations.
    trash_settled_setting { fr: "Rangées à la corbeille", en: "Settled to the trash" }
    /// How the conversation list is laid out (`Config::list_grouping`).
    list_grouping { fr: "Liste des conversations", en: "Conversation list" }
    list_by_project { fr: "Par projet", en: "By project" }
    list_by_status { fr: "Par état", en: "By status" }
    /// The system's notifications while a1pa is not in front (`Config::notifications`).
    notifications { fr: "Notifications", en: "Notifications" }
    /// Their state on the toggle and in the palette (the word agrees with « notifications »).
    notifications_on { fr: "Activées", en: "On" }
    notifications_off { fr: "Coupées", en: "Off" }
    /// Turns cut by a crash, a quit or an update, at the next start (`Config::resume_turns`).
    resume_turns { fr: "Reprendre les tours après un redémarrage", en: "Resume turns after a restart" }
    /// The settings' row of the model that writes commit messages.
    commit_model { fr: "Modèle des messages de commit", en: "Commit message model" }
    commit_model_auto {
        fr: "Automatique (un modèle intermédiaire)",
        en: "Automatic (a middle model)",
    }
    /// The coding agents' default mode.
    coding_agents { fr: "Agents de code", en: "Coding agents" }
    /// A setting on or off, where nothing names it beside (agrees with any title).
    setting_on { fr: "Oui", en: "On" }
    setting_off { fr: "Non", en: "Off" }
    /// A commit message model in the terminal's palette: "Commit message model: Opus".
    commit_model_entry { fr: "Modèle des messages de commit : {value}", en: "Commit message model: {value}" }
    theme { fr: "Thème", en: "Theme" }
    theme_dark { fr: "Sombre", en: "Dark" }
    theme_light { fr: "Clair", en: "Light" }
    theme_system { fr: "Système", en: "System" }
    /// A theme made from two colors of one's own.
    theme_custom { fr: "Personnalisé", en: "Custom" }
    language { fr: "Langue", en: "Language" }
    /// The system's language.
    language_system { fr: "Système", en: "System" }
    /// Each language by its own name.
    language_french { fr: "Français", en: "Français" }
    language_english { fr: "English", en: "English" }
}

/// A theme's name, as the settings say it.
pub fn theme_name(theme: crate::config::ThemeChoice) -> &'static str {
    use crate::config::ThemeChoice;
    match theme {
        ThemeChoice::Dark => theme_dark(),
        ThemeChoice::Light => theme_light(),
        ThemeChoice::System => theme_system(),
        ThemeChoice::Custom => theme_custom(),
    }
}

/// A language's name, as the settings say it.
pub fn language_name(language: crate::lang::LanguageChoice) -> &'static str {
    use crate::lang::LanguageChoice;
    match language {
        LanguageChoice::System => language_system(),
        LanguageChoice::French => language_french(),
        LanguageChoice::English => language_english(),
    }
}

#[cfg(test)]
mod tests {
    /// Every word in both languages, with the same holes.
    #[test]
    fn both_languages_say_every_word() {
        let holes = |s: &str| -> Vec<String> {
            s.split('{')
                .skip(1)
                .filter_map(|r| r.split('}').next())
                .map(str::to_string)
                .collect()
        };
        for (name, fr, en) in super::ALL {
            assert!(!fr.is_empty() && !en.is_empty(), "{name}");
            assert_eq!(holes(fr), holes(en), "{name}");
        }
    }
}
