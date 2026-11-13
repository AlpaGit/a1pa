//! The words of the settings page's frame, in French and in English (AGENTS.md §9): its "Back",
//! the hints of its rows that had none, the background tasks' models, the "About" section.
//! Kept apart from `texts` only for the files' length.

alpaa_engine::texts! {
    /// The settings' "Back": to the conversation from the index, to the sections from one.
    settings_back { fr: "Retour", en: "Back" }
    instructions_hint {
        fr: "Ce que chaque agent lit avant ta conversation, dans toutes les conversations.",
        en: "What every agent reads before your conversation, in every conversation.",
    }
    /// The card of the models that work in the background.
    background_models { fr: "Tâches de fond", en: "Background tasks" }
    theme_hint { fr: "Personnalisé : deux couleurs, d'où vient tout le reste.", en: "Custom: two colors, all the rest drawn from them." }
    signature_hint {
        fr: "Une touche de couleur sur quelques traits, jamais sur une action.",
        en: "A touch of color on a few lines, never on an action.",
    }
    text_size_hint { fr: "Toutes les tailles suivent ensemble.", en: "Every size follows it." }
    language_hint { fr: "Système : celle de l'ordinateur.", en: "System: the computer's." }
    /// The dictation's model, on its summary line.
    dictation_model { fr: "Modèle", en: "Model" }
    dictation_model_here { fr: "{name}, téléchargé", en: "{name}, downloaded" }
    dictation_model_absent { fr: "{name}, pas encore téléchargé", en: "{name}, not downloaded yet" }
    dictation_model_unknown { fr: "Aucun modèle pour cette langue", en: "No model for this language" }
    dictation_choose { fr: "Choisir", en: "Choose" }
    /// The sheet of the dictation's models.
    dictation_models_title { fr: "Modèles de dictée", en: "Dictation models" }
    close_sheet { fr: "Fermer", en: "Close" }
    about_version { fr: "Version", en: "Version" }
    about_updates { fr: "Mises à jour", en: "Updates" }
    about_updates_hint {
        fr: "Par l'installeur : la version d'avant est gardée, et revient toute seule si la nouvelle ne démarre pas.",
        en: "By the installer: the version before is kept, and comes back by itself if the new one does not start.",
    }
    about_previous_kept { fr: "Version d'avant gardée", en: "Version before kept" }
    about_no_previous { fr: "Aucune version d'avant", en: "No version before" }
    about_diagnostic { fr: "Diagnostic", en: "Diagnostics" }
    about_diagnostic_hint {
        fr: "Ce qui aide à comprendre un souci, sans clé, jeton, chemin ni nom.",
        en: "What helps to understand an issue, with no key, token, path or name.",
    }
    about_logs { fr: "Journaux", en: "Logs" }
    about_logs_hint {
        fr: "Les avertissements et les erreurs, dans a1pa.log.",
        en: "Warnings and errors, in a1pa.log.",
    }
    about_open_logs { fr: "Ouvrir le dossier", en: "Open the folder" }
    /// A card's one row while it holds nothing yet, its action on the right.
    presets_none { fr: "Aucun préréglage", en: "No presets yet" }
    schedules_none { fr: "Aucune tâche planifiée", en: "No scheduled tasks yet" }
    phones_none { fr: "Aucun téléphone appairé", en: "No phone paired yet" }
    /// The imports' card while this computer is read for conversations.
    import_reading { fr: "Lecture de cet ordinateur…", en: "Reading this computer…" }
    /// The skills' first card: the folder of the user's own.
    skills_folder { fr: "Dossier des skills", en: "Skills folder" }
    /// The card of the phone's two routes to this PC.
    phone_routes { fr: "Accès au PC", en: "Reaching this PC" }
    /// The automatic switch's rows, once it is on.
    switch_next { fr: "Compte suivant", en: "Next account" }
    switch_short_title { fr: "Seuil des 5 heures", en: "Five-hour threshold" }
    switch_week_title { fr: "Seuil de la semaine", en: "Weekly threshold" }
    switch_lines_hint {
        fr: "La conversation change de compte quand l'usage de sa fenêtre passe ce seuil.",
        en: "The conversation changes account once its window's use passes this threshold.",
    }
    /// The card of the connectors the switch moves between.
    switch_connectors { fr: "Connecteurs de la bascule", en: "Connectors in the switch" }
    /// A task's opened rows (`schedules`).
    schedule_folder { fr: "Dossier", en: "Folder" }
    schedule_model { fr: "Modèle", en: "Model" }
    schedule_effort { fr: "Effort", en: "Effort" }
    schedule_mode { fr: "Mode", en: "Mode" }
    /// The Shortcuts section (`settings::shortcuts`): the card's hint, an action's keys while
    /// they are listened for, an action without any, its way back to a1pa's own, and the key it
    /// shares with another action.
    /// `{modifiers}`: the platform's, as its menus write them ("Ctrl, Alt"; Cmd first on macOS).
    shortcuts_hint {
        fr: "Clique sur des touches, puis appuie sur les nouvelles (une, ou deux à la suite), avec {modifiers} ou une touche F. Échap laisse tel quel, Retour arrière retire tout.",
        en: "Click keys, then press the new ones (one, or two in a row), with {modifiers} or an F key. Escape leaves them as they are, Backspace takes them all away.",
    }
    shortcuts_listening { fr: "Appuie sur les touches", en: "Press the keys" }
    shortcuts_none { fr: "Aucune", en: "None" }
    /// Between two keys of one action ("Alt+; ou Alt+.").
    shortcuts_or { fr: " ou ", en: " or " }
    shortcuts_default { fr: "Revenir au défaut", en: "Back to default" }
    shortcuts_also { fr: "Aussi la touche de « {action} »", en: "Also the key of \"{action}\"" }
    /// The same, for an action of a component (a field, a menu).
    shortcuts_also_other { fr: "Aussi la touche d'une autre action", en: "Also the key of another action" }
    /// The notice after a change, with its Undo; several in a row.
    shortcut_changed { fr: "Raccourci de « {action} » changé", en: "Shortcut of \"{action}\" changed" }
    shortcuts_changed_many { fr: "{n} raccourcis changés", en: "{n} shortcuts changed" }
}
