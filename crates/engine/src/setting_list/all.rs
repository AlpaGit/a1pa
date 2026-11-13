//! Every setting, in the settings page's order, as a palette finds it: its words in French and in
//! English, the settings file keys it writes, and which interfaces list it (the window's page, a
//! line of the terminal's settings); then the keys of the settings file that are no setting,
//! each with why.

use super::{About, Setting};

const fn about(
    setting: Setting,
    words: &'static str,
    keys: &'static [&'static str],
    window: bool,
    terminal: bool,
) -> About {
    About {
        setting,
        words,
        keys,
        window,
        terminal,
    }
}

/// Every setting, in the settings page's order.
pub const ALL: &[About] = &[
    about(
        Setting::Connectors,
        "connecteurs connectors comptes accounts cle key api ajouter add abonnement subscription",
        &["connector"],
        true,
        true,
    ),
    about(
        Setting::AutoSwitch,
        "bascule automatique automatic switch comptes accounts seuil threshold limite limit",
        &["switch"],
        true,
        true,
    ),
    about(
        Setting::Presets,
        "prereglages presets profils profiles quand l'utiliser when to use modele model agents",
        &["preset"],
        true,
        true,
    ),
    about(
        Setting::CommitModel,
        "modele des messages de commit commit message model git",
        &["commit_model"],
        true,
        true,
    ),
    about(
        Setting::GoalJudge,
        "modele du juge d'objectif goal reviewer judge model objectif",
        &["goal_judge"],
        true,
        false,
    ),
    about(
        Setting::ReviewModel,
        "modele du relecteur reviewer model revue adversariale adversarial review relecture",
        &["review_model"],
        true,
        false,
    ),
    about(
        Setting::ImageModel,
        "modele d'image image model images generer generate dessin picture ordre order connecteurs connectors",
        &["image_order"],
        true,
        true,
    ),
    about(
        Setting::HiddenModels,
        "modeles masques hidden models afficher show selecteur picker",
        &["hidden_models"],
        true,
        false,
    ),
    about(
        Setting::Theme,
        "theme apparence appearance sombre dark clair light systeme system couleurs colors",
        &["theme"],
        true,
        true,
    ),
    about(
        Setting::Signature,
        "couleur d'accent accent color signature rouge red",
        &["signature"],
        true,
        true,
    ),
    about(
        Setting::TextSize,
        "taille du texte text size police font zoom",
        &["text_scale"],
        true,
        false,
    ),
    about(
        Setting::ThreadView,
        "fil thread tours replies turns folded complet full detail details etapes steps",
        &["thread_view"],
        true,
        true,
    ),
    about(
        Setting::Language,
        "langue language francais french anglais english interface",
        &["language"],
        true,
        true,
    ),
    about(
        Setting::TerminalTheme,
        "theme du terminal terminal theme couleurs colors",
        &["tui"],
        false,
        true,
    ),
    about(
        Setting::ListGrouping,
        "liste des conversations conversation list projets projects plate flat groupement grouping dossiers folders",
        &["list_grouping"],
        true,
        true,
    ),
    about(
        Setting::PutAway,
        "conversations inactives inactive ranger put away jours days anciennes old",
        &["put_away_days"],
        true,
        true,
    ),
    about(
        Setting::Notifications,
        "notifications systeme system notify alerte alert fin de tour turn ended attend waits bureau desktop",
        &["notifications"],
        true,
        true,
    ),
    about(
        Setting::Schedules,
        "taches planifiees scheduled tasks planifier schedule cron heure fixe fixed time chaque jour every day automatique",
        &[],
        true,
        true,
    ),
    about(
        Setting::Dictation,
        "dictee dictation dicter dictate voix voice micro microphone parole speech modele model transcription mots words",
        &["dictation"],
        true,
        false,
    ),
    about(
        Setting::Rules,
        "instructions consignes regles rules prompt personnelles personal",
        &["rules"],
        true,
        false,
    ),
    about(
        Setting::DefaultMode,
        "agents de code coding agents mode supervise supervised modifications edits auto acces complet full access",
        &["default_mode"],
        true,
        true,
    ),
    about(
        Setting::AgentShell,
        "shell des agents agents shell bash powershell git bash windows terminal commandes commands",
        &["agent_shell"],
        cfg!(windows),
        cfg!(windows),
    ),
    about(
        Setting::Review,
        "revue adversariale adversarial review verifier verify relire check agents de code coding agents",
        &["review"],
        true,
        true,
    ),
    about(
        Setting::AutoAnswers,
        "decisions questions auto automatique automatic recommandation recommended choix choice reponses answers",
        &["auto_answers"],
        true,
        true,
    ),
    about(
        Setting::TidyCopies,
        "copies de travail working copies worktree ranger tidy fusion merge pull request branche branch",
        &["tidy_copies"],
        true,
        true,
    ),
    about(
        Setting::ReadyAgents,
        "agents tout faits ready-made agents explorateur explorer planificateur planner relecteur reviewer executant worker sous-conversations sub-conversations",
        &["agent"],
        true,
        true,
    ),
    about(
        Setting::OutsideAgents,
        "agents hors d'a1pa outside agents claude code codex terminal mcp serveur server lire read ecrire write conversations relier tie",
        &[],
        true,
        false,
    ),
    about(
        Setting::McpServers,
        "serveurs mcp servers outils tools mcp.json claude code codex couper turn off activer turn on",
        &["mcp"],
        true,
        true,
    ),
    about(
        Setting::Skills,
        "skills competences consignes guidance frontend design rust testing tests ecriture writing",
        &["skills"],
        true,
        true,
    ),
    about(
        Setting::SmartCompact,
        "smart-compact smart compact compaction resumes summaries memoire memory contexte context oubli forget",
        &["smart_compact"],
        true,
        true,
    ),
    about(
        Setting::ResumeTurns,
        "reprendre les tours apres un redemarrage resume turns after a restart crash plantage mise a jour update coupe cut",
        &["resume_turns"],
        true,
        false,
    ),
    about(
        Setting::LongCache,
        "cache d'une heure one hour cache long plus long longer pause cle api api key anthropic cout cost ecriture write",
        &["long_cache"],
        true,
        true,
    ),
    about(
        Setting::Phone,
        "telephone phone mobile connecter connect appairer pair qr code relais relay reseau local network",
        &["phone"],
        true,
        true,
    ),
    about(
        Setting::Import,
        "importer import conversations claude code codex chatgpt export historique history",
        &[],
        true,
        true,
    ),
    about(
        Setting::Keys,
        "raccourcis shortcuts touches keys clavier keyboard keymap reassigner rebind",
        &[],
        true,
        false,
    ),
    about(
        Setting::About,
        "a propos about version mise a jour update diagnostic journaux logs dossier folder",
        &[],
        true,
        false,
    ),
];

/// The settings file keys that are no setting a page sets, and why.
pub const NOT_SETTINGS: &[(&str, &str)] = &[
    (
        "git_panel",
        "the panel's state, opened and closed where it shows",
    ),
    (
        "default_pick",
        "the model picked last in the composer, which new conversations take",
    ),
    (
        "compactor",
        "written by hand for now; the fallbacks pick themselves",
    ),
    ("prices", "the user's own prices, written by hand"),
    ("favorite_models", "starred in the model picker"),
    (
        "hidden_entries",
        "rows of the list's foot hidden by a right click; the notice and the palette show them again",
    ),
    (
        "handoff",
        "written by hand: the bytes of earlier messages a new session gets with Smart-Compact off",
    ),
];
