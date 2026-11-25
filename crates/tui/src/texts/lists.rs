//! The terminal's texts for the list (pinned, put away), the account CLIs found on the machine
//! and a CLI a1pa cannot work with, in French and in English (AGENTS.md §9). Kept apart from
//! `texts` only for the file's length.

alpaa_engine::texts! {
    action_pin { fr: "Épingler la conversation", en: "Pin the conversation" }
    action_unpin { fr: "Désépingler la conversation", en: "Unpin the conversation" }
    unpinned { fr: "Conversation désépinglée", en: "Conversation unpinned" }
    undo { fr: "annuler", en: "undo" }
    account_claude { fr: "Compte Claude", en: "Claude account" }
    account_chatgpt { fr: "Compte ChatGPT", en: "ChatGPT account" }
    account_google { fr: "Compte Google", en: "Google account" }
    found_signed_in {
        fr: "{cli} est connecté sur cet ordinateur.",
        en: "{cli} is signed in on this computer.",
    }
    found_signed_out {
        fr: "{cli} est installé, pas encore connecté.",
        en: "{cli} is installed, not signed in yet.",
    }
    found_missing { fr: "{cli} n'est pas installé :", en: "{cli} is not installed:" }
    found_looking { fr: "Recherche de {cli}…", en: "Looking for {cli}…" }
    action_use_account { fr: "Utiliser le compte {cli}", en: "Use the {cli} account" }
    action_sign_in_cli { fr: "Se connecter à {cli}", en: "Sign in to {cli}" }
    cli_updating { fr: "Mise à jour de {cli}…", en: "Updating {cli}…" }
    action_update_cli { fr: "Mettre à jour {cli}", en: "Update {cli}" }
}

/// A new account's name, in the terminal's language, as the window names it in its own.
pub fn account_name(kind: alpaa_engine::config::ConnectorKind) -> &'static str {
    match kind {
        alpaa_engine::config::ConnectorKind::ChatgptAccount => account_chatgpt(),
        alpaa_engine::config::ConnectorKind::GoogleAccount => account_google(),
        _ => account_claude(),
    }
}

/// The name of the CLI a kind of account runs through, the same in every language.
pub fn cli_name(kind: alpaa_engine::config::ConnectorKind) -> &'static str {
    match kind {
        alpaa_engine::config::ConnectorKind::ChatgptAccount => "Codex",
        alpaa_engine::config::ConnectorKind::GoogleAccount => "Antigravity",
        _ => "Claude Code",
    }
}
