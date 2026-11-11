//! The terminal's texts for a connector's own settings (docs/CONNECTORS.md §1.5), in French and in
//! English (AGENTS.md §9). Kept apart from `texts` only for the file's length.

alpaa_engine::texts! {
    /// The palette's entry for each account and agent, and the dialog's title.
    instance_entry { fr: "Réglages du connecteur : {name}", en: "Connector settings: {name}" }
    /// Each line's label, then what its line says while it is empty.
    instance_program { fr: "Programme", en: "Program" }
    instance_program_empty { fr: "vide : celui que l'app trouve", en: "empty: the one the app finds" }
    instance_command { fr: "Commande", en: "Command" }
    instance_address { fr: "Adresse du serveur", en: "Server address" }
    instance_address_empty { fr: "ex. : http://127.0.0.1:4096", en: "e.g. http://127.0.0.1:4096" }
    instance_command_empty { fr: "le programme et ses arguments", en: "the program and its arguments" }
    instance_folder { fr: "Dossier", en: "Folder" }
    instance_folder_empty { fr: "vide : celui qu'a1pa lui donne", en: "empty: the one a1pa gives it" }
    instance_args { fr: "Arguments en plus", en: "Extra arguments" }
    instance_args_empty { fr: "aucun", en: "none" }
    instance_env { fr: "Variables", en: "Variables" }
    /// The variables' line: a name alone keeps the value the computer has (none is shown here).
    instance_env_empty {
        fr: "NOM=valeur ; un nom seul garde sa valeur",
        en: "NAME=value; a name alone keeps its value",
    }
    instance_models { fr: "Modèles ajoutés ou renommés", en: "Models added or named" }
    instance_models_empty { fr: "id, id = nom", en: "id, id = name" }
    /// The ACP registry: the palette's entry, the dialog's title, its states and its keys.
    action_registry { fr: "Agents du registre ACP", en: "Agents of the ACP registry" }
    registry_reading { fr: "Lecture du registre…", en: "Reading the registry…" }
    registry_failed { fr: "Registre illisible : {why}", en: "The registry could not be read: {why}" }
    registry_empty { fr: "Aucun agent pour cet ordinateur", en: "No agent for this computer" }
    registry_none_match { fr: "Aucun agent ne correspond", en: "No agent matches" }
    registry_no_answer { fr: "l'a1pa de l'ordinateur ne répond pas", en: "the computer's a1pa does not answer" }
    registry_filter { fr: "Filtrer", en: "Filter" }
    registry_hint {
        fr: "↑ ↓ : choisir  Entrée : ajouter  Échap : fermer",
        en: "↑ ↓: choose  Enter: add  Esc: close",
    }
    instance_hint {
        fr: "Tab : suivant  Entrée : enregistrer  Échap : annuler",
        en: "Tab: next  Enter: save  Esc: cancel",
    }
}
