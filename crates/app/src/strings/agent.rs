//! The texts of a conversation's coding agent, in French and in English (AGENTS.md §9): its
//! modes, the approvals it asks, and the line saying it works in another mode
//! (docs/CONNECTORS.md §6). Kept apart from `texts` only for the files' length.

use alpaa_core::{Decision, Mode, Need};

alpaa_engine::texts! {
    /// The mode picker's tooltip, its menu's title, and the palette's and settings' name for it.
    agent_mode { fr: "Mode de l'agent", en: "Agent mode" }
    mode_plan { fr: "Plan", en: "Plan" }
    mode_supervised { fr: "Supervisé", en: "Supervised" }
    mode_edits { fr: "Modifications acceptées", en: "Accept edits" }
    mode_auto { fr: "Auto", en: "Auto" }
    mode_full { fr: "Accès complet", en: "Full access" }
    mode_plan_body {
        fr: "Lit et propose un plan, sans rien modifier",
        en: "Reads and proposes a plan, changes nothing",
    }
    mode_supervised_body {
        fr: "Demande avant les commandes et les modifications",
        en: "Asks before commands and file changes",
    }
    mode_edits_body {
        fr: "Les modifications passent, le reste demande",
        en: "File changes go through, the rest asks",
    }
    mode_auto_body {
        fr: "Le fournisseur approuve la routine, le reste demande",
        en: "The provider approves routine actions, the rest asks",
    }
    mode_full_body { fr: "Rien n'est demandé", en: "Nothing is asked" }
    /// Back to what the settings say, the mode they hold now in place of `{mode}`.
    mode_as_settings { fr: "Comme dans les réglages ({mode})", en: "As in settings ({mode})" }
    mode_as_settings_short { fr: "comme dans les réglages", en: "as in settings" }
    coding_agents { fr: "Agents de code", en: "Coding agents" }
    coding_agents_body {
        fr: "Le mode des conversations liées à un dossier, tant qu'elles n'en choisissent pas un autre : ce que l'agent fait sans te demander.",
        en: "The mode of conversations linked to a folder, until they pick another: what the agent does without asking you.",
    }
    /// The coding agent could not work in the mode asked (a setting forbids it): one calm line.
    ran_in {
        fr: "Le mode choisi n'est pas permis ici : la conversation passe en {mode}.",
        en: "The chosen mode isn't allowed here: this conversation now works in {mode}.",
    }
    /// What an approval asks for, as its card's title.
    ask_command { fr: "Lancer une commande", en: "Run a command" }
    ask_edit { fr: "Modifier des fichiers", en: "Change files" }
    ask_read { fr: "Lire hors des dossiers", en: "Read outside the folders" }
    ask_other { fr: "Effectuer une action", en: "Take an action" }
    allow { fr: "Autoriser", en: "Allow" }
    allow_turn { fr: "Autoriser pour ce tour", en: "Allow for this turn" }
    deny { fr: "Refuser", en: "Deny" }
    /// Under the card the keys answer, while Enter in the empty composer allows it.
    enter_allows { fr: "Entrée pour autoriser", en: "Enter to allow" }
    ask_show_all { fr: "Tout afficher ({n} lignes)", en: "Show all ({n} lines)" }
    ask_show_less { fr: "Réduire", en: "Show less" }
    /// An approval answered, as its quiet line: what it was about in place of `{what}`.
    allowed { fr: "Autorisé : {what}", en: "Allowed: {what}" }
    allowed_turn { fr: "Autorisé pour ce tour : {what}", en: "Allowed for this turn: {what}" }
    denied { fr: "Refusé : {what}", en: "Denied: {what}" }
    /// Declined by the message the user sent instead of answering (docs/CONNECTORS.md §6.3).
    denied_by_message { fr: "Refusé, tu as répondu par un message : {what}", en: "Denied, you answered with a message: {what}" }
}

/// A mode's name.
pub fn mode_label(mode: Mode) -> &'static str {
    match mode {
        Mode::Plan => mode_plan(),
        Mode::Supervised => mode_supervised(),
        Mode::Edits => mode_edits(),
        Mode::Auto => mode_auto(),
        Mode::Full => mode_full(),
    }
}

/// What a mode lets the agent do, in a few words.
pub fn mode_body(mode: Mode) -> &'static str {
    match mode {
        Mode::Plan => mode_plan_body(),
        Mode::Supervised => mode_supervised_body(),
        Mode::Edits => mode_edits_body(),
        Mode::Auto => mode_auto_body(),
        Mode::Full => mode_full_body(),
    }
}

/// What an approval asks for, as its card's title.
pub fn need_label(need: Need) -> &'static str {
    match need {
        Need::Command => ask_command(),
        Need::Edit => ask_edit(),
        Need::Read => ask_read(),
        Need::Other => ask_other(),
    }
}

/// An approval answered, as its quiet line: `what` is what it was about.
pub fn answered(decision: Decision, what: &str) -> String {
    let line = match decision {
        Decision::Allow => allowed(),
        Decision::AllowTurn => allowed_turn(),
        Decision::Deny => denied(),
        Decision::Answered => denied_by_message(),
    };
    line.replace("{what}", what)
}
