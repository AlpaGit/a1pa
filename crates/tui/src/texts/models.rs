//! The terminal's texts for the models of the conversation's connector and their speeds, in
//! French and in English (AGENTS.md §9). Kept apart from `texts` only for the file's length.

alpaa_engine::texts! {
    /// The palette's names for the next and previous model of the conversation's connector.
    step_model_next { fr: "Modèle suivant du compte", en: "Next model of this account" }
    step_model_previous { fr: "Modèle précédent du compte", en: "Previous model of this account" }
    /// The palette's name for going round the speeds, and its entry for each speed.
    speed_next { fr: "Vitesse suivante", en: "Next speed" }
    speed_entry { fr: "Vitesse : {speed}", en: "Speed: {speed}" }
    /// The palette's entry for each model of the conversation's connector.
    switch_to_model { fr: "Passer sur {model}", en: "Switch to {model}" }
    /// The model's panel: back to the defaults, and its keys, each where it does something.
    panel_defaults { fr: "Défauts", en: "Defaults" }
    panel_key_effort { fr: "← → effort", en: "← → effort" }
    panel_key_speed { fr: "{key} vitesse", en: "{key} speed" }
    panel_key_reset { fr: "{key} défauts", en: "{key} defaults" }
    panel_key_models { fr: "Entrée modèles", en: "Enter models" }
}
