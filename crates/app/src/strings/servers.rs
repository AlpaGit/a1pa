//! The texts of the servers of the user's own (docs/CONNECTORS.md §1.3), in French and in English
//! (AGENTS.md §9): adding one from a preset, its card, its editor, the servers found on this
//! machine.

alpaa_engine::texts! {
    /// The settings' button that adds one, beside the accounts and API keys; the kind under a
    /// server's name.
    server { fr: "Serveur", en: "Server" }
    server_name { fr: "Nom", en: "Name" }
    server_address { fr: "Adresse (jusqu'à la version : …/v1)", en: "Address (up to the version: …/v1)" }
    server_key_optional { fr: "Clé (facultative)", en: "Key (optional)" }
    server_protocol { fr: "Protocole", en: "Protocol" }
    /// The protocols' own names, the same in both languages.
    protocol_chat { fr: "Chat Completions", en: "Chat Completions" }
    protocol_responses { fr: "Responses", en: "Responses" }
    protocol_messages { fr: "Messages", en: "Messages" }
    server_headers {
        fr: "En-têtes en plus, un par ligne (Nom: valeur)",
        en: "Extra headers, one per line (Name: value)",
    }
    /// A line of the headers' field that names no header, as typed, in place of `{line}`.
    server_bad_header {
        fr: "Cette ligne n'est pas un en-tête (Nom: valeur) : {line}",
        en: "This line is not a header (Name: value): {line}",
    }
    server_timeout {
        fr: "Silence avant de redemander, en secondes (vide : 1200)",
        en: "Silence before asking again, in seconds (empty: 1200)",
    }
    server_more { fr: "Plus de réglages", en: "More settings" }
    server_save { fr: "Enregistrer", en: "Save" }
    server_edit { fr: "Modifier", en: "Edit" }
    server_refresh { fr: "Relire les modèles", en: "Read the models again" }
    server_reading { fr: "Lecture des modèles…", en: "Reading the models…" }
    /// The server's own words in place of `{why}`.
    server_failed { fr: "Modèles illisibles : {why}", en: "Could not read the models: {why}" }
    server_no_models {
        fr: "Aucun modèle : ajoute-le par son nom ci-dessous.",
        en: "No models: add one by its name below.",
    }
    /// A server's models; their count in place of `{n}`.
    server_models_none { fr: "Aucun modèle", en: "No models" }
    server_models_one { fr: "1 modèle", en: "1 model" }
    server_models_many { fr: "{n} modèles", en: "{n} models" }
    /// The models past those shown, their count in place of `{n}`: the filter finds them.
    server_models_more {
        fr: "{n} de plus : tape une partie du nom pour les trouver",
        en: "{n} more: type part of the name to find them",
    }
    server_add_model {
        fr: "Trouver un modèle, ou en ajouter un par son nom",
        en: "Find a model, or add one by its name",
    }
    /// The button that adds the name typed as a model, in place of `{name}`.
    server_add_named { fr: "Ajouter le modèle {name}", en: "Add the model {name}" }
    server_vision { fr: "Images", en: "Images" }
    server_tools { fr: "Outils", en: "Tools" }
    server_reasoning { fr: "Raisonnement", en: "Reasoning" }
    server_context { fr: "Contexte (tokens)", en: "Context (tokens)" }
    server_max_output { fr: "Sortie max (tokens)", en: "Max output (tokens)" }
    server_efforts { fr: "Efforts, du plus faible au plus fort", en: "Efforts, lowest first" }
    /// The speeds a model runs at beyond its normal one, as its server names them (`fast`).
    server_speeds { fr: "Vitesses en plus (fast, ultrafast)", en: "Faster speeds (fast, ultrafast)" }
    server_remove_model { fr: "Retirer ce modèle", en: "Remove this model" }
    /// The notice of a model removed from a server, and of several in a row (`{n}`).
    server_model_removed { fr: "Modèle retiré", en: "Model removed" }
    server_models_removed_many { fr: "{n} modèles retirés", en: "{n} models removed" }
    /// The palette's entry for each preset, its name in place of `{name}`.
    server_palette { fr: "Ajouter un serveur : {name}", en: "Add a server: {name}" }
    server_palette_custom {
        fr: "Ajouter un serveur personnalisé",
        en: "Add a custom server",
    }
}

/// How many models a server has, as its card says it.
pub fn server_models(n: usize) -> String {
    match n {
        0 => server_models_none().to_string(),
        1 => server_models_one().to_string(),
        n => server_models_many().replace("{n}", &n.to_string()),
    }
}
