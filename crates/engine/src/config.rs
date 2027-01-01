//! The user's settings: connectors, defaults, automatic switch (AGENTS.md §5,
//! docs/CONNECTORS.md). One TOML file; written whole, atomically, off the caller's thread.
//!
//! A file that can't be read is never written over as it is: it is kept aside first
//! (`config.toml.bad`), and whatever of it still reads (each connector on its own) is kept.
//! What this version does not know (keys or connectors a newer one wrote) is written back as it
//! was.

use std::collections::BTreeMap;
use std::path::PathBuf;

use alpaa_core::Pick;
use serde::{Deserialize, Serialize};

mod agent;
mod choices;
mod cli;
mod file;
mod fronts;
mod paths;
mod server;
mod switch;
mod unknown;
pub use agent::{AgentModelSettings, AgentProfileSettings, AgentProtocol, AgentSettings};
pub use choices::{AgentShell, ThemeChoice, ThemeColors};
pub use cli::{CliSettings, OwnModels, same_start};
pub use fronts::{PhoneConfig, TuiConfig, TuiTheme};
pub use paths::Paths;
pub use server::{CacheStyle, Protocol, ServerModelSettings, ServerSettings};
pub use switch::{LINE_MAX, LINE_MIN, SwitchConfig};
pub use unknown::Unknown;

/// What a connector is (docs/CONNECTORS.md §1).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ConnectorKind {
    /// A ChatGPT account, through the official Codex CLI.
    ChatgptAccount,
    /// An OpenAI API key.
    OpenaiApi,
    /// An Anthropic (Claude) account, through the official Claude Code CLI.
    AnthropicAccount,
    /// An Anthropic API key.
    AnthropicApi,
    /// A server of the user's own: any endpoint speaking Chat Completions, Responses or
    /// Messages, a model on the machine included (`ConnectorConfig::server`).
    Server,
    /// A coding agent of the user's own, through the Agent Client Protocol
    /// (`ConnectorConfig::agent`).
    Agent,
    /// A Google account (Google AI Pro, Ultra, or a free one), through Google's Antigravity CLI
    /// over the Agent Client Protocol (`crate::google`): what it offers is kept as an agent's
    /// (`ConnectorConfig::agent`), how it starts as an account's (`ConnectorConfig::cli`).
    GoogleAccount,
    /// A local fake, for demos and screenshots.
    Demo,
}

impl ConnectorKind {
    pub fn is_account(self) -> bool {
        matches!(
            self,
            ConnectorKind::ChatgptAccount
                | ConnectorKind::AnthropicAccount
                | ConnectorKind::GoogleAccount
        )
    }

    /// Whether its CLI loads a1pa's plugin folder (the skills it lists itself): Claude Code's
    /// and Codex's accounts; agy (a Google account) takes none, its skills go as an agent's.
    pub fn loads_plugin(self) -> bool {
        matches!(
            self,
            ConnectorKind::ChatgptAccount | ConnectorKind::AnthropicAccount
        )
    }

    /// Whether it is driven over the Agent Client Protocol: an agent, or a Google account, whose
    /// models, efforts and profiles are read from its sessions.
    pub fn speaks_acp(self) -> bool {
        matches!(self, ConnectorKind::Agent | ConnectorKind::GoogleAccount)
    }

    /// Whether its calls cost money (a key, a server): the automatic switch takes it only where
    /// the user lets it (`SwitchConfig::paid`), or in their own order.
    pub fn costs_money(self) -> bool {
        matches!(
            self,
            ConnectorKind::AnthropicApi | ConnectorKind::OpenaiApi | ConnectorKind::Server
        )
    }

    /// Whether its connection is the program's own, which a1pa opens again in one gesture
    /// (an account's CLI, an agent's sign-in): "Reconnect" signs it in rather than opening
    /// the settings.
    pub fn signs_in(self) -> bool {
        self.is_account() || self == ConnectorKind::Agent
    }

    /// The name shown to the user.
    pub fn label(self) -> &'static str {
        match self {
            ConnectorKind::ChatgptAccount => "ChatGPT account",
            ConnectorKind::OpenaiApi => "OpenAI API",
            ConnectorKind::AnthropicAccount => "Anthropic account",
            ConnectorKind::AnthropicApi => "Anthropic API",
            ConnectorKind::Server => "Server",
            ConnectorKind::Agent => "Agent",
            ConnectorKind::GoogleAccount => "Google account",
            ConnectorKind::Demo => "Demo",
        }
    }
}

/// One way to reach a provider with one account.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConnectorConfig {
    pub id: String,
    pub kind: ConnectorKind,
    /// The user's name for it ("Perso", "Boulot").
    pub name: String,
    /// API connectors: the key, as typed (no keychain, no encryption: AGENTS.md §3).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    /// Another endpoint (compatible APIs, tests).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_url: Option<String>,
    /// Account connectors: the CLI's own config folder for this account.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub config_dir: Option<PathBuf>,
    /// A server of the user's own: its protocol, headers, timeout and models.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server: Option<ServerSettings>,
    /// A coding agent of the user's own: how it starts, its models.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent: Option<AgentSettings>,
    /// An account's CLI, when the user changed how it starts: program, arguments, variables.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cli: Option<CliSettings>,
    /// Models the user added by hand, and their names for models.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub own_models: Option<OwnModels>,
}

/// The text size by default, in percent; and after how many days a conversation is put away.
pub const DEFAULT_TEXT_SCALE: u32 = 100;
pub const DEFAULT_PUT_AWAY_DAYS: u32 = 7;
/// After how many days among the settled ones a conversation goes to the trash on its own
/// (`purge`): the user's choice of 2026-12-17.
pub const DEFAULT_TRASH_SETTLED_DAYS: u32 = 7;
/// The foot of the window's list: "Connect your phone" (or the phone icon once one is paired),
/// a row the user can hide (`Config::hidden_entries`); "Import conversations" always shows
/// (the user's choice), an "import" an older build wrote there is kept and read as nothing.
pub const ENTRY_PHONE: &str = "phone";
/// The machine's processors and memory, live, above that row (`machine::meter`): shown unless the
/// user hid it (a right click, the palette, the settings).
pub const ENTRY_MACHINE: &str = "machine";

impl Config {
    /// Whether the user hid the foot's row `entry` (`ENTRY_PHONE`, `ENTRY_MACHINE`).
    pub fn entry_hidden(&self, entry: &str) -> bool {
        self.hidden_entries.iter().any(|e| e == entry)
    }

    /// The text size, in percent of the default.
    pub fn text_scale(&self) -> u32 {
        self.text_scale.unwrap_or(DEFAULT_TEXT_SCALE)
    }

    /// After how many days without activity a conversation is put away (0: never).
    pub fn put_away_days(&self) -> u32 {
        self.put_away_days.unwrap_or(DEFAULT_PUT_AWAY_DAYS)
    }

    /// After how many days among the settled ones a conversation goes to the trash (0: never).
    pub fn trash_settled_days(&self) -> u32 {
        self.trash_settled_days
            .unwrap_or(DEFAULT_TRASH_SETTLED_DAYS)
    }

    /// How the conversation list is laid out: by project (the default), or flat.
    pub fn list_grouping(&self) -> crate::sections::Grouping {
        self.list_grouping.unwrap_or_default()
    }

    /// How a thread shows its turns: every step (the default), or finished turns folded.
    pub fn thread_view(&self) -> crate::fold::ThreadView {
        self.thread_view.unwrap_or_default()
    }

    /// The background and the accent of a theme of one's own, read (`0xrrggbb`); None while
    /// either is missing or is not a color.
    pub fn custom_theme(&self) -> Option<(u32, u32)> {
        let colors = self.theme_colors.as_ref()?;
        let read = crate::palette::signature::parse_hex;
        Some((read(&colors.background)?, read(&colors.accent)?))
    }

    /// The signature color (`palette::signature`): pink unless the user picks another.
    pub fn signature(&self) -> crate::palette::Signature {
        self.signature.clone().unwrap_or_default()
    }

    /// Whether a turn cut by a restart (a crash, a quit, an update) goes on by itself at the next
    /// start (`resume`): on unless the user turns it off.
    pub fn resume_turns(&self) -> bool {
        self.resume_turns.unwrap_or(true)
    }

    /// Whether a1pa's own reviewer reads a turn's work (`review`), in the conversations that
    /// follow the settings: off unless the user turns it on.
    pub fn review(&self) -> bool {
        self.review.unwrap_or(false)
    }

    /// Whether the API keys keep their cache an hour where the provider offers it (Anthropic's,
    /// docs/CONNECTORS.md §6.20): off unless the user turns it on.
    pub fn long_cache(&self) -> bool {
        self.long_cache == Some(true)
    }

    /// Whether a1pa looks for a newer version now and then and puts it in place (`update`): on
    /// unless the user turns it off.
    pub fn auto_update(&self) -> bool {
        self.auto_update.unwrap_or(true)
    }

    /// Whether the system says, while a1pa is not in front, that a long turn ended or that a
    /// conversation waits for the user (`notify`): off unless the user turns it on (their choice).
    pub fn notifications(&self) -> bool {
        self.notifications.unwrap_or(false)
    }

    /// Whether an agent's question that carries a recommended choice takes it on its own (the
    /// Auto mode of decisions, `questions`), in the conversations that follow the settings: off
    /// unless the user turns it on.
    pub fn auto_answers(&self) -> bool {
        self.auto_answers.unwrap_or(false)
    }

    /// Whether a working copy is tidied once its work is merged (`copies::tidy`): off unless
    /// the user turns it on.
    pub fn tidy_copies(&self) -> bool {
        self.tidy_copies.unwrap_or(false)
    }

    /// The bytes of earlier messages a new agent session receives, capped at 64 000.
    pub fn handoff(&self) -> usize {
        let bytes = self.handoff.unwrap_or(crate::chat::native::HANDOFF as u32) as usize;
        bytes.min(crate::chat::native::HANDOFF_MAX)
    }
}

fn is_system_language(choice: &crate::lang::LanguageChoice) -> bool {
    *choice == crate::lang::LanguageChoice::System
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Config {
    #[serde(default)]
    pub theme: ThemeChoice,
    /// The colors of a theme of one's own (`ThemeChoice::Custom`), kept when another theme is
    /// chosen so that coming back finds them; nothing written until they are given.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "choices::lenient_colors"
    )]
    pub theme_colors: Option<ThemeColors>,
    /// The interface's language: the system's unless the user picks one.
    #[serde(default, skip_serializing_if = "is_system_language")]
    pub language: crate::lang::LanguageChoice,
    /// The git panel beside the conversation, open or not.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub git_panel: bool,
    /// The window's list of conversations, as wide as the user dragged it (logical pixels);
    /// None: its own width, never written.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub list_width: Option<u32>,
    /// What new conversations run on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_pick: Option<Pick>,
    /// How freely a conversation's coding agent acts, unless the conversation says otherwise
    /// (docs/CONNECTORS.md §6.2): full access by default, never written then.
    #[serde(default, skip_serializing_if = "alpaa_core::Mode::is_default")]
    pub default_mode: alpaa_core::Mode,
    /// Turns cut by a restart go on by themselves (`Config::resume_turns`); None: on, the
    /// default, never written.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resume_turns: Option<bool>,
    /// The adversarial review (`Config::review`); None: off, the default, never written.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub review: Option<bool>,
    /// The system's notifications (`Config::notifications`); None: off, the default, never
    /// written.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notifications: Option<bool>,
    /// The cache kept longer on the API keys that offer it, at a dearer write (docs/CONNECTORS.md
    /// §6.20, a deviation of docs/MEMORY.md §6 the user validated on its measures, a setting of
    /// the Memory section); None: off, the default, never written.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub long_cache: Option<bool>,
    /// a1pa's own updates (`Config::auto_update`); None: on, the default, never written (`false`
    /// once turned off).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auto_update: Option<bool>,
    /// The Auto mode of agents' questions (`Config::auto_answers`); None: off, the default,
    /// never written.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auto_answers: Option<bool>,
    /// Limits the user chose for simultaneous subagents; absent at the unlimited default.
    #[serde(
        default,
        skip_serializing_if = "crate::subchats::limits::Limits::is_default"
    )]
    pub subagents: crate::subchats::limits::Limits,
    /// Shared browser preferences, absent until the user changes a default.
    #[serde(
        default,
        skip_serializing_if = "crate::browser::preferences::Preferences::is_default"
    )]
    pub browser: crate::browser::preferences::Preferences,
    /// Apps started by coding agents use the private bench on Windows unless chosen otherwise.
    /// No record at its default; unsupported platforms use the user's desktop.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "crate::bench::read_desktop"
    )]
    pub agent_apps_on_desktop: Option<bool>,
    /// Working copies tidied once their work is merged (`Config::tidy_copies`); None: off, the
    /// default, never written.
    pub tidy_copies: Option<bool>,
    /// The shell coding agents run their commands in on Windows (docs/CONNECTORS.md §6.10):
    /// Bash unless the user picks PowerShell; never written at Bash.
    #[serde(default, skip_serializing_if = "AgentShell::is_default")]
    pub agent_shell: AgentShell,
    /// The bytes a new session is handed of earlier messages (`Config::handoff`); None: the
    /// default. Written by hand.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub handoff: Option<u32>,
    /// The user's own instructions for the model.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub rules: String,
    #[serde(default)]
    pub switch: SwitchConfig,
    /// Permanent model redirection rules (`[[redirect]]`, `redirect`), in their order; empty by
    /// default and omitted from disk while empty.
    #[serde(
        default,
        rename = "redirect",
        skip_serializing_if = "Vec::is_empty",
        deserialize_with = "crate::redirect::lenient"
    )]
    pub redirects: Vec<crate::redirect::ModelRedirect>,
    #[serde(default, rename = "connector")]
    pub connectors: Vec<ConnectorConfig>,
    /// The user's own prices, by model: they replace the built-in table for it.
    #[serde(
        default,
        deserialize_with = "crate::prices::read",
        skip_serializing_if = "BTreeMap::is_empty"
    )]
    pub prices: BTreeMap<String, crate::prices::ModelPrice>,
    /// What only the terminal reads (`[tui]`): the window never shows it.
    #[serde(default, skip_serializing_if = "TuiConfig::is_default")]
    pub tui: TuiConfig,
    /// Models starred in the picker, first in their connector's list, as `connector/model`
    /// (`picks`), the latest starred last.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub favorite_models: Vec<String>,
    /// Models hidden from the picker, as `connector/model`; the settings show them again.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hidden_models: Vec<String>,
    /// The rows at the foot of the window's list the user hid (`ENTRY_PHONE`,
    /// `ENTRY_MACHINE`);
    /// a name a newer version wrote is kept as it is.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hidden_entries: Vec<String>,
    /// After how many days without activity a conversation goes in the list's folded section
    /// at the bottom (0: never); None: the default (`Config::put_away_days`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub put_away_days: Option<u32>,
    /// After how many days among the settled ones a conversation goes to the trash on its own
    /// (0: never); None: the default (`Config::trash_settled_days`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trash_settled_days: Option<u32>,
    /// How the conversation list is laid out (`sections`); None: by project, the default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub list_grouping: Option<crate::sections::Grouping>,
    /// How a thread shows its turns (`fold`); None: every step, the default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread_view: Option<crate::fold::ThreadView>,
    /// What writes commit messages (`commit_msg`); None: chosen on its own, a middle model.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub commit_model: Option<Pick>,
    /// What reviews the conversations' goals (`goal`); None: chosen on its own, a middle model.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub goal_judge: Option<Pick>,
    /// What reviews a turn's work (`review`); None: the conversation's own model.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub review_model: Option<Pick>,
    /// The connectors that make images, by id, in the order a1pa asks them (`image_gen`); empty:
    /// automatic, the default, never written (the conversation's own first, then the
    /// connectors' order).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub image_order: Vec<String>,
    /// Each skill the user set otherwise than as its conditions say (`skills::Mode`), by name;
    /// nothing written while every one is on Auto. A mode a newer version wrote is kept as it
    /// is, and followed as Auto.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub skills: BTreeMap<String, crate::skills::Setting>,
    /// The text size, in percent of the default (every size follows it); None: the default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_scale: Option<u32>,
    /// The decorative signature color, in both interfaces (`Config::signature`); None: the
    /// default. A value a newer version wrote is kept as it is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub signature: Option<crate::palette::Signature>,
    /// How phones reach this PC (docs/MOBILE.md §3): the relay off until the user turns it on,
    /// the local network once a phone is paired.
    #[serde(default, skip_serializing_if = "PhoneConfig::is_default")]
    pub phone: PhoneConfig,
    /// Dictation (`[dictation]`): its model, its language, how long it stays loaded, the user's
    /// own words.
    #[serde(
        default,
        skip_serializing_if = "crate::dictation::DictationConfig::is_default"
    )]
    pub dictation: crate::dictation::DictationConfig,
    /// The user's presets (`[[preset]]`, `presets`), in their order; none written without one.
    #[serde(
        default,
        rename = "preset",
        skip_serializing_if = "Vec::is_empty",
        deserialize_with = "crate::presets::lenient"
    )]
    pub presets: Vec<crate::presets::Preset>,
    /// What the user changed of the ready-made agents (`[[agent]]`, `ready`); none written while
    /// none changed.
    #[serde(
        default,
        rename = "agent",
        skip_serializing_if = "Vec::is_empty",
        deserialize_with = "crate::ready::lenient"
    )]
    pub agents: Vec<crate::ready::Changed>,
    /// The user's MCP servers written for a1pa (`[mcp.<name>]`: a program or an address, or
    /// `off = true` for one found elsewhere), kept as written: read where they are used
    /// (`user_mcp`), so nothing of a table is lost.
    #[serde(default, skip_serializing_if = "toml::Table::is_empty")]
    pub mcp: toml::Table,
    /// What this version does not know of the file, written back as it was.
    #[serde(skip)]
    pub unknown: Unknown,
}

impl Config {
    pub fn connector(&self, id: &str) -> Option<&ConnectorConfig> {
        self.connectors.iter().find(|c| c.id == id)
    }
}

#[cfg(test)]
mod tests;
