//! The connectors as a list of providers (docs/CONNECTORS.md §1.6): one row per provider, what
//! it is at a glance and one primary action that follows its state, the providers set up first,
//! the others after them, quiet. Every interface draws the same rows: the window's settings and
//! its first-launch empty state, the terminal's dialog.
//!
//! - `catalog`: every provider a1pa knows, in the order they are offered;
//! - `check`: a key checked when the user gives it, and an account CLI installed on a gesture;
//! - `said`: the rows' words;
//! - `seen`: what a1pa sees of a connector's program (its diagnostic);
//! - `signed`: who an account is signed in as, beside its link (the same account twice, one
//!   that follows its CLI's sign-in, an identity that changed).

mod catalog;
mod check;
pub mod said;
pub mod seen;
pub mod signed;
#[cfg(test)]
mod tests;

use std::borrow::Cow;

pub use alpaa_connectors::KeyCheck;
pub use catalog::{Entry, catalog, entry};
pub use check::KeyGiven;

use crate::ConnectorView;
use crate::Link;
use crate::config::{ConnectorConfig, ConnectorKind};
use crate::detect::{Cli, Found};
use crate::servers::Listing;

/// Which provider a row is (an id: compared, hashed, copied where a row is remembered open).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum ProviderId {
    Anthropic,
    OpenAi,
    /// A Google account.
    Google,
    /// A service online or a server of this machine, by its preset's id.
    Server(&'static str),
    /// A coding agent, by its preset's id.
    Agent(&'static str),
    /// A server set up from nothing, by its connector's id; None: the row that adds one.
    OwnServer(Option<String>),
    /// An agent set up from its command line, by its connector's id; None: the row that adds
    /// one.
    OwnAgent(Option<String>),
    /// A scenario's demo connector.
    Demo,
}

/// The groups the providers not set up yet are offered in, in this order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Group {
    /// Anthropic and OpenAI: an account or a key.
    Main,
    /// Services online, by a key.
    Online,
    /// Servers of this machine.
    Machine,
    /// Coding agents, by the Agent Client Protocol.
    Agents,
    /// A server or an agent set up from nothing.
    Own,
}

/// Where a provider stands, at a glance.
#[derive(Debug, PartialEq, Eq)]
pub enum State {
    /// Set up, and nothing needs the user (connected, or its state not read yet).
    Connected,
    /// A connector of it signed out, its key refused, or signed in as another account of it
    /// (`signed::twin`): only its user can act.
    Reconnect,
    /// A connector's program is not on this machine.
    Missing,
    /// A connector's CLI is at a version a1pa cannot work with.
    Outdated,
    /// Not set up; its account CLI being looked for on the machine.
    Looking,
    /// Not set up; its account CLI signed in on the machine: one gesture adds it.
    Ready,
    /// Not set up; its account CLI installed, not signed in.
    SignedOut,
    /// Not set up; its account CLI not on the machine.
    NotInstalled,
    /// Its account CLI being installed, on the user's gesture.
    Installing,
    /// Its account CLI's install failed, in its own last words.
    InstallFailed(String),
    /// Not set up; a server of this machine that answers now.
    Answering,
    /// Not set up, nothing known of it: a key to give, an agent to add, an address to set.
    Off,
}

/// A row's one primary action, which follows its state.
// Clone: each button's handler owns the action it runs (a tag and an id).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    /// Adds an account of its CLI, signed in on the machine: its login opens in the account's
    /// own folder, usually one click in the browser.
    Connect(ConnectorKind),
    /// Adds the account and runs its CLI's login.
    SignIn(ConnectorKind),
    /// Installs the account's CLI (then it is looked for again).
    Install(ConnectorKind),
    /// Signs connector `id` in again: its CLI's login, or an agent's own.
    Reconnect(String),
    /// Signs account `id` in again in a folder of its own, though it is signed in: the same
    /// account as another, or one that follows its CLI's sign-in (`Engine::sign_in_apart`).
    Apart(String),
    /// A new key for connector `id`, pasted in its row.
    NewKey(String),
    /// Updates connector `id`'s CLI by the manager that installed it.
    Update(String),
    /// Fetches agent connector `id`'s program, which a1pa can (`agents::fetched`).
    InstallAgent(String),
    /// Adds a server of this machine that answers: no key, its models read at once.
    AddLocal(&'static str),
    /// Adds the agent of a preset, read at once.
    AddAgent(&'static str),
    /// Opens the row: a key to paste, an address to set, a command to type.
    Open,
}

/// One provider, as a row shows it.
#[derive(Debug, PartialEq, Eq)]
pub struct Row {
    pub id: ProviderId,
    /// The provider's name, or the user's for one set up from nothing.
    pub name: Cow<'static, str>,
    pub group: Group,
    /// Its connectors, as indices into the views the list was made from, in their order.
    pub connectors: Vec<usize>,
    pub state: State,
    pub action: Option<Action>,
}

impl Row {
    /// Whether the user set it up (it has a connector).
    pub fn set_up(&self) -> bool {
        !self.connectors.is_empty()
    }
}

/// An account CLI being installed, or whose install failed (a tag and its words).
#[derive(Debug, PartialEq, Eq)]
pub enum Install {
    Running,
    Failed(String),
}

/// What the machine says, beside the connectors: what decides the rows not set up.
#[derive(Clone, Copy, Debug, Default)]
pub struct Machine<'a> {
    /// The account CLIs found, for the kinds no connector has yet; None: still looked for.
    pub found: Option<&'a [Cli]>,
    /// The servers of this machine that answer, by their presets' ids.
    pub answering: &'a [String],
    /// The account CLIs being installed, or whose install failed.
    pub installs: &'a [(ConnectorKind, Install)],
}

/// A connector named with its provider where its own name does not say it: "OpenAI (Clé API)",
/// "OpenRouter"; one set up from nothing keeps its name alone.
pub fn titled(c: &ConnectorConfig) -> std::borrow::Cow<'_, str> {
    match entry(&provider_of(c)).map(|e| e.name) {
        Some(provider) if !provider.is_empty() && !c.name.contains(provider) => {
            // Allocated: the two names together, once per line drawn.
            std::borrow::Cow::Owned(format!("{provider} ({})", c.name))
        }
        _ => std::borrow::Cow::Borrowed(&c.name),
    }
}

/// The provider a connector belongs to: its kind's, its preset's, or its own.
pub fn provider_of(c: &ConnectorConfig) -> ProviderId {
    match c.kind {
        ConnectorKind::AnthropicAccount | ConnectorKind::AnthropicApi => ProviderId::Anthropic,
        ConnectorKind::ChatgptAccount | ConnectorKind::OpenaiApi => ProviderId::OpenAi,
        ConnectorKind::GoogleAccount => ProviderId::Google,
        ConnectorKind::Demo => ProviderId::Demo,
        ConnectorKind::Server => c
            .server
            .as_ref()
            .and_then(|s| s.preset.as_deref())
            .and_then(crate::servers::preset)
            .map(|p| ProviderId::Server(p.id))
            // Owned: the row keeps the connector's id as its own.
            .unwrap_or_else(|| ProviderId::OwnServer(Some(c.id.clone()))),
        ConnectorKind::Agent => c
            .agent
            .as_ref()
            .and_then(|a| a.preset.as_deref())
            .and_then(crate::agents::preset)
            .map(|p| ProviderId::Agent(p.id))
            // Owned: the row keeps the connector's id as its own.
            .unwrap_or_else(|| ProviderId::OwnAgent(Some(c.id.clone()))),
    }
}

/// Keeps the connectors grouped by provider, the providers in the catalog's order (one set up
/// from nothing where the row that adds its kind stands, the demo's last), a provider's accounts
/// before its key, then the order they were added in. The settings always hold them so: every
/// list of the accounts shows them in this order, in every interface, and so does what goes "in
/// the connectors' order".
pub fn group(connectors: &mut [ConnectorConfig]) {
    // Keyed once per connector, in a vector of keys (`provider_of` copies the id of one set up
    // from nothing): a handful of connectors, at each change of the settings.
    connectors.sort_by_cached_key(group_of);
}

/// Where `c` comes in `group`'s order: its provider's place in the catalog, then accounts before
/// keys. Also what the Usage page groups by (`usage::order`).
pub(crate) fn group_of(c: &ConnectorConfig) -> (usize, bool) {
    let id = match provider_of(c) {
        ProviderId::OwnServer(_) => ProviderId::OwnServer(None),
        ProviderId::OwnAgent(_) => ProviderId::OwnAgent(None),
        id => id,
    };
    let rank = catalog()
        .iter()
        .position(|e| e.id == id)
        .unwrap_or(usize::MAX);
    (rank, !c.kind.is_account())
}

/// Every provider, the ones set up first (in their connectors' order), then the others in the
/// catalog's: a provider set up moves up, the others never move.
pub fn list(views: &[ConnectorView], machine: &Machine<'_>) -> Vec<Row> {
    // One row per provider of the catalog, and one per connector set up from nothing (or the
    // demo's): built for the frame that draws them, a few dozen rows.
    let mut rows: Vec<Row> = catalog()
        .iter()
        .map(|e| Row {
            // A copy of a catalog id: static parts, or none owned.
            id: e.id.clone(),
            name: Cow::Borrowed(e.name),
            group: e.group,
            connectors: Vec::new(),
            state: State::Off,
            action: None,
        })
        .collect();
    for (k, v) in views.iter().enumerate() {
        let id = provider_of(&v.config);
        match rows.iter_mut().find(|r| r.id == id) {
            Some(row) => row.connectors.push(k),
            None => rows.push(Row {
                id,
                // Owned: the user's name for it, drawn by the row.
                name: Cow::Owned(v.config.name.clone()),
                group: Group::Own,
                connectors: vec![k],
                state: State::Off,
                action: None,
            }),
        }
    }
    for row in &mut rows {
        let (state, action) = standing(row, views, machine);
        row.state = state;
        row.action = action;
    }
    // Stable: the providers set up keep their connectors' order, the others the catalog's.
    rows.sort_by_key(|r| match r.connectors.first() {
        Some(&first) => (0, first),
        None => (1, 0),
    });
    rows
}

/// A row's state and primary action.
fn standing(row: &Row, views: &[ConnectorView], machine: &Machine<'_>) -> (State, Option<Action>) {
    if row.set_up() {
        return set_up(row, views, machine);
    }
    let account = catalog::entry(&row.id).and_then(|e| e.account);
    if let Some(kind) = account {
        let found = machine
            .found
            .map(|f| f.iter().find(|c| c.kind == kind).map(|c| c.found));
        // An install under way says so; one that failed, only while the CLI is still missing
        // (installed since by hand, the row says what it is now).
        let missing = matches!(found, Some(Some(Found::Missing)));
        if let Some(said) = installing(machine, kind, missing) {
            return said;
        }
        return match found {
            None => (State::Looking, None),
            Some(found) => match found {
                Some(Found::SignedIn) => (State::Ready, Some(Action::Connect(kind))),
                Some(Found::SignedOut) => (State::SignedOut, Some(Action::SignIn(kind))),
                Some(Found::Missing) => (State::NotInstalled, Some(Action::Install(kind))),
                // Not looked for (an account of its kind set up elsewhere): its key or account
                // are a row's opening away.
                None => (State::Off, Some(Action::Open)),
            },
        };
    }
    match &row.id {
        ProviderId::Server(id) if machine.answering.iter().any(|a| a == id) => {
            (State::Answering, Some(Action::AddLocal(id)))
        }
        ProviderId::Agent(id) => (State::Off, Some(Action::AddAgent(id))),
        _ => (State::Off, Some(Action::Open)),
    }
}

/// An account CLI's install, when it is under way, or failed while the CLI is still `missing`.
fn installing(
    machine: &Machine<'_>,
    kind: ConnectorKind,
    missing: bool,
) -> Option<(State, Option<Action>)> {
    match machine.installs.iter().find(|(k, _)| *k == kind)? {
        (_, Install::Running) => Some((State::Installing, None)),
        // Owned: the row says the install's last words.
        (_, Install::Failed(why)) if missing => Some((
            State::InstallFailed(why.clone()),
            Some(Action::Install(kind)),
        )),
        _ => None,
    }
}

/// A provider set up: the first of its connectors that needs the user decides, else it is
/// connected.
fn set_up(row: &Row, views: &[ConnectorView], machine: &Machine<'_>) -> (State, Option<Action>) {
    let mine = || row.connectors.iter().filter_map(|&k| views.get(k));
    for v in mine() {
        // Owned: the action names the connector it acts on.
        let id = || v.config.id.clone();
        // An agent's program a1pa fetches says where it stands first.
        match &v.listing {
            Some(Listing::Fetching(_) | Listing::Unpacking) => return (State::Installing, None),
            Some(Listing::Unfetched(why)) => {
                // The row says why, and names the connector to try again.
                return (
                    State::InstallFailed(why.said()),
                    Some(Action::InstallAgent(id())),
                );
            }
            _ => {}
        }
        match v.link {
            // A login under way keeps this action too: closed in the browser, or never started,
            // it is started again from here (its line says it runs).
            Link::Disconnected if takes_key(v.config.kind) => {
                return (State::Reconnect, Some(Action::NewKey(id())));
            }
            // A server's password refused: its row, where the address and the password are set.
            Link::Disconnected if crate::agents::speaks_http(&v.config) => {
                return (State::Reconnect, Some(Action::Open));
            }
            Link::Disconnected => return (State::Reconnect, Some(Action::Reconnect(id()))),
            Link::Missing if v.config.kind.is_account() => {
                let kind = v.config.kind;
                return installing(machine, kind, true)
                    .unwrap_or((State::Missing, Some(Action::Install(kind))));
            }
            Link::Missing => return missing_agent(v),
            _ => {}
        }
        // An agent's read says when its program is not there.
        if v.listing == Some(Listing::Missing) {
            return missing_agent(v);
        }
    }
    // Signed in as another account of it: the one to sign in again says so, one whose login
    // apart already runs only when no other waits for the gesture.
    let to_fix = mine()
        .filter(|v| signed::twin(v, views).is_some_and(|t| t.fix))
        .min_by_key(|v| v.apart);
    if let Some(v) = to_fix {
        // Owned: the action names the connector it acts on.
        return (State::Reconnect, Some(Action::Apart(v.config.id.clone())));
    }
    for v in mine() {
        use crate::clis::CliState;
        if let Some(cli) = v.cli.as_ref().filter(|c| c.state != CliState::Updating) {
            let action = cli
                .update
                .as_ref()
                .map(|_| Action::Update(v.config.id.clone()));
            return (State::Outdated, action);
        }
    }
    (State::Connected, None)
}

/// An agent whose program is not on this machine: a1pa fetches it when it can (Antigravity's,
/// one from the registry), else its row says so and its details hold the command to change.
fn missing_agent(v: &ConnectorView) -> (State, Option<Action>) {
    let fetch = crate::agents::fetched::source(&v.config).is_some();
    // Owned: the action names the connector it acts on.
    (
        State::Missing,
        fetch.then(|| Action::InstallAgent(v.config.id.clone())),
    )
}

/// Whether a kind runs on a key the user gives (a refused key is replaced in its row).
fn takes_key(kind: ConnectorKind) -> bool {
    matches!(
        kind,
        ConnectorKind::AnthropicApi | ConnectorKind::OpenaiApi | ConnectorKind::Server
    )
}

/// The rows in a page's order: the providers set up first, but those set up while the page
/// was open (`stayed`), which keep their place among the others (the catalog's order): nothing
/// moves under the pointer, or the terminal's cursor.
pub fn placed(mut rows: Vec<Row>, stayed: &[ProviderId]) -> Vec<Row> {
    let place = |r: &Row| match r.connectors.first() {
        Some(&first) if !stayed.contains(&r.id) => (0, first),
        _ => (
            1,
            catalog()
                .iter()
                .position(|e| e.id == r.id)
                .unwrap_or(usize::MAX),
        ),
    };
    rows.sort_by_key(place);
    rows
}
