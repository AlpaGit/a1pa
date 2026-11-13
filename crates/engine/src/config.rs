//! The user's settings: connectors, defaults, compactor order, automatic switch (AGENTS.md §5,
//! docs/CONNECTORS.md). One TOML file; written whole, atomically, off the caller's thread.
//!
//! A file that can't be read is never written over as it is: it is kept aside first
//! (`config.toml.bad`), and whatever of it still reads (each connector on its own) is kept.
//! What this version does not know (keys or connectors a newer one wrote) is written back as it
//! was.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use alpaa_core::Pick;
use serde::{Deserialize, Serialize};

mod agent;
mod choices;
mod cli;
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
    /// A local fake, for demos and screenshots.
    Demo,
}

impl ConnectorKind {
    pub fn is_account(self) -> bool {
        matches!(
            self,
            ConnectorKind::ChatgptAccount | ConnectorKind::AnthropicAccount
        )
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
/// The foot of the window's list: "Connect your phone" (or the phone icon once one is paired),
/// the one row the user can hide (`Config::hidden_entries`); "Import conversations" always shows
/// (the user's choice), an "import" an older build wrote there is kept and read as nothing.
pub const ENTRY_PHONE: &str = "phone";

impl Config {
    /// Whether the user hid the foot's row `entry` (`ENTRY_PHONE`).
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

    /// Smart-Compact (docs/MEMORY.md §9 bis) for the conversations that follow the settings:
    /// on unless the user turns it off.
    pub fn smart_compact(&self) -> bool {
        self.smart_compact.unwrap_or(true)
    }

    /// Whether a turn cut by a restart (a crash, a quit, an update) goes on by itself at the next
    /// start (`resume`): on unless the user turns it off.
    pub fn resume_turns(&self) -> bool {
        self.resume_turns.unwrap_or(true)
    }

    /// Whether a1pa's own reviewer reads a turn's work (`review`), in the conversations that
    /// follow the settings: on unless the user turns it off.
    pub fn review(&self) -> bool {
        self.review.unwrap_or(true)
    }

    /// Whether the API keys keep their cache an hour where the provider offers it (Anthropic's,
    /// docs/CONNECTORS.md §6.20): off unless the user turns it on.
    pub fn long_cache(&self) -> bool {
        self.long_cache == Some(true)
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

    /// The bytes of earlier messages a new session of an agent is handed while Smart-Compact is
    /// off (docs/MEMORY.md §9 bis): 16 000 unless the file says otherwise, 64 000 at most.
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
    /// What new conversations run on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_pick: Option<Pick>,
    /// How freely a conversation's coding agent acts, unless the conversation says otherwise
    /// (docs/CONNECTORS.md §6.2): full access by default, never written then.
    #[serde(default, skip_serializing_if = "alpaa_core::Mode::is_default")]
    pub default_mode: alpaa_core::Mode,
    /// Smart-Compact for the conversations that follow the settings (`Config::smart_compact`);
    /// None: on, the default, never written.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub smart_compact: Option<bool>,
    /// Turns cut by a restart go on by themselves (`Config::resume_turns`); None: on, the
    /// default, never written.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resume_turns: Option<bool>,
    /// The adversarial review (`Config::review`); None: on, the default, never written.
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
    /// The Auto mode of agents' questions (`Config::auto_answers`); None: off, the default,
    /// never written.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auto_answers: Option<bool>,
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
    /// The user's own instructions, after the system prompt (docs/MEMORY.md §10).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub rules: String,
    /// What writes summaries, preferred first; empty, the light models of the connectors
    /// (`compactor`); the turn's own pick is the last resort either way.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub compactor: Vec<Pick>,
    #[serde(default)]
    pub switch: SwitchConfig,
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
    /// The rows at the foot of the window's list the user hid (`ENTRY_PHONE`);
    /// a name a newer version wrote is kept as it is.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hidden_entries: Vec<String>,
    /// After how many days without activity a conversation goes in the list's folded section
    /// at the bottom (0: never); None: the default (`Config::put_away_days`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub put_away_days: Option<u32>,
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
    /// None: missing or unreadable.
    pub fn read(path: &Path) -> Option<Config> {
        let text = fs::read_to_string(path).ok()?;
        Config::parse(&text).ok()
    }

    /// The file's settings, each connector on its own: one this version can't read (a kind
    /// added since) is kept as it was, and the rest still reads.
    pub(crate) fn parse(text: &str) -> Result<Config, toml::de::Error> {
        let mut raw: toml::Table = toml::from_str(text)?;
        let whole = raw.clone();
        let list = match raw.remove("connector") {
            Some(v @ toml::Value::Array(_)) => Some(v),
            // Not a list: the file does not read as a whole, and is salvaged.
            Some(other) => {
                raw.insert("connector".into(), other);
                None
            }
            None => None,
        };
        let mut config: Config = toml::Value::Table(raw).try_into()?;
        let (connectors, unread) = unknown::connectors(list.as_ref());
        config.connectors = connectors;
        config.unknown = Unknown::of(&whole, unread);
        config.switch.older(&whole);
        Ok(config)
    }

    /// The settings at start: defaults if there are none yet. A file that can't be read is kept
    /// aside before anything is written over it, and what still reads of it is kept: each
    /// setting on its own, each connector on its own (a connector or its key is never lost).
    pub fn load(path: &Path) -> Config {
        let bytes = match fs::read(path) {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Config::default(),
            Err(e) => {
                tracing::error!("config {}: {e}", path.display());
                crate::saver::keep_aside(path);
                return Config::default();
            }
        };
        let text = String::from_utf8_lossy(&bytes);
        match Config::parse(&text) {
            Ok(c) => c,
            Err(e) => {
                tracing::warn!("config {}: {e}", path.display());
                crate::saver::keep_aside(path);
                Config::salvage(&text)
            }
        }
    }

    /// What still reads of a file whose whole does not.
    fn salvage(text: &str) -> Config {
        fn get<T: serde::de::DeserializeOwned>(t: &toml::Table, key: &str) -> Option<T> {
            t.get(key).and_then(|v| v.clone().try_into().ok())
        }
        fn each<T: serde::de::DeserializeOwned>(t: &toml::Table, key: &str) -> Vec<T> {
            match t.get(key) {
                Some(toml::Value::Array(items)) => items
                    .iter()
                    .filter_map(|v| v.clone().try_into().ok())
                    .collect(),
                _ => Vec::new(),
            }
        }
        /// A list read as the whole file reads it (`lenient`: what a newer version wrote in an
        /// item kept in it), so a line is never lost to the salvage. Empty: absent or no list.
        fn kept<T>(
            t: &toml::Table,
            key: &str,
            lenient: fn(toml::Value) -> Result<Vec<T>, toml::de::Error>,
        ) -> Vec<T> {
            // Cloned: the reader takes its value, and the table stays whole for `Unknown`.
            t.get(key)
                .and_then(|v| lenient(v.clone()).ok())
                .unwrap_or_default()
        }
        let Ok(table) = toml::from_str::<toml::Table>(text) else {
            return Config::default();
        };
        let d = Config::default();
        let (connectors, unread) = unknown::connectors(table.get("connector"));
        Config {
            unknown: Unknown::of(&table, unread),
            theme: get(&table, "theme").unwrap_or(d.theme),
            theme_colors: get(&table, "theme_colors"),
            language: get(&table, "language").unwrap_or(d.language),
            git_panel: get(&table, "git_panel").unwrap_or(d.git_panel),
            default_pick: get(&table, "default_pick"),
            default_mode: get(&table, "default_mode").unwrap_or(d.default_mode),
            smart_compact: get(&table, "smart_compact"),
            resume_turns: get(&table, "resume_turns"),
            review: get(&table, "review"),
            notifications: get(&table, "notifications"),
            long_cache: get(&table, "long_cache"),
            auto_answers: get(&table, "auto_answers"),
            tidy_copies: get(&table, "tidy_copies"),
            agent_shell: get(&table, "agent_shell").unwrap_or(d.agent_shell),
            handoff: get(&table, "handoff"),
            rules: get(&table, "rules").unwrap_or(d.rules),
            compactor: each(&table, "compactor"),
            switch: {
                let mut switch: SwitchConfig = get(&table, "switch").unwrap_or(d.switch);
                switch.older(&table);
                switch
            },
            tui: get(&table, "tui").unwrap_or(d.tui),
            favorite_models: get(&table, "favorite_models").unwrap_or(d.favorite_models),
            hidden_models: get(&table, "hidden_models").unwrap_or(d.hidden_models),
            hidden_entries: each(&table, "hidden_entries"),
            text_scale: get(&table, "text_scale"),
            commit_model: get(&table, "commit_model"),
            goal_judge: get(&table, "goal_judge"),
            review_model: get(&table, "review_model"),
            image_order: each(&table, "image_order"),
            skills: get(&table, "skills").unwrap_or_default(),

            put_away_days: get(&table, "put_away_days"),
            list_grouping: get(&table, "list_grouping"),
            thread_view: get(&table, "thread_view"),
            signature: get(&table, "signature"),
            phone: get(&table, "phone").unwrap_or(d.phone),
            dictation: get(&table, "dictation").unwrap_or(d.dictation),
            presets: kept(&table, "preset", crate::presets::lenient),
            agents: kept(&table, "agent", crate::ready::lenient),
            mcp: get(&table, "mcp").unwrap_or_default(),
            connectors,
            prices: {
                let mut prices = BTreeMap::new();
                if let Some(t) = table.get("prices").and_then(toml::Value::as_table) {
                    crate::prices::gather(t, "", &mut prices);
                }
                prices
            },
        }
    }

    /// The file's content; None (logged) if it can't be serialized: the file is then left as
    /// it is rather than emptied.
    pub fn to_bytes(&self) -> Option<Vec<u8>> {
        match self.to_text() {
            Ok(text) => Some(text.into_bytes()),
            Err(e) => {
                tracing::error!("serializing the config: {e}");
                None
            }
        }
    }

    /// Written beside it, then moved in place, on the caller's thread (tests, tools).
    pub fn write(&self, path: &Path) -> std::io::Result<()> {
        let text = self.to_text().map_err(std::io::Error::other)?;
        crate::saver::write_atomic(path, text.as_bytes())
    }

    /// The file: what this version knows, then what it kept of the rest.
    fn to_text(&self) -> Result<String, toml::ser::Error> {
        let mut table = match toml::Value::try_from(self)? {
            toml::Value::Table(t) => t,
            _ => toml::Table::new(),
        };
        self.unknown.restore(&mut table);
        toml::to_string_pretty(&table)
    }

    pub fn connector(&self, id: &str) -> Option<&ConnectorConfig> {
        self.connectors.iter().find(|c| c.id == id)
    }
}

#[cfg(test)]
mod tests;
