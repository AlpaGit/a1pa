//! Every setting the user sets, as a palette finds it (in both interfaces): words to find it by,
//! in French and in English, and the settings file keys it writes. A palette sets a value at
//! once (`Change`) or opens the settings on its section. A test keeps the list whole: each key
//! of the settings file is a setting here, or says why it is none.

use alpaa_core::Mode;

use crate::Engine;
pub use crate::chat::switch::change::SwitchChange;
use crate::config::DEFAULT_PUT_AWAY_DAYS;

/// A setting, as the settings page shows it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Setting {
    Connectors,
    /// The user's presets of a model, its effort, speed and mode (`presets`).
    Presets,
    HiddenModels,
    Theme,
    TextSize,
    PutAway,
    ListGrouping,
    /// How a thread shows its turns: whole, or finished turns folded (`fold`).
    ThreadView,
    Language,
    Signature,
    Rules,
    AutoSwitch,
    SmartCompact,
    ResumeTurns,
    /// The system's notifications while a1pa is not in front (`notify`).
    Notifications,
    /// The scheduled tasks: a new conversation at fixed times (`schedules`).
    Schedules,
    /// The shell coding agents run their commands in, on Windows.
    AgentShell,
    /// The skills, a1pa's and the user's (`skills`).
    Skills,
    /// a1pa's own review of a turn's work (`review`).
    Review,
    /// The Auto mode of agents' questions: the recommended choice taken at once (`questions`).
    AutoAnswers,
    /// Claude Code or Codex started outside a1pa, tied to its conversations (`outside`).
    OutsideAgents,
    DefaultMode,
    CommitModel,
    /// What reviews the conversations' goals (`goal`).
    GoalJudge,
    /// What reviews a turn's work (`review`).
    ReviewModel,
    Import,
    /// The phones (docs/MOBILE.md): connect one, the paired ones, their routes.
    Phone,
    /// The terminal's colors: only the terminal shows it.
    TerminalTheme,
    /// Dictation: its language, its model, how long it stays loaded, the user's words.
    Dictation,
}

/// The settings page's sections, grouped by subject, in the page's order: its index lists them,
/// and the terminal orders its settings the same way.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Section {
    Connectors,
    /// The models hidden from the picker, the model of commit messages.
    Models,
    /// The automatic switch between connectors.
    Switch,
    /// Theme, accent color, text size, language (and the terminal's colors).
    Appearance,
    /// The conversation list: how it is laid out, when it puts conversations away.
    Conversations,
    /// The scheduled tasks (`schedules`).
    Schedules,
    /// Dictation (`dictation`).
    Dictation,
    /// The user's instructions, the coding agents' default mode and shell.
    Agents,
    Skills,
    /// Smart-Compact, turns resumed after a restart.
    Memory,
    Phone,
    Import,
}

/// Every section, in the page's order.
pub const SECTIONS: [Section; 12] = [
    Section::Connectors,
    Section::Models,
    Section::Switch,
    Section::Appearance,
    Section::Conversations,
    Section::Schedules,
    Section::Dictation,
    Section::Agents,
    Section::Skills,
    Section::Memory,
    Section::Phone,
    Section::Import,
];

/// The section a setting is shown in.
pub fn section_of(setting: Setting) -> Section {
    match setting {
        Setting::Connectors => Section::Connectors,
        Setting::Presets
        | Setting::HiddenModels
        | Setting::CommitModel
        | Setting::GoalJudge
        | Setting::ReviewModel => Section::Models,
        Setting::AutoSwitch => Section::Switch,
        Setting::Theme
        | Setting::Signature
        | Setting::TextSize
        | Setting::ThreadView
        | Setting::Language
        | Setting::TerminalTheme => Section::Appearance,
        Setting::ListGrouping | Setting::PutAway | Setting::Notifications => Section::Conversations,
        Setting::Schedules => Section::Schedules,
        Setting::Dictation => Section::Dictation,
        Setting::Rules
        | Setting::DefaultMode
        | Setting::AgentShell
        | Setting::Review
        | Setting::AutoAnswers
        | Setting::OutsideAgents => Section::Agents,
        Setting::Skills => Section::Skills,
        Setting::SmartCompact | Setting::ResumeTurns => Section::Memory,
        Setting::Phone => Section::Phone,
        Setting::Import => Section::Import,
    }
}

/// The sections' names, in French and in English (AGENTS.md §9).
mod said {
    crate::texts! {
            section_connectors { fr: "Connecteurs", en: "Connectors" }
            section_models { fr: "Modèles", en: "Models" }
            section_switch { fr: "Bascule automatique", en: "Automatic switch" }
            section_appearance { fr: "Apparence", en: "Appearance" }
            section_conversations { fr: "Conversations", en: "Conversations" }
            section_dictation { fr: "Dictée", en: "Dictation" }
            section_agents { fr: "Agents", en: "Agents" }
            section_memory { fr: "Mémoire", en: "Memory" }
            section_phone { fr: "Téléphone", en: "Phone" }
            section_import { fr: "Importer", en: "Import"
        }
    }
}

/// A section's name, as its index and its title say it.
pub fn section_name(section: Section) -> &'static str {
    match section {
        Section::Connectors => said::section_connectors(),
        Section::Models => said::section_models(),
        Section::Switch => said::section_switch(),
        Section::Appearance => said::section_appearance(),
        Section::Conversations => said::section_conversations(),
        Section::Schedules => crate::schedules::said::schedules_title(),
        Section::Dictation => said::section_dictation(),
        Section::Agents => said::section_agents(),
        Section::Skills => crate::skills::said::title(),
        Section::Memory => said::section_memory(),
        Section::Phone => said::section_phone(),
        Section::Import => said::section_import(),
    }
}

/// What a palette knows of a setting.
pub struct About {
    pub setting: Setting,
    /// Words it is found by, French and English together (matched without case or accents).
    pub words: &'static str,
    /// The settings file keys it writes.
    pub keys: &'static [&'static str],
    /// The window lists it; the terminal does if `terminal`.
    pub window: bool,
    pub terminal: bool,
}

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
        Setting::Presets,
        "prereglages presets profils profiles quand l'utiliser when to use modele model agents",
        &["preset"],
        true,
        false,
    ),
    about(
        Setting::HiddenModels,
        "modeles masques hidden models afficher show selecteur picker",
        &["hidden_models"],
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
        Setting::AutoSwitch,
        "bascule automatique automatic switch comptes accounts seuil threshold limite limit",
        &["switch"],
        true,
        true,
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
        Setting::ThreadView,
        "fil thread tours replies turns folded complet full detail details etapes steps",
        &["thread_view"],
        true,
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
        false,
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
        true,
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
        Setting::OutsideAgents,
        "agents hors d'a1pa outside agents claude code codex terminal mcp serveur server lire read ecrire write conversations relier tie",
        &[],
        true,
        false,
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
        Setting::Phone,
        "telephone phone mobile connecter connect appairer pair qr code relais relay reseau local network",
        &["phone"],
        true,
        false,
    ),
    about(
        Setting::Import,
        "importer import conversations claude code codex chatgpt export historique history",
        &[],
        true,
        true,
    ),
];

/// The settings file keys that are no setting a page sets, and why.
pub const NOT_SETTINGS: &[(&str, &str)] = &[
    (
        "mcp",
        "the user's MCP servers, written in the file or found in the CLIs' settings",
    ),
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

/// What a setting is found by.
pub fn about_of(setting: Setting) -> Option<&'static About> {
    ALL.iter().find(|a| a.setting == setting)
}

/// A value a palette sets at once (it travels to the host from a terminal's palette).
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Change {
    /// After how many days a conversation goes in the list's folded section (0: never).
    PutAway(u32),
    /// How the conversation list is laid out.
    ListGrouping(crate::sections::Grouping),
    /// How a thread shows its turns.
    ThreadView(crate::fold::ThreadView),
    AutoSwitch(bool),
    SmartCompact(bool),
    ResumeTurns(bool),
    Notifications(bool),
    AgentShell(crate::config::AgentShell),
    DefaultMode(Mode),
    /// The adversarial review, for the conversations that follow the settings.
    Review(bool),
    /// The Auto mode of agents' questions, for the conversations that follow the settings.
    AutoAnswers(bool),
    /// The terminal in its own scrollback (`[tui] inline`), or on a screen of its own.
    TerminalInline(bool),
}

impl Engine {
    /// Sets a value as the settings page would.
    pub fn apply_setting(&self, change: Change) {
        match change {
            Change::PutAway(days) => self
                .set_config(|c| c.put_away_days = (days != DEFAULT_PUT_AWAY_DAYS).then_some(days)),
            Change::ListGrouping(g) => self.set_config(|c| {
                c.list_grouping = (g != crate::sections::Grouping::default()).then_some(g)
            }),
            Change::ThreadView(v) => self.set_config(|c| {
                c.thread_view = (v != crate::fold::ThreadView::default()).then_some(v)
            }),
            Change::AutoSwitch(on) => self.set_switch(on),
            Change::SmartCompact(on) => self.set_smart_compact(on),
            Change::ResumeTurns(on) => self.set_config(|c| c.resume_turns = (!on).then_some(false)),
            Change::Notifications(on) => self.set_config(|c| c.notifications = on.then_some(true)),
            Change::AgentShell(shell) => {
                self.set_config(|c| c.agent_shell = shell);
                // The accounts' agents take it from their next call; Git for Windows installed
                // meanwhile is seen now, and a1pa's own copy comes where Bash needs one. Off
                // this thread: it looks at the disk. Shared with it.
                let inner = std::sync::Arc::clone(&self.inner);
                self.inner.rt.spawn_blocking(move || {
                    inner.look_for_bash();
                    inner.rebuild_providers();
                    crate::own_git::ensure(&inner);
                });
            }
            Change::DefaultMode(mode) => self.set_config(|c| c.default_mode = mode),
            Change::Review(on) => self.set_config(|c| c.review = (!on).then_some(false)),
            Change::AutoAnswers(on) => {
                self.set_config(|c| c.auto_answers = on.then_some(true));
                // Turned on: the questions waiting in the conversations that follow it take
                // their recommended choice now.
                self.inner.auto_everywhere();
            }
            Change::TerminalInline(on) => self.set_config(|c| {
                c.tui.inline = on;
                c.unknown.forget_tui_inline();
            }),
        }
    }

    /// The automatic switch on or off; turned on the first time, it goes through every
    /// connector in their order, and an account moves on at 90 % of its window.
    pub fn set_switch(&self, on: bool) {
        self.set_config(|c| {
            c.switch.enabled = on;
            if c.switch.order.is_empty() {
                // Accounts and keys: an agent of the user's, or the demo, is never switched to.
                c.switch.order = c
                    .connectors
                    .iter()
                    .filter(|k| k.kind.is_account() || k.kind.costs_money())
                    .map(|k| k.id.clone())
                    .collect();
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;

    /// Every section of the index holds settings and has its name in both languages; the
    /// settings come in the sections' order, as the page and the palettes list them.
    #[test]
    fn the_sections_hold_the_settings_in_the_pages_order() {
        for section in SECTIONS {
            assert!(
                ALL.iter().any(|a| section_of(a.setting) == section),
                "{section:?} holds nothing"
            );
        }
        for (name, fr, en) in said::ALL {
            assert!(!fr.is_empty() && !en.is_empty(), "{name}");
        }
        let at = |s: Setting| SECTIONS.iter().position(|x| *x == section_of(s));
        assert!(
            ALL.windows(2).all(|w| at(w[0].setting) <= at(w[1].setting)),
            "the settings follow the sections"
        );
    }

    /// Each settings file key is a setting, or says why not. The pattern names every field
    /// of `Config`: a new one does not compile until it is placed here.
    #[test]
    fn every_key_of_the_settings_file_is_a_setting_or_says_why_not() {
        let Config {
            theme: _,
            // Given with the theme of one's own: its two fields in the appearance.
            theme_colors: _,
            language: _,
            git_panel: _,
            default_pick: _,
            default_mode: _,
            smart_compact: _,
            resume_turns: _,
            review: _,
            notifications: _,
            auto_answers: _,
            agent_shell: _,
            handoff: _,
            rules: _,
            compactor: _,
            switch: _,
            connectors: _,
            prices: _,
            tui: _,
            favorite_models: _,
            hidden_models: _,
            hidden_entries: _,
            put_away_days: _,
            list_grouping: _,
            thread_view: _,
            commit_model: _,
            goal_judge: _,
            review_model: _,
            skills: _,
            text_scale: _,
            signature: _,
            phone: _,
            dictation: _,
            presets: _,
            mcp: _,
            unknown: _,
        } = Config::default();
        let fields = [
            "theme",
            "language",
            "git_panel",
            "default_pick",
            "default_mode",
            "smart_compact",
            "resume_turns",
            "review",
            "notifications",
            "auto_answers",
            "agent_shell",
            "handoff",
            "rules",
            "compactor",
            "switch",
            "connector",
            "prices",
            "tui",
            "favorite_models",
            "hidden_models",
            "hidden_entries",
            "put_away_days",
            "list_grouping",
            "thread_view",
            "commit_model",
            "goal_judge",
            "review_model",
            "skills",
            "text_scale",
            "signature",
            "phone",
            "dictation",
            "preset",
            "mcp",
        ];
        for field in fields {
            let set = ALL.iter().any(|a| a.keys.contains(&field));
            let why = NOT_SETTINGS.iter().any(|(k, _)| *k == field);
            assert!(set != why, "{field}: a setting, or a reason it is none");
        }
        for a in ALL {
            // The shell of the agents is a setting of Windows alone.
            assert!(
                a.window || a.terminal || a.setting == Setting::AgentShell,
                "{:?} shows nowhere",
                a.setting
            );
            assert!(!a.words.is_empty());
            for key in a.keys {
                assert!(fields.contains(key), "{key} is no settings key");
            }
        }
    }
}
