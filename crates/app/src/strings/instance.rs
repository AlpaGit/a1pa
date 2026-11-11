//! The texts of a connector's own settings, in French and in English (AGENTS.md §9): how an
//! account's CLI or an agent starts, its environment, the models added or named by hand
//! (docs/CONNECTORS.md §1.5).

alpaa_engine::texts! {
    /// The pencil of an account's card.
    inst_edit_account { fr: "Modifier le compte", en: "Edit the account" }
    /// The editor's title, the connector's name in place of `{name}`.
    inst_editing { fr: "Modifier {name}", en: "Edit {name}" }
    /// The field of an account's program; empty, the CLI's own.
    inst_program { fr: "Programme (vide : celui trouvé sur cet ordinateur)", en: "Program (empty: the one found on this machine)" }
    /// The field of an account's folder (its login and its setup).
    inst_folder { fr: "Dossier du compte", en: "Account folder" }
    /// The field of the arguments added to each call of an account's CLI.
    inst_args { fr: "Arguments en plus", en: "More arguments" }
    /// The field of the models added or named by hand.
    inst_models {
        fr: "Modèles ajoutés ou renommés, un par ligne : id, ou id = nom",
        en: "Models added or renamed, one per line: id, or id = name",
    }
    /// What the environment's rows are.
    env_title { fr: "Variables d'environnement", en: "Environment variables" }
    env_name { fr: "NOM", en: "NAME" }
    env_value { fr: "valeur", en: "value" }
    /// In place of a value the screen hides.
    env_hidden { fr: "Valeur masquée", en: "Hidden value" }
    /// The button that hides a value on the screen.
    env_hide { fr: "Masquer la valeur à l'écran", en: "Hide the value on screen" }
    /// The button that stops hiding it.
    env_unhide { fr: "Ne plus masquer la valeur", en: "Stop hiding the value" }
    env_remove { fr: "Retirer la variable", en: "Remove the variable" }
    env_add { fr: "Ajouter une variable", en: "Add a variable" }
    /// A row with a value and no name (its value is never repeated: it may be a key).
    env_nameless {
        fr: "Une variable n'a pas de nom, ou son nom contient un espace ou un =.",
        en: "A variable has no name, or its name holds a blank or an =.",
    }
}
