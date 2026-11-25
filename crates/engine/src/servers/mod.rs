//! Servers of the user's own (docs/CONNECTORS.md §1.3): the presets (`presets`), a new server
//! connector, what its settings make for the connector (`config`), its model list read from the
//! server and merged into its settings, and the servers that answer on this machine, which the
//! empty state offers (never used without the user's gesture).

pub mod presets;
mod said;

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use alpaa_connectors::{ApiConfig, ListedModel, ServerConfig, ServerModel};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};

pub use presets::{PRESETS, Preset, PresetModel, bare, preset};

use crate::config::{ConnectorConfig, ConnectorKind, ServerModelSettings, ServerSettings};
use crate::{Engine, Inner};

/// How long a server on this machine may take to answer before the empty state forgets it.
const LOCAL_WAIT: Duration = Duration::from_millis(800);

/// A server's model list being read, as the interfaces show it.
// Clone: part of `ConnectorView`, sent to every interface.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Listing {
    Reading,
    /// Why it could not be read, in the server's words.
    Failed(String),
    /// An agent's program is not on this machine (not installed, or its command leads nowhere).
    Missing,
    /// An agent speaks another version of its protocol than ours.
    Version(u64),
    /// An agent ended, or said nothing in time, without telling what it offers.
    Silent,
    /// An agent asks for its user to sign in first.
    SignIn,
    /// No terminal could be opened for an agent's sign-in.
    NoTerminal,
    /// An agent's program being fetched by a1pa (`agents::fetched`): how much came, in
    /// hundredths, when the server told its length.
    Fetching(Option<u8>),
    /// An agent's program, all come, being unpacked.
    Unpacking,
    /// An agent's program could not be fetched.
    Unfetched(Unfetched),
}

/// Why an agent's program could not be fetched: a1pa says it in the interface's language, and
/// only the network's or the disk's own words travel as they are.
// Clone: part of `Listing`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Unfetched {
    /// The network's or the server's words.
    Network(String),
    /// The archive is not the one the registry names: its SHA-256 differs.
    Digest,
    /// The archive holds no program by the registry's name.
    NoProgram,
    /// The registry lists no program of this agent for this computer.
    NotListed,
    /// The registry could not be read: in the network's words, or unreadable (None).
    Registry(Option<String>),
    /// The disk refused, in its words.
    Disk(String),
    /// A scenario's machine fetches nothing.
    Scenario,
}

/// The model lists being read or that failed, by connector, each with the number of the read it
/// stands for: only the latest read's answer counts (in memory only: a list that read leaves
/// nothing here).
pub(crate) type Listings = Mutex<HashMap<String, (u64, Listing)>>;

/// The reads' numbers.
static READS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// A new read's number: only the latest one's answer counts.
pub(crate) fn next_read() -> u64 {
    READS.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

/// Calls at once on a server: as many as the memory runs (`JOBS`, docs/MEMORY.md §1), one on a
/// server of this machine, whose default setup runs one request at a time (more only queue, and
/// evict one another's prefix from its cache, docs/MEMORY.md §6.1).
const JOBS: u32 = 64;
const LOCAL_JOBS: u32 = 1;

/// Whether `c` is a server on this machine: its address on the loopback (`localhost`,
/// `127.0.0.1`, `[::1]`), or without an address, a preset of local models. What reads its
/// conversations on the side stays on it (`Inner::on_machine`).
pub(crate) fn on_machine(c: &ConnectorConfig) -> bool {
    if c.kind != ConnectorKind::Server {
        return false;
    }
    match c.base_url.as_deref() {
        Some(url) => loopback(url),
        None => c
            .server
            .as_ref()
            .and_then(|s| s.preset.as_deref())
            .and_then(preset)
            .is_some_and(|p| p.local),
    }
}

/// Whether `url`'s host is this machine's loopback.
fn loopback(url: &str) -> bool {
    let rest = url.split_once("://").map_or(url, |(_, r)| r);
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let host_port = authority.rsplit_once('@').map_or(authority, |(_, h)| h);
    let host = match host_port.strip_prefix('[') {
        Some(v6) => v6.split(']').next().unwrap_or_default(),
        None => host_port.split(':').next().unwrap_or_default(),
    };
    host.eq_ignore_ascii_case("localhost")
        || host
            .parse::<std::net::IpAddr>()
            .is_ok_and(|ip| ip.is_loopback())
}

/// The preset server connector `c` was set up from; None: not a server, or set up from nothing.
pub(crate) fn preset_of(c: &ConnectorConfig) -> Option<&'static Preset> {
    if c.kind != ConnectorKind::Server {
        return None;
    }
    c.server.as_ref()?.preset.as_deref().and_then(preset)
}

/// The id under which server `c`'s settings hold model `id`: itself, else the id its preset
/// documents when `id` names it as a path (a pick made before the list was read under the
/// documented ids). None: not one of its models.
pub(crate) fn held_as<'a>(c: &'a ConnectorConfig, id: &str) -> Option<&'a str> {
    let models = &c.server.as_ref()?.models;
    let held = |want: &str| models.iter().find(|m| m.id == want).map(|m| m.id.as_str());
    held(id).or_else(|| {
        preset_of(c)
            .and_then(|p| p.documents(id))
            .and_then(|d| held(d.id))
    })
}

/// What the connector needs of a server connector's settings.
pub(crate) fn config(c: &ConnectorConfig) -> ServerConfig {
    // The settings stay the engine's; the connector gets its own copy, built once per change.
    let s = c.server.clone().unwrap_or_default();
    let preset = s.preset.as_deref().and_then(preset);
    let usage_option = preset.is_none_or(|p| p.usage_option);
    let jobs = if preset.is_some_and(|p| p.local) {
        LOCAL_JOBS
    } else {
        JOBS
    };
    ServerConfig {
        api: ApiConfig {
            key: c.key.clone().unwrap_or_default(),
            base_url: c.base_url.clone(),
            // A server says nothing of a longer cache it would keep.
            long_cache: false,
        },
        protocol: s.protocol,
        headers: s.headers.into_iter().collect(),
        // A silence of no time would fail every request at once: it reads as unset.
        idle: s
            .timeout
            .filter(|&t| t > 0)
            .map(|t| Duration::from_secs(t.into())),
        models: s
            .models
            .iter()
            .map(|m| model(m, preset.and_then(|p| p.documents(&m.id))))
            .collect(),
        usage_option,
        jobs,
    }
}

/// A model as the connector takes it: what its settings leave unset, its preset's documentation
/// (`doc`) says, even before its list is read again; what nobody told takes safe values (tools
/// on, the rest off; a model that lists efforts reasons).
fn model(m: &ServerModelSettings, doc: Option<&PresetModel>) -> ServerModel {
    // The connector owns its copy of the names (built once per change of the settings).
    let efforts: Vec<String> = match doc {
        Some(d) if m.efforts.is_empty() => d.efforts.iter().map(|e| e.to_string()).collect(),
        _ => m.efforts.clone(),
    };
    ServerModel {
        id: m.id.clone(),
        context: m.context.or(doc.and_then(|d| d.context)),
        max_output: m.max_output.or(doc.and_then(|d| d.max_output)),
        vision: m.vision.or(doc.and_then(|d| d.vision)).unwrap_or(false),
        tools: m.tools.or(doc.and_then(|d| d.tools)).unwrap_or(true),
        reasoning: m
            .reasoning
            .or(doc.and_then(|d| d.reasoning))
            .unwrap_or(!efforts.is_empty()),
        efforts,
        speeds: m.speeds.clone(),
        cache: m.cache.unwrap_or_default(),
    }
}

/// A new server connector from `preset` (or from nothing), with an id `taken` says is free.
/// Its models are read from the server once it is added (`Engine::add_connector`).
pub fn new_server(
    preset: Option<&Preset>,
    taken: impl Fn(&str) -> bool,
    key: Option<String>,
    base_url: Option<String>,
) -> ConnectorConfig {
    let base = preset.map_or("server", |p| p.id);
    // Owned: the connector keeps its id.
    let mut id = base.to_string();
    let mut n = 2;
    while taken(&id) {
        id = format!("{base}-{n}");
        n += 1;
    }
    // Owned: the connector keeps its name; one set up from nothing is named after its host, or
    // its address as typed.
    let name = match preset {
        Some(p) if n > 2 => format!("{} {}", p.name, n - 1),
        Some(p) => p.name.to_string(),
        None => {
            let url = base_url.as_deref().unwrap_or_default();
            host_of(url).unwrap_or(url.trim()).to_string()
        }
    };
    ConnectorConfig {
        id,
        kind: ConnectorKind::Server,
        name,
        key: key.filter(|k| !k.trim().is_empty()),
        // Owned: the settings keep the preset's address and id.
        base_url: base_url.or_else(|| preset.map(|p| p.base_url.to_string())),
        config_dir: None,
        server: Some(ServerSettings {
            preset: preset.map(|p| p.id.to_string()),
            protocol: preset.map(|p| p.protocol).unwrap_or_default(),
            ..ServerSettings::default()
        }),
        agent: None,
        cli: None,
        own_models: None,
    }
}

/// A URL's host, to name a server set up from nothing.
fn host_of(url: &str) -> Option<&str> {
    let rest = url.trim().split_once("://").map_or(url, |(_, r)| r);
    rest.split(['/', ':']).next().filter(|h| !h.is_empty())
}

/// A fresh list merged into a server's models: the models the preset's documentation ranks
/// first, in its order, then the others in the server's order; none it says retired, among the
/// old ones too (`settle`). A model already there keeps what it had and learns only what it did
/// not know (from the list, else from the preset's docs); a model the list no longer has stays,
/// after the others (one typed by hand, or one a conversation still runs on), until the user
/// removes it.
pub(crate) fn merge(
    models: &mut Vec<ServerModelSettings>,
    listed: Vec<ListedModel>,
    preset: Option<&Preset>,
) {
    let mut old = std::mem::take(models);
    if let Some(p) = preset {
        settle(&mut old, p);
    }
    let documented = |id: &str| preset.and_then(|p| p.documents(id));
    for mut l in listed {
        if preset.is_some_and(|p| p.retires(&l.id)) {
            continue;
        }
        // A list that names its models as paths (`models/gemini-4-hydrogen`) is read under the
        // id the documentation gives, which the service takes as well.
        let doc = documented(&l.id);
        if let Some(d) = doc {
            let path = l.id.len() - d.id.len();
            // In place: the list's own buffer, without its path.
            l.id.replace_range(..path, "");
        }
        let mut m = match old.iter().position(|o| o.id == l.id) {
            Some(at) => old.remove(at),
            None => ServerModelSettings {
                // The list's own name, taken: it was read for this.
                id: std::mem::take(&mut l.id),
                ..ServerModelSettings::default()
            },
        };
        m.context = m
            .context
            .or(l.context)
            .or(doc.and_then(|d| d.context))
            .or(preset.and_then(|p| p.context));
        m.max_output = m
            .max_output
            .or(l.max_output)
            .or(doc.and_then(|d| d.max_output));
        m.vision = m.vision.or(l.vision).or(doc.and_then(|d| d.vision));
        m.tools = m.tools.or(l.tools).or(doc.and_then(|d| d.tools));
        m.reasoning = m
            .reasoning
            .or(l.reasoning)
            .or(doc.and_then(|d| d.reasoning));
        if m.efforts.is_empty() {
            // Owned: the settings keep the efforts (the list's are moved, the preset's copied).
            m.efforts = match l.efforts {
                Some(listed) if !listed.is_empty() => listed,
                // None told: the preset's documentation, if it has any.
                _ => doc
                    .map(|d| d.efforts.iter().map(|e| e.to_string()).collect())
                    .unwrap_or_default(),
            };
        }
        if m.cache.is_none() {
            m.cache = l.explicit_cache.map(|explicit| {
                if explicit {
                    crate::config::CacheStyle::Explicit
                } else {
                    crate::config::CacheStyle::Implicit
                }
            });
        }
        models.push(m);
    }
    if let Some(p) = preset.filter(|p| !p.ranked.is_empty()) {
        // Stable: the models it does not rank keep the server's order, after.
        models.sort_by_key(|m| p.rank(&m.id).unwrap_or(usize::MAX));
    }
    models.append(&mut old);
}

/// A server's models as held before a read, under the ids its preset documents: a model held
/// as a path (`models/gemini-4-hydrogen`) takes the documented id, and joins the entry already
/// under that id, what the user set on it winning (the entry the user had); a model the preset
/// says retired leaves (a conversation that runs on it keeps it).
fn settle(old: &mut Vec<ServerModelSettings>, p: &Preset) {
    old.retain(|m| !p.retires(&m.id));
    let mut k = 0;
    while k < old.len() {
        let Some(doc) = p.documents(&old[k].id).filter(|d| d.id != old[k].id) else {
            k += 1;
            continue;
        };
        match old.iter().position(|m| m.id == doc.id) {
            Some(at) => {
                let from = old.remove(k);
                let at = if at > k { at - 1 } else { at };
                join(&mut old[at], from);
            }
            None => {
                let path = old[k].id.len() - doc.id.len();
                // In place: the held id's own buffer, without its path.
                old[k].id.replace_range(..path, "");
                k += 1;
            }
        }
    }
}

/// `from`'s settings over `into`'s, where `from` set them.
fn join(into: &mut ServerModelSettings, from: ServerModelSettings) {
    into.context = from.context.or(into.context);
    into.max_output = from.max_output.or(into.max_output);
    into.vision = from.vision.or(into.vision);
    into.tools = from.tools.or(into.tools);
    into.reasoning = from.reasoning.or(into.reasoning);
    into.cache = from.cache.or(into.cache);
    // Moved: `from` is dropped here.
    if !from.efforts.is_empty() {
        into.efforts = from.efforts;
    }
    if !from.speeds.is_empty() {
        into.speeds = from.speeds;
    }
}

impl Engine {
    /// Reads a server's model list into its settings; while it reads, and if it fails, its view
    /// says so (`ConnectorView::listing`). Never blocks.
    pub fn refresh_models(&self, connector: &str) {
        Inner::refresh_models(&self.inner, connector);
    }

    /// The presets of the servers that answer on this machine, for the empty state (by id). Runs
    /// on the engine's runtime; asks each server once, briefly. A scenario's machine has none
    /// (`Engine::pretend`): this machine is never probed for it.
    pub fn local_servers(&self) -> impl std::future::Future<Output = Vec<String>> + Send + 'static {
        let (tx, rx) = tokio::sync::oneshot::channel();
        let pretended = self.inner.pretend.get().is_some();
        self.inner.rt.spawn(async move {
            if pretended {
                let _ = tx.send(Vec::new());
                return;
            }
            let probes = PRESETS.iter().filter(|p| p.local).map(|p| async move {
                let api = ApiConfig::new("").with_base_url(p.base_url);
                let asked = tokio::time::timeout(
                    LOCAL_WAIT,
                    alpaa_connectors::list_models(&api, p.protocol, &[]),
                );
                // Only a server with a model to offer (an answer of nothing, or of another
                // program on that port, offers nothing). Owned: the id goes to the window.
                matches!(asked.await, Ok(Ok(list)) if !list.is_empty()).then(|| p.id.to_string())
            });
            let found = futures::future::join_all(probes).await;
            let _ = tx.send(found.into_iter().flatten().collect());
        });
        async move { rx.await.unwrap_or_default() }
    }
}

impl Inner {
    /// Shows why connector `id` could not be read or signed in, until its next read.
    pub(crate) fn listing_failed(&self, id: &str, why: Listing) {
        let n = READS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        // Owned: the listing is kept by connector until its next read.
        self.servers.lock().insert(id.to_string(), (n, why));
        self.emit_connectors();
    }

    pub(crate) fn refresh_models(self: &Arc<Self>, connector: &str) {
        // A scenario's machine reads no server nor agent: its lists stay as set.
        if self.pretend.get().is_some() {
            return;
        }
        let Some(c) = self.config.read().connector(connector).cloned() else {
            return;
        };
        if !matches!(c.kind, ConnectorKind::Server) && !c.kind.speaks_acp() {
            return;
        }
        let n = next_read();
        // Owned: the listing is kept by connector until its read answers.
        self.servers
            .lock()
            .insert(connector.to_string(), (n, Listing::Reading));
        self.emit_connectors();
        // An agent tells what it offers by opening a session (`agents`).
        if c.kind == ConnectorKind::Agent {
            self.read_agent(c, n);
            return;
        }
        // A Google account: the same, with its sign-in and its plan (`google`).
        if c.kind == ConnectorKind::GoogleAccount {
            self.read_google(c, n);
            return;
        }
        let inner = Arc::clone(self);
        self.rt.spawn(async move {
            let s = config(&c);
            let read = alpaa_connectors::list_models(&s.api, s.protocol, &s.headers).await;
            // A later read (the address changed, a click on Refresh) answers for this one.
            let latest = || {
                inner
                    .servers
                    .lock()
                    .get(&c.id)
                    .is_some_and(|(at, _)| *at == n)
            };
            if !latest() {
                return;
            }
            match read {
                Ok(listed) => {
                    inner.servers.lock().remove(&c.id);
                    inner.set_config(|cfg| {
                        let Some(k) = cfg.connectors.iter_mut().find(|k| k.id == c.id) else {
                            return;
                        };
                        let settings = k.server.get_or_insert_with(ServerSettings::default);
                        let preset = settings.preset.as_deref().and_then(preset);
                        merge(&mut settings.models, listed, preset);
                        // The first connector: new conversations run on its first model that takes
                        // tools (the memory's zoom). Owned: the pick keeps its model.
                        let first = settings
                            .models
                            .iter()
                            .find(|m| m.tools != Some(false))
                            .map(|m| m.id.clone());
                        if cfg.default_pick.is_none()
                            && let Some(model) = first
                        {
                            cfg.default_pick = Some(alpaa_core::Pick {
                                connector: c.id.clone(),
                                model,
                                effort: None,
                                speed: None,
                            });
                        }
                    });
                    inner.emit_connectors();
                }
                Err(why) => {
                    tracing::info!("{}: model list: {why}", c.id);
                    // Owned: the failure stays shown until the next read.
                    inner
                        .servers
                        .lock()
                        .insert(c.id.clone(), (n, Listing::Failed(why)));
                    inner.emit_connectors();
                }
            }
        });
    }
}

#[cfg(test)]
mod tests;
