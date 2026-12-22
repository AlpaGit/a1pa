//! The settings file: read at start (a file that does not parse is kept aside, and what still
//! reads of it is kept), parsed each connector on its own, and written back whole with what this
//! version does not know.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use super::{Config, SwitchConfig, Unknown, unknown};

/// What becomes of a settings file that does not parse, once what still reads of it is read.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Broken {
    /// Copied beside itself: the first write goes over it.
    KeepAside,
    Leave,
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

    /// The settings at start: defaults if there are none yet. A file that does not parse is kept
    /// aside before anything is written over it, and what still reads of it is kept: each
    /// setting on its own, each connector on its own (a connector or its key is never lost).
    pub fn load(path: &Path) -> Config {
        Config::load_read(path, Broken::KeepAside).0
    }

    /// `load` for who only reads: a file that does not parse is read for what it still says, and
    /// left alone, with no copy beside it.
    pub fn peek(path: &Path) -> Config {
        Config::load_read(path, Broken::Leave).0
    }

    /// `load`, the saver told the very bytes it read (`Saver::knew`): the first write merges
    /// from them, so what another process writes from then on is never lost. A file that could
    /// not be read, even tried again, is known as nothing: the first write merges with what it
    /// holds by then, and none goes while it still can't be read (`Saver::write`), so the
    /// defaults never take the place of the user's settings.
    pub(crate) fn load_known(path: &Path, saver: &crate::saver::Saver) -> Config {
        let (config, read) = Config::load_read(path, Broken::KeepAside);
        if let Some(bytes) = read {
            let _writes = saver.hold();
            // Owned: the saver's book keeps the path of each file it knows.
            saver.knew(path.to_path_buf(), bytes);
        }
        config
    }

    /// `load`, and the bytes read (None: no file, or none that could be read).
    fn load_read(path: &Path, broken: Broken) -> (Config, Option<Vec<u8>>) {
        let bytes = match crate::saver::read_tried(path) {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return (Config::default(), None),
            // Not copied aside: a file that can't be read can't be copied either, and none is
            // written over unread (`Saver::write`).
            Err(e) => {
                tracing::error!("config {}: {e}", path.display());
                return (Config::default(), None);
            }
        };
        let mut config = {
            let text = String::from_utf8_lossy(&bytes);
            match Config::parse(&text) {
                Ok(c) => c,
                Err(e) => {
                    tracing::warn!("config {}: {e}", path.display());
                    if broken == Broken::KeepAside {
                        crate::saver::keep_aside(path);
                    }
                    Config::salvage(&text)
                }
            }
        };
        // A file written before the settings kept them grouped, or by hand: grouped from the
        // start, in every list.
        crate::providers::group(&mut config.connectors);
        (config, Some(bytes))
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
            list_width: get(&table, "list_width"),
            default_pick: get(&table, "default_pick"),
            default_mode: get(&table, "default_mode").unwrap_or(d.default_mode),
            resume_turns: get(&table, "resume_turns"),
            agent_apps_on_desktop: get(&table, "agent_apps_on_desktop"),
            review: get(&table, "review"),
            notifications: get(&table, "notifications"),
            long_cache: get(&table, "long_cache"),
            auto_update: get(&table, "auto_update"),
            auto_answers: get(&table, "auto_answers"),
            subagents: get(&table, "subagents").unwrap_or_default(),
            browser: get(&table, "browser").unwrap_or_default(),
            tidy_copies: get(&table, "tidy_copies"),
            agent_shell: get(&table, "agent_shell").unwrap_or(d.agent_shell),
            handoff: get(&table, "handoff"),
            rules: get(&table, "rules").unwrap_or(d.rules),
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
            trash_settled_days: get(&table, "trash_settled_days"),
            list_grouping: get(&table, "list_grouping"),
            thread_view: get(&table, "thread_view"),
            signature: get(&table, "signature"),
            phone: get(&table, "phone").unwrap_or(d.phone),
            dictation: get(&table, "dictation").unwrap_or(d.dictation),
            presets: kept(&table, "preset", crate::presets::lenient),
            agents: kept(&table, "agent", crate::ready::lenient),
            redirects: kept(&table, "redirect", crate::redirect::lenient),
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
}
