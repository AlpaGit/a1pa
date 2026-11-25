//! Coding agents of the user's own, through the Agent Client Protocol, Pi's RPC mode or OpenCode's
//! server (docs/CONNECTORS.md §1.4):
//! the presets (`presets`), a new agent connector, what its settings make for the connector
//! (`config`), and what it offers, read from it when added or on demand (never at startup:
//! reading starts the agent) and merged into its settings.

pub mod fetched;
pub(crate) mod install;
mod login;
pub mod presets;
pub mod registry;

use std::sync::Arc;

use alpaa_connectors::{AcpConfig, AgentFacts, ReadFailure};

pub use login::{login_command, open_in_system};
pub use presets::{PRESETS, Preset, preset};

use crate::config::{
    AgentModelSettings, AgentProfileSettings, AgentProtocol, AgentSettings, ConnectorConfig,
    ConnectorKind,
};
use crate::servers::Listing;
use crate::{Inner, Link};

/// What the connector needs of an agent connector's settings.
pub(crate) fn config(c: &ConnectorConfig) -> AcpConfig {
    // The settings stay the engine's; the connector gets its own copy, built once per change.
    let s = c.agent.clone().unwrap_or_default();
    AcpConfig {
        name: c.name.clone(),
        command: s.command,
        args: s.args,
        env: s.env.into_iter().collect(),
        images: s.images.unwrap_or(false),
        antigravity: None,
    }
}

/// A command line as typed: words split at blanks, a quoted part kept whole.
pub fn words(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut word = String::new();
    let mut quote: Option<char> = None;
    let mut any = false;
    for c in line.chars() {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (Some(_), c) => word.push(c),
            (None, '"' | '\'') => {
                quote = Some(c);
                any = true;
            }
            (None, c) if c.is_whitespace() => {
                if any || !word.is_empty() {
                    out.push(std::mem::take(&mut word));
                }
                any = false;
            }
            (None, c) => word.push(c),
        }
    }
    if any || !word.is_empty() {
        out.push(word);
    }
    out
}

/// A command line from words, quoting those with blanks: what the settings show.
pub fn line(command: &str, args: &[String]) -> String {
    quoted(std::iter::once(command).chain(args.iter().map(String::as_str)))
}

/// Arguments alone as the settings show them, quoted as `line` quotes them.
pub fn args_line(args: &[String]) -> String {
    quoted(args.iter().map(String::as_str))
}

/// Each word, quoted when it has blanks, joined once into the line the settings show (a few
/// words, made when the field opens).
fn quoted<'a>(words: impl Iterator<Item = &'a str>) -> String {
    words
        .map(|w| {
            if w.contains('"') {
                format!("'{w}'")
            } else if w.is_empty() || w.contains(char::is_whitespace) || w.contains('\'') {
                format!("\"{w}\"")
            } else {
                w.to_string()
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// A new agent connector from `preset`, or from the command line typed (`line`), with an id
/// `taken` says is free. None: no command at all. What it offers is read once it is added.
pub fn new_agent(
    preset: Option<&Preset>,
    taken: impl Fn(&str) -> bool,
    line: Option<&str>,
) -> Option<ConnectorConfig> {
    let typed = line.map(words).filter(|w| !w.is_empty());
    let (command, args) = match (&typed, preset) {
        (Some(w), _) => (w[0].clone(), w[1..].to_vec()),
        (None, Some(p)) => (
            p.command.to_string(),
            p.args.iter().map(|a| a.to_string()).collect(),
        ),
        (None, None) => return None,
    };
    let base = preset.map_or("agent", |p| p.id);
    // Owned: the connector keeps its id.
    let mut id = base.to_string();
    let mut n = 2;
    while taken(&id) {
        id = format!("{base}-{n}");
        n += 1;
    }
    // Owned: the connector keeps its name; one set up from nothing is named after its program.
    let name = match preset {
        Some(p) if n > 2 => format!("{} {}", p.name, n - 1),
        Some(p) => p.name.to_string(),
        None => program_name(&command),
    };
    Some(ConnectorConfig {
        id,
        kind: ConnectorKind::Agent,
        name,
        key: None,
        base_url: None,
        config_dir: None,
        server: None,
        agent: Some(AgentSettings {
            preset: preset.map(|p| p.id.to_string()),
            protocol: preset.and_then(|p| p.protocol),
            command,
            args,
            ..AgentSettings::default()
        }),
        cli: None,
        own_models: None,
    })
}

/// A program's name without its folder or extension (`C:\tools\kimi.exe`: `kimi`).
fn program_name(command: &str) -> String {
    let file = std::path::Path::new(command)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or(command);
    file.to_string()
}

/// Whether agent `c` is reached over HTTP (OpenCode's server): its "command" is an address.
pub fn speaks_http(c: &ConnectorConfig) -> bool {
    c.agent.as_ref().and_then(|a| a.protocol) == Some(AgentProtocol::OpenCode)
}

/// Reads what agent `c` offers, by the protocol it speaks.
pub(crate) async fn read(c: &ConnectorConfig) -> Result<AgentFacts, ReadFailure> {
    match c.agent.as_ref().and_then(|a| a.protocol) {
        Some(AgentProtocol::Pi) => alpaa_connectors::read_pi(&config(c)).await,
        Some(AgentProtocol::OpenCode) => alpaa_connectors::read_opencode(&config(c)).await,
        None => alpaa_connectors::read_agent(&config(c)).await,
    }
}

/// What an agent told of itself, into its settings: its models in its order, with the names
/// and the efforts it gave them (the user's own names live in `own_models`), and its profiles.
pub(crate) fn merge(settings: &mut AgentSettings, facts: AgentFacts) {
    settings.images = Some(facts.images);
    settings.profile = facts
        .profile
        .filter(|p| facts.profiles.iter().any(|x| x.id == *p));
    settings.profiles = facts
        .profiles
        .into_iter()
        .map(|p| AgentProfileSettings {
            name: (p.name != p.id).then_some(p.name),
            id: p.id,
            about: p.about,
        })
        .collect();
    settings.models = facts
        .models
        .into_iter()
        .map(|m| AgentModelSettings {
            name: (m.name != m.id).then_some(m.name),
            id: m.id,
            efforts: m.efforts,
        })
        .collect();
}

impl Inner {
    /// Reads what agent `c` offers into its settings (`n`: this read's number, the latest one
    /// counting), as a server's model list is read.
    pub(crate) fn read_agent(self: &Arc<Self>, c: ConnectorConfig, n: u64) {
        let inner = Arc::clone(self);
        self.rt.spawn(async move {
            // The agent is looked for on the PATH of the user's login shell.
            crate::login_env::ready().await;
            let read = read(&c).await;
            let latest = inner
                .servers
                .lock()
                .get(&c.id)
                .is_some_and(|(at, _)| *at == n);
            if !latest {
                return;
            }
            match read {
                Ok(facts) => {
                    inner.servers.lock().remove(&c.id);
                    // It answers: signed in since a refusal, installed since a turn found no program,
                    // what waited on it goes again.
                    inner.reconnected(&c.id);
                    // The model a new session runs on, when the agent names it among its own.
                    let current = facts
                        .current
                        .clone()
                        .filter(|m| facts.models.iter().any(|x| x.id == *m));
                    inner.set_config(|cfg| {
                        let Some(k) = cfg.connectors.iter_mut().find(|k| k.id == c.id) else {
                            return;
                        };
                        let settings = k.agent.get_or_insert_with(AgentSettings::default);
                        merge(settings, facts);
                        // The first connector: new conversations run on it, on the model the
                        // agent runs by default (Owned: the pick keeps its model).
                        let model = current
                            .or_else(|| settings.models.first().map(|m| m.id.clone()))
                            .unwrap_or_else(|| alpaa_connectors::AGENT_DEFAULT_MODEL.to_string());
                        if cfg.default_pick.is_none() {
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
                Err(failure) => {
                    tracing::info!("{}: agent: {failure:?}", c.id);
                    let listing = match failure {
                        ReadFailure::Missing => Listing::Missing,
                        ReadFailure::Version(v) => Listing::Version(v),
                        ReadFailure::Silent => Listing::Silent,
                        ReadFailure::Said(why) => Listing::Failed(why),
                        // Only the user can sign in: the card offers it, as for a turn the agent
                        // refused for the same reason.
                        ReadFailure::SignIn(_) => {
                            inner.link(&c.id, Link::Disconnected);
                            Listing::SignIn
                        }
                    };
                    // The failure stays shown until the next read.
                    inner.servers.lock().insert(c.id.clone(), (n, listing));
                    inner.emit_connectors();
                }
            }
        });
    }
}

#[cfg(test)]
mod tests;
