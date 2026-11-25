//! The user's MCP servers as the settings list them (Settings > Agents, the terminal's dialog):
//! each with where it was set up, how it is reached and its state, read without starting any;
//! one turned off, or on again, in a1pa's own settings (`[mcp.<name>] off`).

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::{Places, Server, Source, found_noting, running_anywhere, stop};
use crate::{Engine, Inner};

/// The home of a machine the app pretends, in its data folder: where the CLIs' settings are read
/// (a demo writes those it shows, `A1PA_DEMO_MCP`) and an import looks for sessions; empty
/// otherwise, so nothing of the user's is ever found.
pub(crate) const PRETEND_HOME: &str = "no-home";

/// The servers of a conversation as a list shows them, and the files where some may be that do
/// not read (said, rather than finding nothing), by the name the list gives them.
#[derive(Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct McpList {
    /// The conversation whose folders were read (None: none shown).
    pub of: Option<String>,
    pub servers: Vec<ServerView>,
    pub unread: Vec<String>,
}

/// A server, as the list shows it.
#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub struct ServerView {
    pub name: String,
    pub origin: Origin,
    /// How it is reached, from its settings as written: a `${VAR}` stays its name; an address's
    /// user, password and query, and the value of an argument that names a secret, are never
    /// shown (`config::shown`).
    pub how: String,
    pub state: State,
}

/// Where a server was set up.
#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub enum Origin {
    A1pa,
    /// The `.mcp.json` of the folder of this name.
    Project(String),
    ClaudeCode,
    Codex,
}

/// Where a server is, read without starting it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum State {
    /// Turned off (a1pa's settings, or Codex's).
    Off,
    /// Its settings name a way to reach it a1pa does not speak (an old SSE server).
    Unread,
    /// Starts at its first use.
    Waiting,
    /// Running, with this many tools.
    Running(usize),
}

impl ServerView {
    /// The view of server `s`, its state read in the running servers.
    pub(super) fn of(s: Server) -> ServerView {
        let origin = match s.source {
            Source::A1pa => Origin::A1pa,
            Source::Project(folder) => Origin::Project(name_of(&folder)),
            Source::ClaudeCode => Origin::ClaudeCode,
            Source::Codex => Origin::Codex,
        };
        let state = match (&s.spec, s.off) {
            (_, true) => State::Off,
            (None, false) => State::Unread,
            (Some(spec), false) => running_anywhere(spec).map_or(State::Waiting, State::Running),
        };
        ServerView {
            name: s.name,
            origin,
            how: s.how,
            state,
        }
    }
}

/// A folder's last name (its whole path when it has none).
fn name_of(folder: &Path) -> String {
    // Owned: the name travels with the view.
    folder.file_name().map_or_else(
        || folder.display().to_string(),
        |n| n.to_string_lossy().into_owned(),
    )
}

/// A file that does not read, as the list names it: a folder's `.mcp.json` by its folder, the
/// CLIs' by their file.
fn file_named(file: &Path) -> String {
    let name = file
        .file_name()
        .map(|n| n.to_string_lossy())
        .unwrap_or_default();
    // Allocated: the name said, once per file that does not read.
    match name.as_ref() {
        ".mcp.json" => format!(
            "{}/.mcp.json",
            file.parent().map(name_of).unwrap_or_default()
        ),
        "config.toml" => "Codex config.toml".to_string(),
        other => other.to_string(),
    }
}

impl Inner {
    /// Where the CLIs' settings are read: this machine's, or a machine the app pretends (a
    /// capture, a demo) and any engine under test its own home in the data folder, never the
    /// user's.
    pub(crate) fn mcp_places(&self) -> Places {
        match self.pretend.get().is_some() || cfg!(test) || !self.paths.real_home() {
            true => {
                let home = self.paths.data.join(PRETEND_HOME);
                Places {
                    codex: Some(home.join(".codex")),
                    home: Some(home),
                }
            }
            false => Places::here(),
        }
    }

    /// The user's servers as a conversation in `id`'s folders finds them (none: a1pa's, Claude
    /// Code's and Codex's only), and the files there that do not read. Reads files: off the UI
    /// thread.
    fn mcp_found(&self, id: Option<&str>) -> (Vec<Server>, Vec<PathBuf>) {
        // Copied out of their locks: the files are read after.
        // A copy whose setup waits for the user's word holds a stranger's code (a pull request
        // from a fork): its servers are not read, they would run that code.
        let folders: Vec<PathBuf> = id
            .and_then(|id| {
                let convs = self.convs.lock();
                let m = convs.get(id)?;
                let held = m.in_copy().is_some_and(|c| c.held);
                Some(if held { Vec::new() } else { m.folders.clone() })
            })
            .unwrap_or_default();
        let own = self.config.read().mcp.clone();
        let places = self.mcp_places();
        let mut bad = Vec::new();
        let found = found_noting(
            &own,
            &folders,
            &places,
            &|p: &Path| std::fs::read_to_string(p).ok(),
            &mut bad,
        );
        (found, bad)
    }
}

impl Engine {
    /// The user's MCP servers for conversation `id` (its folders' `.mcp.json` with the others),
    /// each with its state, read without starting any. Reads files: off the UI thread.
    pub fn mcp_servers(&self, id: Option<&str>) -> McpList {
        let (found, bad) = self.inner.mcp_found(id);
        McpList {
            // Owned: the list names the conversation it was read for.
            of: id.map(str::to_string),
            servers: found.into_iter().map(ServerView::of).collect(),
            unread: bad.iter().map(|f| file_named(f)).collect(),
        }
    }

    /// Turns server `name` off (it stops now wherever it runs) or on again, in a1pa's own
    /// settings, by its name wherever it is set up: on again, a server Codex has off is turned on
    /// by them (`off = false`, until the user turns it off here). `id`: the conversation whose
    /// folders it was found with. Reads files: off the UI thread.
    pub fn set_mcp_off(&self, id: Option<&str>, name: &str, off: bool) {
        let set = |value: Option<bool>| self.set_config(|c| put_off(&mut c.mcp, name, value));
        let server = || {
            self.inner
                .mcp_found(id)
                .0
                .into_iter()
                .find(|s| s.name == name)
        };
        if off {
            set(Some(true));
            if let Some(spec) = server().and_then(|s| s.spec) {
                stop(&spec);
            }
            return;
        }
        set(None);
        // Still off: Codex has it off, a1pa's settings turn it on.
        if server().is_some_and(|s| s.off) {
            set(Some(false));
        }
    }
}

/// `off` of server `name` in a1pa's `[mcp]` settings set to `value` (None: removed), the entry
/// gone once it holds nothing else.
pub(super) fn put_off(mcp: &mut toml::Table, name: &str, value: Option<bool>) {
    if value.is_none() && !mcp.contains_key(name) {
        return;
    }
    // Owned: the settings keep the name (an entry made only when there is none).
    let entry = mcp
        .entry(name.to_string())
        .or_insert_with(|| toml::Value::Table(toml::Table::new()));
    let Some(t) = entry.as_table_mut() else {
        tracing::warn!("[mcp.{name}] is not a table: left as written");
        return;
    };
    match value {
        Some(v) => {
            t.insert("off".into(), toml::Value::Boolean(v));
        }
        None => {
            t.remove("off");
        }
    }
    if t.is_empty() {
        mcp.remove(name);
    }
}
