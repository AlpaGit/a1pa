//! The texts of the providers' rows that only the window shows, in French and in English
//! (AGENTS.md §9). The rows' own words, shared with the terminal, are the engine's
//! (`alpaa_engine::providers::said`).

alpaa_engine::texts! {
    api_key_short { fr: "Clé API", en: "API key" }
    provider_more { fr: "Afficher les détails", en: "Show details" }
    provider_less { fr: "Masquer les détails", en: "Hide details" }
    provider_models { fr: "Modèles : {models}", en: "Models: {models}" }
    provider_add_account { fr: "Ajouter un compte", en: "Add an account" }
    provider_add_key { fr: "Ajouter une clé API", en: "Add an API key" }
    google_refresh { fr: "Relire le compte", en: "Read the account again" }
    provider_others { fr: "Autres fournisseurs", en: "Other providers" }
}
