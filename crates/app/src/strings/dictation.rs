//! The texts of dictation, in French and in English (AGENTS.md §9): the composer's microphone,
//! its states, and its section of the settings. Kept apart from `texts` for the files' length.

alpaa_engine::texts! {
    dictation_title { fr: "Dictée", en: "Dictation" }
    /// The main button while it listens: what a click does.
    dictate_done { fr: "Écrire ce qui a été dit", en: "Write what was said" }
    /// The microphone while it listens: dropping what was heard.
    dictation_cancel { fr: "Abandonner la dictée", en: "Drop the dictation" }
    /// The offer when no model is here yet: `{model}` its name, `{size}` its size.
    dictation_offer {
        fr: "Pour dicter, a1pa télécharge une fois un modèle de reconnaissance de la parole : {model}, {size}. Ensuite, rien ne quitte cet ordinateur.",
        en: "To dictate, a1pa downloads a speech model once: {model}, {size}. After that, nothing leaves this computer.",
    }
    dictation_fetch { fr: "Télécharger", en: "Download" }
    dictation_other_model { fr: "Choisir un autre modèle", en: "Choose another model" }
    /// The settings' section.
    dictation_body {
        fr: "Dicter dans le composer avec un modèle de reconnaissance de la parole qui tourne sur cet ordinateur. Un modèle se télécharge une fois, depuis Hugging Face ; ensuite, rien ne quitte la machine.",
        en: "Dictate into the composer with a speech model that runs on this computer. A model downloads once, from Hugging Face; after that, nothing leaves the machine.",
    }
    dictation_language { fr: "Langue parlée", en: "Language spoken" }
    dictation_language_interface { fr: "Celle de l'interface", en: "The interface's" }
    dictation_models { fr: "Modèles", en: "Models" }
    dictation_recommended { fr: "Recommandé", en: "Recommended" }
    /// A model's errors in the language spoken, in percent.
    dictation_errors { fr: "{n} % d'erreurs", en: "{n}% errors" }
    dictation_use { fr: "Utiliser", en: "Use" }
    dictation_in_use { fr: "Utilisé", en: "In use" }
    dictation_remove { fr: "Retirer", en: "Remove" }
    dictation_stop_fetch { fr: "Arrêter", en: "Stop" }
    dictation_all_models { fr: "Tous les modèles ({n})", en: "All models ({n})" }
    dictation_fewer_models { fr: "Moins de modèles", en: "Fewer models" }
    dictation_keep { fr: "Garder le modèle chargé", en: "Keep the model loaded" }
    dictation_keep_never { fr: "Non", en: "No" }
    dictation_keep_always { fr: "Toujours", en: "Always" }
    dictation_keep_hour { fr: "1 h", en: "1 h" }
    dictation_keep_minutes { fr: "{n} min", en: "{n} min" }
    dictation_percent { fr: "{pct} %", en: "{pct}%" }
    dictation_speed { fr: "{n} s pour 30 s de parole", en: "{n} s per 30 s of speech" }
    dictation_words { fr: "Mots à soi", en: "Your own words" }
    dictation_words_placeholder {
        fr: "Kubernetes : kubernetis, cube a netis",
        en: "Kubernetes: kubernetis, cube a netis",
    }
    dictation_words_body {
        fr: "Un mot par ligne, ou un mot et ce que le modèle entend à sa place : « Kubernetes : kubernetis, cube a netis ». Ils servent aussi d'indices au modèle, avec les noms des projets.",
        en: "One word per line, or a word and what the model hears instead: \"Kubernetes: kubernetis, cube a netis\". They are hints to the model too, with the projects' names.",
    }
}
