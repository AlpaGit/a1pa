//! The real connectors behind the engine (docs/CONNECTORS.md): each kind to its provider, their
//! prices, the models each offers and how a model maps from one connector to another, the
//! accounts' folders, their sign-in status, their plan windows and their official login.
//!
//! `Options::factory` stays injectable: tests and demos pass fakes, the app passes `factory()`.
//! So does what reads the accounts' plan windows (`plan_reader`, given to
//! `Engine::read_plans`): an engine that is not given it never starts a CLI to read them.

use std::path::PathBuf;
use std::time::Duration;

pub use alpaa_connectors::PlanLimits;
use alpaa_connectors::{
    ANTHROPIC, AccountStatus, CLAUDE_CODE, CODEX, ClaudeCodeCli, CliConfig, CodexCli, Model, OPENAI,
};

use crate::config::{ConnectorConfig, ConnectorKind, Paths};
use crate::demo::machine::Machine;
use crate::{Engine, Link, demo};

mod build;
mod efforts;
mod label;
pub mod offering;

pub use build::{
    CommandReader, ImageMaker, PlanReader, command_reader, factory, image_maker, plan_reader,
    pricer, reset_spender,
};
pub use efforts::{efforts, takes_effort, takes_efforts};
pub use label::model_label;
pub use offering::Offering;

/// How often a login in progress checks whether the account is signed in, and for how long.
const LOGIN_POLL: Duration = Duration::from_secs(2);
const LOGIN_FOR: Duration = Duration::from_secs(600);

const DEMO: &[Model] = &[
    // Both speeds: a demo run shows them (screenshots), as it shows the efforts.
    Model {
        id: demo::MODEL,
        light: true,
        middle: true,
        listed_only: false,
        speeds: &[alpaa_core::FAST, alpaa_core::ULTRAFAST],
        default_effort: Some("medium"),
        context: 200_000,
        recalls_from: None,
    },
    Model {
        id: demo::REFUSING,
        light: false,
        middle: false,
        listed_only: false,
        speeds: &[],
        default_effort: Some("medium"),
        context: 200_000,
        recalls_from: None,
    },
    Model {
        id: demo::LIMITED,
        light: false,
        middle: false,
        listed_only: false,
        speeds: &[],
        default_effort: Some("medium"),
        context: 200_000,
        recalls_from: None,
    },
];

/// An account's CLI as its settings start it: its folder, and the program, arguments and
/// variables the user set (`[connector.cli]`).
pub fn cli_config(c: &ConnectorConfig, paths: &Paths) -> CliConfig {
    let config = CliConfig::new(account_dir(c, paths));
    let Some(cli) = &c.cli else {
        return config;
    };
    let program = cli
        .program
        .as_deref()
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .map(PathBuf::from);
    // Copied, the variables and the arguments: the provider outlives the settings it was
    // built from (a handful of words, once per build).
    let env = cli
        .env
        .iter()
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    config.launched(program, cli.args.clone(), env)
}

/// An account's folder for its CLI. The first account of a kind uses the CLI's own folder, so a
/// login the user already has works at once (zero friction); the others get one each.
pub fn account_dir(c: &ConnectorConfig, paths: &Paths) -> PathBuf {
    c.config_dir
        .clone()
        .unwrap_or_else(|| paths.accounts().join(&c.id))
}

/// Whether connectors `a` and `b` keep their sessions in one store: the same connector, or two
/// ChatGPT accounts, whose folders share the user's Codex sessions (`codex_home`). A session one
/// opened goes on in the other (Smart-Compact off).
pub(crate) fn share_sessions(config: &crate::config::Config, a: &str, b: &str) -> bool {
    let kind = |id: &str| config.connector(id).map(|c| c.kind);
    a == b
        || (kind(a) == Some(ConnectorKind::ChatgptAccount)
            && kind(b) == Some(ConnectorKind::ChatgptAccount))
}

/// The CLI's own folder for a kind of account.
pub fn default_account_dir(kind: ConnectorKind) -> Option<PathBuf> {
    let home = std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)?;
    match kind {
        ConnectorKind::AnthropicAccount => Some(home.join(".claude")),
        ConnectorKind::ChatgptAccount => Some(home.join(".codex")),
        _ => None,
    }
}

pub(crate) fn catalog(kind: ConnectorKind) -> &'static [Model] {
    match kind {
        ConnectorKind::AnthropicApi => ANTHROPIC,
        ConnectorKind::OpenaiApi => OPENAI,
        ConnectorKind::AnthropicAccount => CLAUDE_CODE,
        ConnectorKind::ChatgptAccount => CODEX,
        ConnectorKind::Demo => DEMO,
        // A server's and an agent's models are in their settings (`server_models`,
        // `agent_models`).
        ConnectorKind::Server | ConnectorKind::Agent => &[],
    }
}

/// An agent's models as its settings list them, else the agent's own default: what it runs
/// when it lets none be chosen. None: not an agent.
fn agent_models(c: &ConnectorConfig) -> Option<Vec<&str>> {
    if c.kind != ConnectorKind::Agent {
        return None;
    }
    let listed: Vec<&str> = c
        .agent
        .iter()
        .flat_map(|a| &a.models)
        .map(|m| m.id.as_str())
        .collect();
    Some(if listed.is_empty() {
        vec![alpaa_connectors::AGENT_DEFAULT_MODEL]
    } else {
        listed
    })
}

/// A server's models as its settings list them; None: not a server.
fn server_models(c: &ConnectorConfig) -> Option<&[crate::config::ServerModelSettings]> {
    match (c.kind, &c.server) {
        (ConnectorKind::Server, Some(s)) => Some(&s.models),
        (ConnectorKind::Server, None) => Some(&[]),
        _ => None,
    }
}

/// The models a connector offers, best first: its kind's catalog, or a server's or an agent's
/// own list; then the ones its user added.
pub fn models(c: &ConnectorConfig) -> Vec<&str> {
    let mut list = match (agent_models(c), server_models(c)) {
        (Some(list), _) => list,
        (None, Some(list)) => list.iter().map(|m| m.id.as_str()).collect(),
        // Nothing read yet: a model only some keys have waits for the key's list.
        (None, None) => catalog(c.kind)
            .iter()
            .filter(|m| !m.listed_only)
            .map(|m| m.id)
            .collect(),
    };
    add_own(c, &mut list);
    list
}

/// The models the user added by hand to `c`, after its own (not a server's: its settings list
/// every model it has, with what each takes).
pub(crate) fn add_own<'a>(c: &'a ConnectorConfig, list: &mut Vec<&'a str>) {
    if c.kind == ConnectorKind::Server {
        return;
    }
    for id in c.own_models.iter().flat_map(|o| &o.added) {
        let id = id.trim();
        if !id.is_empty() && !list.contains(&id) {
            list.push(id);
        }
    }
}

/// The default model of a connector as its settings and catalog say, before anything was read
/// of it (a connector just added): the first (best) one. Once its account or its key's provider
/// told what it offers, `Offering::default_model` says.
pub fn default_model(c: &ConnectorConfig) -> String {
    Offering::settings(c)
        .default_model()
        .map(str::to_string)
        .unwrap_or_default()
}

/// Who makes a connector's models: switching inside one keeps the model's range. A server's
/// are its own: a model maps to one of a server only by its id.
fn family(kind: ConnectorKind) -> u8 {
    match kind {
        ConnectorKind::AnthropicAccount | ConnectorKind::AnthropicApi => 0,
        ConnectorKind::ChatgptAccount | ConnectorKind::OpenaiApi => 1,
        ConnectorKind::Demo => 2,
        ConnectorKind::Server => 3,
        ConnectorKind::Agent => 4,
    }
}

/// A model's range inside its family: `opus` for `claude-opus-5-5` and the alias `opus`, `sol`
/// for `gpt-6.1-sol`.
pub(crate) fn range(model: &str) -> Option<&str> {
    model
        .split('-')
        .filter(|w| !w.is_empty() && w.chars().all(|c| c.is_ascii_alphabetic()))
        .find(|w| !matches!(*w, "claude" | "gpt"))
}

/// Whether `word` is the range of a model some connector offers (`opus`, `sol`).
pub(crate) fn is_range(word: &str) -> bool {
    use ConnectorKind::*;
    [
        ChatgptAccount,
        OpenaiApi,
        AnthropicAccount,
        AnthropicApi,
        Server,
        Agent,
        Demo,
    ]
    .into_iter()
    .any(|kind| catalog(kind).iter().any(|m| range(m.id) == Some(word)))
}

/// Whether what binds `key` (a model, or a range of models: a usage limit) binds `model`: the
/// limit of `opus` binds `claude-opus-5-5`, that of `gpt-6.1-sol` only that model.
pub(crate) fn binds(key: &str, model: &str) -> bool {
    model == key || range(model) == Some(key)
}

/// The model of `to` that stands for `model` of `from` (docs/CONNECTORS.md §4), among those `to`
/// offers now (what its account or its key's provider told, else its catalog): the same model if
/// `to` offers it (an alias of `from` as the model it resolves to there: `opus` on an account
/// that runs Opus 6 is Opus 6), else the one it offers that stands for the same range in the same
/// family (`Offering::in_range`: an account's alias `opus` and the API's `claude-opus-5-5`; the
/// catalog's order, best first, then the provider's, newest first; never a model for completions
/// only); None if `to` has nothing close.
pub fn equivalent<'a>(from: Offering<'_>, model: &str, to: Offering<'a>) -> Option<&'a str> {
    let listed = to.models();
    let told = !to.offered.is_empty();
    let resolved = from.resolved(model);
    if let Some(m) = listed.iter().copied().find(|m| {
        *m == model || *m == resolved || (told && (to.same(m, model) || to.same(m, resolved)))
    }) {
        return Some(m);
    }
    if family(from.config.kind) != family(to.config.kind) {
        return None;
    }
    let want = range(model)?;
    if told {
        return to.in_range(want);
    }
    catalog(to.config.kind)
        .iter()
        .find(|m| range(m.id) == Some(want) && !m.listed_only)
        .map(|m| m.id)
}

/// Whether `model` of `c` runs at this speed, as its catalog or its settings say (what an account
/// told it offers: `Offering`).
pub fn takes_speed(c: &ConnectorConfig, model: &str, speed: &str) -> bool {
    Offering::settings(c).takes_speed(model, speed)
}

/// An account's link, as its CLI's status tells it (None: not an account). On a scenario's
/// machine (`pretend`), as it pretends: no CLI started.
async fn status(c: &ConnectorConfig, paths: &Paths, pretend: Option<Machine>) -> Option<Link> {
    let st = match (pretend, c.kind) {
        (Some(machine), kind) => machine.status(kind),
        (None, ConnectorKind::AnthropicAccount) => {
            ClaudeCodeCli::new(cli_config(c, paths)).status().await
        }
        (None, ConnectorKind::ChatgptAccount) => CodexCli::new(cli_config(c, paths)).status().await,
        _ => return None,
    };
    Some(match st {
        AccountStatus::SignedIn { .. } => Link::Connected,
        AccountStatus::SignedOut | AccountStatus::ApiKey => Link::Disconnected,
        AccountStatus::Missing => Link::Missing,
        AccountStatus::Unknown(_) => Link::Unread,
    })
}

/// A login runs in a console of its own, where the CLI asks what it needs.
#[cfg(windows)]
pub(crate) fn own_console(command: &mut std::process::Command) {
    use std::os::windows::process::CommandExt;
    const CREATE_NEW_CONSOLE: u32 = 0x0000_0010;
    command.creation_flags(CREATE_NEW_CONSOLE);
}

#[cfg(not(windows))]
pub(crate) fn own_console(_command: &mut std::process::Command) {}

impl Engine {
    /// Checks the accounts' sign-in (their CLI's status command: no model call), so the picker
    /// shows the real state before the user meets it (docs/CONNECTORS.md §5.2); then, once
    /// `read_plans` was asked, reads the plan windows of those signed in, unless told lately.
    /// Every account at once, and never blocks: the app asks once its window is shown.
    pub fn check_accounts(&self) {
        let accounts: Vec<ConnectorConfig> = self
            .inner
            .config
            .read()
            .connectors
            .iter()
            .filter(|c| c.kind.is_account())
            .cloned()
            .collect();
        for c in accounts {
            let inner = self.inner.clone();
            self.inner.rt.spawn(async move {
                // Its CLI is looked for on the PATH of the user's login shell.
                crate::login_env::ready().await;
                let pretend = inner.pretend.get().copied();
                match status(&c, &inner.paths, pretend).await {
                    Some(Link::Connected) => {
                        inner.reconnected(&c.id);
                        // Read if its pace says so (`plans::cadence`): at the start, it does.
                        if !inner.due_accounts(Some(&c.id)).is_empty() {
                            inner.read_plan(&c, crate::plans::cadence::FLOOR).await;
                        }
                    }
                    // A state it could not read says nothing more than what was known: it never
                    // hides "signed out" nor makes such an account reachable.
                    Some(Link::Unread) => {
                        let known = inner
                            .links
                            .lock()
                            .get(&c.id)
                            .is_some_and(|l| *l != Link::Unknown);
                        if !known {
                            inner.link(&c.id, Link::Unread);
                        }
                    }
                    // Not installed or signed out: said so, never a check on its way for good.
                    Some(link) => inner.link(&c.id, link),
                    None => {}
                }
                // And whether its CLI's version works with a1pa (`clis`), unless it is a
                // scenario's, which starts none.
                if pretend.is_none() {
                    crate::clis::check(&inner, &c).await;
                }
            });
        }
    }

    /// Runs an account's official login in its own console (the browser opens), then waits until
    /// the account is signed in and answers what waited on it (docs/CONNECTORS.md §5.3). Never
    /// blocks.
    pub fn login(&self, c: ConnectorConfig) {
        // A scenario's machine logs in nothing: no console opens for a capture.
        if self.inner.pretend.get().is_some() {
            tracing::info!("connector {}: a scenario starts no login", c.id);
            return;
        }
        if c.kind == ConnectorKind::Agent {
            self.inner.login_agent(c);
            return;
        }
        let inner = self.inner.clone();
        self.inner.rt.spawn(async move {
            // Its CLI is looked for on the PATH of the user's login shell.
            crate::login_env::ready().await;
            let paths = inner.paths.clone();
            if status(&c, &paths, None).await == Some(Link::Connected) {
                inner.reconnected(&c.id);
                return;
            }
            let config = cli_config(&c, &paths);
            let kind = c.kind;
            let started = tokio::task::spawn_blocking(move || -> Result<(), String> {
                std::fs::create_dir_all(&config.config_dir).map_err(|e| e.to_string())?;
                let cmd = match kind {
                    ConnectorKind::AnthropicAccount => ClaudeCodeCli::new(config).login_command(),
                    ConnectorKind::ChatgptAccount => CodexCli::new(config).login_command(),
                    _ => return Err("not an account".into()),
                }
                .map_err(|e| e.to_string())?;
                let mut command = cmd.command();
                own_console(&mut command);
                command.spawn().map(drop).map_err(|e| e.to_string())
            })
            .await;
            match started {
                Ok(Ok(())) => {}
                Ok(Err(e)) => {
                    tracing::warn!("starting a login: {e}");
                    return;
                }
                Err(e) => {
                    tracing::warn!("starting a login: {e}");
                    return;
                }
            }
            let start = tokio::time::Instant::now();
            while start.elapsed() < LOGIN_FOR {
                tokio::time::sleep(LOGIN_POLL).await;
                if status(&c, &paths, None).await == Some(Link::Connected) {
                    inner.reconnected(&c.id);
                    return;
                }
            }
        });
    }
}

#[cfg(test)]
pub(crate) mod tests;
