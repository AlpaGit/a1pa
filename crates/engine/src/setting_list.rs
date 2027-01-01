//! Every setting the user sets, as a palette finds it (in both interfaces): words to find it by,
//! in French and in English, and the settings file keys it writes. A palette sets a value at
//! once (`Change`) or opens the settings on its section. A test keeps the list whole: each key
//! of the settings file is a setting here, or says why it is none.

use alpaa_core::Mode;

use crate::Engine;
pub use crate::chat::switch::change::SwitchChange;
use crate::config::{DEFAULT_PUT_AWAY_DAYS, DEFAULT_TRASH_SETTLED_DAYS};

mod all;
mod held;
pub mod words;

pub use all::{ALL, NOT_SETTINGS};
pub use held::{group_of, held};

/// A setting, as the settings page shows it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Setting {
    Connectors,
    /// The user's presets of a model, its effort, speed and mode (`presets`).
    Presets,
    /// The ready-made agents an agent starts by name (`ready`).
    ReadyAgents,
    /// Simultaneous subagents and delegation through a1pa (`subchats::limits`).
    Subagents,
    HiddenModels,
    Theme,
    Browser,
    TextSize,
    PutAway,
    /// After how many days among the settled ones a conversation goes to the trash (`purge`).
    TrashSettled,
    ListGrouping,
    /// The machine's processors and memory at the foot of the window's list
    /// (`config::ENTRY_MACHINE`).
    MachineMeter,
    /// How a thread shows its turns: whole, or finished turns folded (`fold`).
    ThreadView,
    Language,
    Signature,
    Rules,
    AutoSwitch,
    /// Permanent model redirection rules (`redirect`).
    ModelRedirects,
    ResumeTurns,
    /// An API key's cache kept an hour where its provider offers it (`Config::long_cache`).
    LongCache,
    /// The system's notifications while a1pa is not in front (`notify`).
    Notifications,
    /// The scheduled tasks: a new conversation at fixed times (`schedules`).
    Schedules,
    /// The shell coding agents run their commands in, on Windows.
    AgentShell,
    AgentApps,
    /// The skills, a1pa's and the user's (`skills`).
    Skills,
    /// a1pa's own review of a turn's work (`review`).
    Review,
    /// The Auto mode of agents' questions: the recommended choice taken at once (`questions`).
    AutoAnswers,
    /// Working copies tidied once their work is merged (`Config::tidy_copies`).
    TidyCopies,
    /// Claude Code or Codex started outside a1pa, tied to its conversations (`outside`).
    OutsideAgents,
    /// The user's MCP servers in a1pa's own turns (`user_mcp`).
    McpServers,
    DefaultMode,
    CommitModel,
    /// What reviews the conversations' goals (`goal`).
    GoalJudge,
    /// What reviews a turn's work (`review`).
    ReviewModel,
    /// Which connector makes the images an agent asks for, in what order (`image_gen`).
    ImageModel,
    Import,
    /// The phones (docs/MOBILE.md): connect one, the paired ones, their routes.
    Phone,
    /// The terminal's colors: only the terminal shows it.
    TerminalTheme,
    /// Dictation: its language, its model, how long it stays loaded, the user's words.
    Dictation,
    /// The window's keys, each action's (`keys`).
    Keys,
    /// a1pa's version, its update, the diagnostic to copy, the folder of its logs.
    About,
    /// a1pa looks for a newer version now and then and puts it in place (`update`).
    AutoUpdate,
}

/// The settings page's sections, grouped by subject, in the page's order: its index lists them,
/// and the terminal orders its settings the same way.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Section {
    /// The providers, their accounts and keys, and the automatic switch between them.
    Connectors,
    /// The models hidden from the picker, the models of commit messages, reviews and images.
    Models,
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
    /// Turns resumed after a restart and the cache kept an hour.
    Memory,
    Phone,
    Import,
    /// The window's keys, each action's, changed by pressing them (`keys`).
    Keys,
    /// a1pa's version, its update, its diagnostic and logs.
    About,
}

/// Every section, in the page's order.
pub const SECTIONS: [Section; 13] = [
    Section::Connectors,
    Section::Models,
    Section::Appearance,
    Section::Conversations,
    Section::Schedules,
    Section::Dictation,
    Section::Agents,
    Section::Skills,
    Section::Memory,
    Section::Phone,
    Section::Import,
    Section::Keys,
    Section::About,
];

/// The section a setting is shown in.
pub fn section_of(setting: Setting) -> Section {
    match setting {
        Setting::Connectors | Setting::AutoSwitch | Setting::ModelRedirects => Section::Connectors,
        Setting::Presets
        | Setting::HiddenModels
        | Setting::CommitModel
        | Setting::GoalJudge
        | Setting::ReviewModel
        | Setting::ImageModel => Section::Models,
        Setting::Theme
        | Setting::Browser
        | Setting::Signature
        | Setting::TextSize
        | Setting::ThreadView
        | Setting::Language
        | Setting::TerminalTheme => Section::Appearance,
        Setting::ListGrouping
        | Setting::MachineMeter
        | Setting::PutAway
        | Setting::TrashSettled
        | Setting::Notifications => Section::Conversations,
        Setting::Schedules => Section::Schedules,
        Setting::Dictation => Section::Dictation,
        Setting::Rules
        | Setting::DefaultMode
        | Setting::AgentShell
        | Setting::AgentApps
        | Setting::Review
        | Setting::AutoAnswers
        | Setting::TidyCopies
        | Setting::ReadyAgents
        | Setting::Subagents
        | Setting::OutsideAgents
        | Setting::McpServers => Section::Agents,
        Setting::Skills => Section::Skills,
        Setting::ResumeTurns | Setting::LongCache => Section::Memory,
        Setting::Phone => Section::Phone,
        Setting::Import => Section::Import,
        Setting::Keys => Section::Keys,
        Setting::About | Setting::AutoUpdate => Section::About,
    }
}

/// The sections' names, and a setting's words both interfaces show, in French and in English
/// (AGENTS.md §9).
pub mod said {
    crate::texts! {
            section_connectors { fr: "Connecteurs", en: "Connectors" }
            section_models { fr: "Modèles", en: "Models" }
            section_appearance { fr: "Apparence", en: "Appearance" }
            section_conversations { fr: "Conversations", en: "Conversations" }
            section_dictation { fr: "Dictée", en: "Dictation" }
            section_agents { fr: "Agents", en: "Agents" }
            section_memory { fr: "Mémoire", en: "Memory" }
            section_phone { fr: "Téléphone", en: "Phone" }
            section_import { fr: "Importer", en: "Import" }
            section_keys { fr: "Raccourcis", en: "Shortcuts" }
            section_about { fr: "À propos", en: "About" }
            /// The cache kept an hour (`Setting::LongCache`), as the settings page names it.
            long_cache { fr: "Cache d'une heure des clés Anthropic", en: "One-hour cache for Anthropic keys" }
            long_cache_body {
                fr: "Une pause de moins d'une heure ne fait plus expirer le cache : le tour suivant le relit au lieu de le réécrire. Chaque écriture coûte 2 fois l'entrée au lieu de 1,25 fois.",
                en: "A pause under an hour no longer lets the cache expire: the next turn reads it rather than writing it again. Each write costs 2 times the input instead of 1.25 times.",
            }
            long_cache_on { fr: "Garder le cache une heure (clés Anthropic)", en: "Keep the cache an hour (Anthropic keys)" }
            long_cache_off { fr: "Ne plus garder le cache une heure", en: "Stop keeping the cache an hour" }
    }
}

/// A section's name, as its index and its title say it.
pub fn section_name(section: Section) -> &'static str {
    match section {
        Section::Connectors => said::section_connectors(),
        Section::Models => said::section_models(),
        Section::Appearance => said::section_appearance(),
        Section::Conversations => said::section_conversations(),
        Section::Schedules => crate::schedules::said::schedules_title(),
        Section::Dictation => said::section_dictation(),
        Section::Agents => said::section_agents(),
        Section::Skills => crate::skills::said::title(),
        Section::Memory => said::section_memory(),
        Section::Phone => said::section_phone(),
        Section::Import => said::section_import(),
        Section::Keys => said::section_keys(),
        Section::About => said::section_about(),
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

/// What a setting is found by.
pub fn about_of(setting: Setting) -> Option<&'static About> {
    ALL.iter().find(|a| a.setting == setting)
}

/// A value a palette sets at once (it travels to the host from a terminal's palette).
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Change {
    /// After how many days a conversation goes in the list's folded section (0: never).
    PutAway(u32),
    /// After how many days among the settled ones a conversation goes to the trash (0: never).
    TrashSettled(u32),
    /// How the conversation list is laid out.
    ListGrouping(crate::sections::Grouping),
    /// How a thread shows its turns.
    ThreadView(crate::fold::ThreadView),
    AutoSwitch(bool),
    ResumeTurns(bool),
    /// An API key's cache kept an hour where its provider offers it.
    LongCache(bool),
    Notifications(bool),
    AgentShell(crate::config::AgentShell),
    AgentApps(bool),
    DefaultMode(Mode),
    Subagents(crate::subchats::limits::Limits),
    /// The adversarial review, for the conversations that follow the settings.
    Review(bool),
    /// The Auto mode of agents' questions, for the conversations that follow the settings.
    AutoAnswers(bool),
    TidyCopies(bool),
    /// The terminal in its own scrollback (`[tui] inline`), or on a screen of its own.
    TerminalInline(bool),
    /// The interfaces' theme (the terminal's too, in a1pa's colors), chosen in a terminal: the
    /// window follows it.
    Theme(crate::config::ThemeChoice),
    /// The interfaces' language, chosen in a terminal: the window follows it.
    Language(crate::lang::LanguageChoice),
    /// a1pa's own updates looked for now and then (`update`).
    AutoUpdate(bool),
}

impl Engine {
    /// Sets a value as the settings page would.
    pub fn apply_setting(&self, change: Change) {
        match change {
            Change::PutAway(days) => self
                .set_config(|c| c.put_away_days = (days != DEFAULT_PUT_AWAY_DAYS).then_some(days)),
            Change::TrashSettled(days) => self.set_config(|c| {
                c.trash_settled_days = (days != DEFAULT_TRASH_SETTLED_DAYS).then_some(days)
            }),
            Change::ListGrouping(g) => self.set_config(|c| {
                c.list_grouping = (g != crate::sections::Grouping::default()).then_some(g)
            }),
            Change::ThreadView(v) => self.set_config(|c| {
                c.thread_view = (v != crate::fold::ThreadView::default()).then_some(v)
            }),
            Change::AutoSwitch(on) => self.set_switch(on),
            Change::ResumeTurns(on) => self.set_config(|c| c.resume_turns = (!on).then_some(false)),
            // The connectors are built again with it (`Inner::set_config`).
            Change::LongCache(on) => self.set_config(|c| c.long_cache = on.then_some(true)),
            Change::Notifications(on) => self.set_config(|c| c.notifications = on.then_some(true)),
            // Read at each look's time (`update`): nothing else to start or stop.
            Change::AutoUpdate(on) => {
                self.set_config(|c| c.auto_update = (!on).then_some(false));
                // Turned on: a look now, not at the next one's time.
                if on {
                    self.check_update();
                }
            }
            Change::AgentApps(desktop) => self.set_config(|c| {
                c.agent_apps_on_desktop = desktop.then_some(true);
                c.unknown.forget_agent_apps();
            }),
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
            Change::Subagents(limits) => self.set_config(|c| {
                c.subagents = limits;
                c.unknown.forget_subagents();
            }),
            Change::Review(on) => self.set_config(|c| c.review = on.then_some(true)),
            Change::TidyCopies(on) => self.set_config(|c| c.tidy_copies = on.then_some(true)),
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
            Change::Theme(theme) => self.set_config(|c| c.theme = theme),
            Change::Language(language) => self.set_config(|c| c.language = language),
        }
    }

    /// The model that writes commit messages: one picked, or automatic (None).
    pub fn set_commit_model(&self, pick: Option<alpaa_core::Pick>) {
        self.set_config(|c| c.commit_model = pick);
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
            browser: _,
            // Given with the theme of one's own: its two fields in the appearance.
            theme_colors: _,
            language: _,
            git_panel: _,
            list_width: _,
            default_pick: _,
            default_mode: _,
            subagents: _,
            resume_turns: _,
            review: _,
            notifications: _,
            long_cache: _,
            auto_update: _,
            auto_answers: _,
            tidy_copies: _,
            agent_shell: _,
            agent_apps_on_desktop: _,
            handoff: _,
            rules: _,
            switch: _,
            redirects: _,
            connectors: _,
            prices: _,
            tui: _,
            favorite_models: _,
            hidden_models: _,
            hidden_entries: _,
            put_away_days: _,
            trash_settled_days: _,
            list_grouping: _,
            thread_view: _,
            commit_model: _,
            goal_judge: _,
            review_model: _,
            image_order: _,
            skills: _,
            text_scale: _,
            signature: _,
            phone: _,
            dictation: _,
            presets: _,
            agents: _,
            mcp: _,
            unknown: _,
        } = Config::default();
        let fields = [
            "theme",
            "browser",
            "language",
            "git_panel",
            "list_width",
            "default_pick",
            "default_mode",
            "subagents",
            "resume_turns",
            "review",
            "notifications",
            "long_cache",
            "auto_update",
            "auto_answers",
            "tidy_copies",
            "agent_shell",
            "agent_apps_on_desktop",
            "handoff",
            "rules",
            "switch",
            "redirect",
            "connector",
            "prices",
            "tui",
            "favorite_models",
            "hidden_models",
            "hidden_entries",
            "put_away_days",
            "trash_settled_days",
            "list_grouping",
            "thread_view",
            "commit_model",
            "goal_judge",
            "review_model",
            "image_order",
            "skills",
            "text_scale",
            "signature",
            "phone",
            "dictation",
            "preset",
            "agent",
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
