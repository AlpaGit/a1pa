//! The texts of the coding agents of the user's own, through the Agent Client Protocol
//! (docs/CONNECTORS.md §1.4), in French and in English (AGENTS.md §9): adding one, its card.

alpaa_engine::texts! {
    /// The settings' button that adds one, beside the servers; the kind under an agent's name.
    acp_agent { fr: "Agent", en: "Agent" }
    /// The field for an agent no preset knows.
    acp_command {
        fr: "Ou sa commande (ex. : mon-agent --acp)",
        en: "Or its command (e.g. my-agent --acp)",
    }
    acp_add { fr: "Ajouter", en: "Add" }
    acp_reading { fr: "Ouverture de l'agent…", en: "Opening the agent…" }
    /// The agent's own words in place of `{why}`.
    acp_failed { fr: "L'agent ne répond pas : {why}", en: "The agent does not answer: {why}" }
    acp_refresh { fr: "Relire l'agent", en: "Read the agent again" }
    acp_edit { fr: "Modifier l'agent", en: "Edit the agent" }
    /// The field of an agent's command, being edited.
    acp_command_edit { fr: "Sa commande (ex. : mon-agent --acp)", en: "Its command (e.g. my-agent --acp)" }
    acp_server_address { fr: "Adresse du serveur (ex. : http://127.0.0.1:4096)", en: "Server address (e.g. http://127.0.0.1:4096)" }
    acp_save { fr: "Enregistrer", en: "Save" }
    /// The palette's entry that adds one from a preset, its name in place of `{name}`.
    acp_palette { fr: "Ajouter un agent : {name}", en: "Add an agent: {name}" }
    /// The ACP registry under "Other agent": read on a click, then its agents.
    registry_read { fr: "Agents du registre ACP", en: "Agents of the ACP registry" }
    registry_read_tip {
        fr: "Lit la liste officielle des agents du protocole",
        en: "Reads the protocol's official list of agents",
    }
    registry_reading { fr: "Lecture du registre…", en: "Reading the registry…" }
    registry_failed { fr: "Registre illisible : {why}", en: "The registry could not be read: {why}" }
    registry_again { fr: "Réessayer", en: "Try again" }
    registry_empty { fr: "Le registre n'a pas d'autre agent pour cet ordinateur", en: "The registry has no other agent for this computer" }
    registry_title { fr: "Registre ACP", en: "ACP registry" }
}
