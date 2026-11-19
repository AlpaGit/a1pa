//! The texts of the models and their usage, in French and in English (AGENTS.md §9): the
//! reasoning effort, favorite and hidden models, the usage gauges and the usage page. Kept apart
//! from `texts` only for the files' length.

alpaa_engine::texts! {
    /// The palette's name for Cmd/Ctrl+Shift+E.
    effort_next { fr: "Effort de raisonnement suivant", en: "Next reasoning effort" }
    /// The palette's names for going round the conversation's recent models, and what is said
    /// once when it ran on no other.
    recent_model_next { fr: "Modèle récent suivant", en: "Next recent model" }
    recent_model_previous { fr: "Modèle récent précédent", en: "Previous recent model" }
    recent_models_none {
        fr: "Cette conversation n'a pas encore changé de modèle",
        en: "This conversation has not changed models yet",
    }
    /// The picker's filter, what it says when nothing matches, and the models past those shown
    /// (`{n}`): a server may offer hundreds.
    picker_filter { fr: "Filtrer les modèles", en: "Filter models" }
    picker_no_match { fr: "Aucun modèle ne correspond.", en: "No model matches." }
    picker_more { fr: "{n} de plus : tape pour filtrer", en: "{n} more: type to filter" }
    /// The button back from an account's models to the accounts (Escape does it too).
    picker_accounts { fr: "Revenir aux comptes", en: "Back to the accounts" }
    /// A connector's use today with no price known (a server of one's own), its tokens in
    /// place of `{tokens}`.
    usage_tokens_today { fr: "{tokens} tokens aujourd'hui", en: "{tokens} tokens today" }
    star_model { fr: "Mettre en favori", en: "Add to favorites" }
    unstar_model { fr: "Retirer des favoris", en: "Remove from favorites" }
    hide_model { fr: "Masquer ce modèle", en: "Hide this model" }
    model_hidden { fr: "{model} masqué", en: "{model} hidden" }
    models_hidden_many { fr: "{n} modèles masqués", en: "{n} models hidden" }
    /// The settings' section of the models hidden from the picker, and its button.
    hidden_models { fr: "Modèles masqués", en: "Hidden models" }
    hidden_models_body {
        fr: "Ils ne s'affichent plus dans le sélecteur.",
        en: "They no longer show in the model picker.",
    }
    show_model { fr: "Afficher", en: "Show" }
    /// Under a plan window's gauge: where its use is headed at the rate so far.
    usage_pace_left {
        fr: "À ce rythme : {left} % restants à la réinitialisation",
        en: "At this pace: {left}% left at the reset",
    }
    usage_pace_out { fr: "À ce rythme : épuisé dans {in}", en: "At this pace: used up in {in}" }
    /// The palette's entry that asks a quick model for a new title, and the notice meanwhile.
    regenerate_title { fr: "Régénérer le titre", en: "Regenerate the title" }
    title_regenerating { fr: "Nouveau titre en cours…", en: "New title on its way…" }
    title_done { fr: "Nouveau titre : {title}", en: "New title: {title}" }
    title_no_exchange {
        fr: "Pas encore de titre : il faut un message et sa réponse.",
        en: "No title yet: it takes a message and its reply.",
    }
    title_no_model {
        fr: "Aucun modèle n'a pu écrire de titre.",
        en: "No model could write a title.",
    }
    /// The palette's names for the next and previous model of the conversation's connector, and
    /// what is said once when it has no other.
    connector_model_next { fr: "Modèle suivant du compte", en: "Next model of this account" }
    connector_model_previous {
        fr: "Modèle précédent du compte",
        en: "Previous model of this account",
    }
    connector_models_none {
        fr: "Ce compte n'a pas d'autre modèle",
        en: "This account has no other model",
    }
    /// The palette's entry for each model of the conversation's connector, its name in place of
    /// `{model}`.
    switch_to_model { fr: "Passer sur {model}", en: "Switch to {model}" }
    /// The palette's name for going round the speeds, what is said once for a model that runs at
    /// one, and its entry for each speed (`{speed}`).
    speed_next { fr: "Vitesse suivante", en: "Next speed" }
    speed_none { fr: "Ce modèle n'a qu'une vitesse", en: "This model runs at one speed" }
    speed_entry { fr: "Vitesse : {speed}", en: "Speed: {speed}" }
    /// The palette's names for one effort level up and down.
    effort_up { fr: "Effort plus haut", en: "Effort up" }
    effort_down { fr: "Effort plus bas", en: "Effort down" }
    /// The model's panel: back to the defaults (the model's default effort, `{effort}`, and the
    /// normal speed), the same for a model without levels, and its model name's tooltip.
    panel_reset {
        fr: "Revenir aux défauts : effort {effort}, vitesse normale",
        en: "Back to defaults: {effort} effort, normal speed",
    }
    panel_reset_speed { fr: "Revenir à la vitesse normale", en: "Back to the normal speed" }
    panel_change_model { fr: "Changer de modèle", en: "Change model" }
    /// The palette's name for the same.
    model_reset { fr: "Revenir aux défauts du modèle", en: "Back to the model's defaults" }
    /// A connector's cost today with the share its faster speeds took (`{fast}`).
    usage_today_fast {
        fr: "{cost} aujourd'hui, dont {fast} en vitesse rapide",
        en: "{cost} today, {fast} of it at a faster speed",
    }
    /// The message goes to other models too (Shift+click in the list), each on a branch: what
    /// the line under the composer says, `{models}` their names joined.
    also_to {
        fr: "Part aussi vers {models}, chacun dans une branche",
        en: "Also goes to {models}, each on a branch of its own",
    }
    also_to_one {
        fr: "Part aussi vers {models}, dans une branche",
        en: "Also goes to {models}, on a branch of its own",
    }
    /// The same, in a conversation that works in folders: the other models read and propose.
    also_to_reading {
        fr: "Part aussi vers {models}, chacun dans une branche, sans modifier les fichiers",
        en: "Also goes to {models}, each on a branch, without changing the files",
    }
    also_to_one_reading {
        fr: "Part aussi vers {models}, dans une branche, sans modifier les fichiers",
        en: "Also goes to {models}, on a branch, without changing the files",
    }
    /// How the names of `also_to` join: the last two, and the ones before.
    also_and { fr: "{a} et {b}", en: "{a} and {b}" }
    /// Under the model list: what Shift and a click, or Shift+Enter, do.
    also_hint {
        fr: "Maj+clic ou Maj+Entrée : envoyer aussi à ce modèle",
        en: "Shift+click or Shift+Enter: send to this model too",
    }
}

/// An effort level in a word, as the composer's model button says it after the name
/// (`alpaa_engine::effort::word`, the same in every interface).
pub fn effort_word(level: &str) -> &str {
    alpaa_engine::effort::word(level)
}
