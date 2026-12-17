//! What this version does not know of the settings file, kept so that rewriting the file never
//! drops what a newer version wrote: keys it added (at the top, in `[switch]`, in `[tui]`, in a
//! connector, in a server's settings and in each of its models), a terminal theme it can't read,
//! and whole connectors this version can't read (a kind added since). They go back in as they
//! were.

use std::collections::BTreeMap;

use toml::{Table, Value};

use super::{ConnectorConfig, TuiTheme};

/// The keys this version writes, by table. A test keeps them in step with the structs.
pub(super) const TOP: &[&str] = &[
    "theme",
    "theme_colors",
    "language",
    "git_panel",
    "list_width",
    "default_pick",
    "default_mode",
    "resume_turns",
    "review",
    "notifications",
    "long_cache",
    "auto_update",
    "auto_answers",
    "subagents",
    "browser",
    "agent_apps_on_desktop",
    "tidy_copies",
    "agent_shell",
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
    "text_scale",
    "commit_model",
    "goal_judge",
    "review_model",
    "image_order",
    "skills",
    "put_away_days",
    "trash_settled_days",
    "list_grouping",
    "thread_view",
    "signature",
    "phone",
    "dictation",
    "preset",
    "agent",
    "mcp",
];
pub(super) const SWITCH: &[&str] = &[
    "enabled",
    "order",
    "window",
    "daily_micros",
    "return_to_preferred",
    "strategy",
    "short_line",
    "week_line",
    // Read once, never written (`SwitchConfig::older_week_line`).
    "long_line",
    "out",
    "paid",
];
pub(super) const CONNECTOR: &[&str] = &[
    "id",
    "kind",
    "name",
    "key",
    "base_url",
    "config_dir",
    "server",
    "agent",
    "cli",
    "own_models",
];
pub(super) const SERVER: &[&str] = &["preset", "protocol", "headers", "timeout", "models"];
pub(super) const SERVER_MODEL: &[&str] = &[
    "id",
    "context",
    "max_output",
    "vision",
    "tools",
    "reasoning",
    "efforts",
    "speeds",
    "cache",
];
/// A connector's own tables whose keys this version knows, beside the server's (`SERVER`).
pub(super) const NESTED: [(&str, &[&str]); 3] = [
    ("cli", &["program", "args", "env", "sensitive"]),
    ("own_models", &["added", "names"]),
    (
        "agent",
        &[
            "preset",
            "command",
            "protocol",
            "registry",
            "args",
            "env",
            "sensitive",
            "models",
            "images",
            "profiles",
            "profile",
        ],
    ),
];
pub(super) const TUI: &[&str] = &["theme", "links", "inline"];
pub(super) const PHONE: &[&str] = &["relay", "relay_address", "lan", "listen"];
pub(super) const DICTATION: &[&str] = &["model", "language", "keep", "words"];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Unknown {
    top: Table,
    switch: Table,
    /// `[tui]`'s keys beyond ours, and its theme, its links or its layout when this version can't
    /// read them.
    tui: Table,
    /// `[phone]`'s keys beyond ours.
    phone: Table,
    /// `[dictation]`'s keys beyond ours.
    dictation: Table,
    /// Newer subagent options and values this build cannot read, never silently discarded.
    subagents: Table,
    /// By connector id: the keys it has beyond ours.
    connector: BTreeMap<String, Table>,
    /// By connector id: the keys beyond ours in its server's settings.
    server: BTreeMap<String, ServerBeyond>,
    /// By connector id and table (`NESTED`): the keys beyond ours in that table.
    nested: BTreeMap<(String, &'static str), Table>,
    /// The connectors that don't read, whole.
    unread: Vec<Table>,
}

/// A server's settings' keys beyond ours, and its models', by model id.
#[derive(Clone, Debug, Default, PartialEq)]
struct ServerBeyond {
    own: Table,
    models: BTreeMap<String, Table>,
}

/// The keys of `t` beyond `known`.
fn beyond(t: &Table, known: &[&str]) -> Table {
    t.iter()
        .filter(|(k, _)| !known.contains(&k.as_str()))
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect()
}

/// Fills `into` with what `from` has that it lacks.
fn fill(into: &mut Table, from: &Table) {
    for (k, v) in from {
        into.entry(k.clone()).or_insert_with(|| v.clone());
    }
}

/// The models of a server's settings that name themselves.
fn models(server: &Table) -> impl Iterator<Item = (&String, &Table)> {
    let list = match server.get("models") {
        Some(Value::Array(items)) => items.as_slice(),
        _ => &[],
    };
    list.iter()
        .filter_map(Value::as_table)
        .filter_map(|m| match m.get("id") {
            Some(Value::String(id)) => Some((id, m)),
            _ => None,
        })
}

impl ServerBeyond {
    /// What `server`, a server's settings as the file has them, has beyond ours; None: nothing.
    fn of(server: &Table) -> Option<ServerBeyond> {
        let own = beyond(server, SERVER);
        let models: BTreeMap<String, Table> = models(server)
            .map(|(id, m)| (id.clone(), beyond(m, SERVER_MODEL)))
            .filter(|(_, extra)| !extra.is_empty())
            .collect();
        (!own.is_empty() || !models.is_empty()).then_some(ServerBeyond { own, models })
    }

    /// Puts it back into `server`; a model removed since takes its keys with it.
    fn restore(&self, server: &mut Table) {
        fill(server, &self.own);
        if let Some(Value::Array(items)) = server.get_mut("models") {
            for m in items.iter_mut().filter_map(Value::as_table_mut) {
                let extra = match m.get("id") {
                    Some(Value::String(id)) => self.models.get(id),
                    _ => None,
                };
                if let Some(extra) = extra {
                    fill(m, extra);
                }
            }
        }
    }
}

/// Each connector of the file: those that read, and what the others were.
pub(super) fn connectors(raw: Option<&Value>) -> (Vec<ConnectorConfig>, Vec<Table>) {
    let (mut read, mut unread) = (Vec::new(), Vec::new());
    let Some(Value::Array(items)) = raw else {
        return (read, unread);
    };
    for item in items {
        let Value::Table(t) = item else { continue };
        match item.clone().try_into::<ConnectorConfig>() {
            Ok(c) => read.push(c),
            Err(_) => unread.push(t.clone()),
        }
    }
    (read, unread)
}

impl Unknown {
    /// A new value was selected here; a future shape of the same setting no longer stands.
    pub(crate) fn forget_agent_apps(&mut self) {
        self.top.remove("agent_apps_on_desktop");
    }
    /// The three known controls were selected here; options of newer versions stay untouched.
    pub(crate) fn forget_subagents(&mut self) {
        self.top.remove("subagents");
        for key in ["total", "each", "a1pa_only"] {
            self.subagents.remove(key);
        }
    }
    /// The terminal's theme was chosen here: a value a newer version wrote no longer stands.
    pub(crate) fn forget_tui_theme(&mut self) {
        self.tui.remove("theme");
    }

    /// The terminal's layout was chosen here: a value a newer version wrote no longer stands.
    pub(crate) fn forget_tui_inline(&mut self) {
        self.tui.remove("inline");
    }

    /// What `raw`, the whole file, has that this version does not write.
    pub(super) fn of(raw: &Table, unread: Vec<Table>) -> Unknown {
        let switch = match raw.get("switch") {
            Some(Value::Table(t)) => beyond(t, SWITCH),
            _ => Table::new(),
        };
        let tui = match raw.get("tui") {
            Some(Value::Table(t)) => {
                let mut extra = beyond(t, TUI);
                if let Some(theme) = t.get("theme")
                    && theme.as_str().and_then(TuiTheme::known).is_none()
                {
                    extra.insert("theme".into(), theme.clone());
                }
                if let Some(links) = t.get("links").filter(|v| v.as_bool().is_none()) {
                    // Copied: the file's value, written back as it was.
                    extra.insert("links".into(), links.clone());
                }
                if let Some(inline) = t.get("inline").filter(|v| v.as_bool().is_none()) {
                    // Copied: the file's value, written back as it was.
                    extra.insert("inline".into(), inline.clone());
                }
                extra
            }
            _ => Table::new(),
        };
        let phone = match raw.get("phone") {
            Some(Value::Table(t)) => beyond(t, PHONE),
            _ => Table::new(),
        };
        let dictation = match raw.get("dictation") {
            Some(Value::Table(t)) => beyond(t, DICTATION),
            _ => Table::new(),
        };
        let mut top = beyond(raw, TOP);
        if let Some(v) = raw
            .get("agent_apps_on_desktop")
            .filter(|v| v.as_bool().is_none())
        {
            // Copied once at load: a setting shape from a newer version survives a rewrite.
            top.insert("agent_apps_on_desktop".into(), v.clone());
        }
        let subagents = match raw.get("subagents") {
            Some(Value::Table(t)) => {
                // Owned once at load: only unread values survive a future write.
                let mut extra = beyond(t, &["total", "each", "a1pa_only"]);
                for (k, v) in t {
                    let valid = match k.as_str() {
                        "total" | "each" => v
                            .as_integer()
                            .is_some_and(|n| n > 0 && n <= i64::from(u32::MAX)),
                        "a1pa_only" => v.as_bool().is_some(),
                        _ => true,
                    };
                    if !valid {
                        // Copied once at load: a newer shape is written back unchanged.
                        extra.insert(k.clone(), v.clone());
                    }
                }
                extra
            }
            Some(v) => {
                // Copied once at load: the newer table shape must survive a rewrite.
                top.insert("subagents".into(), v.clone());
                Table::new()
            }
            None => Table::new(),
        };
        let (mut connector, mut server) = (BTreeMap::new(), BTreeMap::new());
        let mut nested = BTreeMap::new();
        if let Some(Value::Array(items)) = raw.get("connector") {
            for t in items.iter().filter_map(Value::as_table) {
                let (Some(Value::String(id)), extra) = (t.get("id"), beyond(t, CONNECTOR)) else {
                    continue;
                };
                // Only a connector that read has its keys split off; one that didn't is kept whole.
                if unread.contains(t) {
                    continue;
                }
                if !extra.is_empty() {
                    connector.insert(id.clone(), extra);
                }
                if let Some(extra) = t
                    .get("server")
                    .and_then(Value::as_table)
                    .and_then(ServerBeyond::of)
                {
                    server.insert(id.clone(), extra);
                }
                for (name, known) in NESTED {
                    let extra = t
                        .get(name)
                        .and_then(Value::as_table)
                        .map(|n| beyond(n, known));
                    if let Some(extra) = extra.filter(|e| !e.is_empty()) {
                        // Owned: kept until the file is written again.
                        nested.insert((id.clone(), name), extra);
                    }
                }
            }
        }
        Unknown {
            top,
            switch,
            tui,
            phone,
            dictation,
            subagents,
            connector,
            server,
            nested,
            unread,
        }
    }

    /// Puts it back into `table`, the file as this version writes it. A connector removed since
    /// takes its keys with it.
    pub(super) fn restore(&self, table: &mut Table) {
        fill(table, &self.top);
        if !self.subagents.is_empty()
            && let Value::Table(subagents) = table
                .entry("subagents")
                .or_insert_with(|| Value::Table(Table::new()))
        {
            fill(subagents, &self.subagents);
        }
        if let Some(Value::Table(switch)) = table.get_mut("switch") {
            fill(switch, &self.switch);
        }
        if !self.tui.is_empty()
            && let Value::Table(tui) = table
                .entry("tui")
                .or_insert_with(|| Value::Table(Table::new()))
        {
            fill(tui, &self.tui);
        }
        if !self.phone.is_empty()
            && let Value::Table(phone) = table
                .entry("phone")
                .or_insert_with(|| Value::Table(Table::new()))
        {
            fill(phone, &self.phone);
        }
        if !self.dictation.is_empty()
            && let Value::Table(dictation) = table
                .entry("dictation")
                .or_insert_with(|| Value::Table(Table::new()))
        {
            fill(dictation, &self.dictation);
        }
        if self.connector.is_empty()
            && self.server.is_empty()
            && self.nested.is_empty()
            && self.unread.is_empty()
        {
            return;
        }
        let list = table
            .entry("connector")
            .or_insert_with(|| Value::Array(Vec::new()));
        let Value::Array(items) = list else { return };
        for t in items.iter_mut().filter_map(Value::as_table_mut) {
            // Owned: the id is looked up while the table is changed.
            let Some(id) = t.get("id").and_then(Value::as_str).map(str::to_string) else {
                continue;
            };
            if let Some(extra) = self.connector.get(&id) {
                fill(t, extra);
            }
            if let (Some(extra), Some(Value::Table(server))) =
                (self.server.get(&id), t.get_mut("server"))
            {
                extra.restore(server);
            }
            for (name, _) in NESTED {
                // Owned: the key looked up, an id and a name (a handful per write).
                let extra = self.nested.get(&(id.clone(), name));
                if let (Some(extra), Some(Value::Table(own))) = (extra, t.get_mut(name)) {
                    fill(own, extra);
                }
            }
        }
        items.extend(self.unread.iter().cloned().map(Value::Table));
    }
}
