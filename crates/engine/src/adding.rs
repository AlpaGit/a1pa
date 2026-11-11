//! A new connector, as each interface adds it: a unique id, its name in the interface's language
//! (each one says it its own way), and for an account, the CLI's own folder for the first of its
//! kind (a login the user already has works at once). And an account added in one gesture (an
//! empty state that found its CLI, a terminal's palette): added, picked if nothing is, its login
//! run (one already signed in works at once).

use alpaa_core::Pick;

use crate::Engine;
use crate::config::{ConnectorConfig, ConnectorKind};
use crate::connect::{default_account_dir, default_model};

/// A new connector of `kind`, with a unique id among `existing`, named `name` (a number after it
/// for the second of its kind and the next).
pub fn new_connector(
    kind: ConnectorKind,
    existing: &[ConnectorConfig],
    key: Option<String>,
    name: &str,
) -> ConnectorConfig {
    let base = match kind {
        ConnectorKind::AnthropicApi => "anthropic-api",
        ConnectorKind::OpenaiApi => "openai-api",
        ConnectorKind::AnthropicAccount => "claude",
        ConnectorKind::ChatgptAccount => "chatgpt",
        ConnectorKind::Server => "server",
        ConnectorKind::Agent => "agent",
        ConnectorKind::Demo => "demo",
    };
    // Owned: the config keeps the id; a few tries at most, one per connector of the kind.
    let mut id = base.to_string();
    let mut n = 2;
    while existing.iter().any(|c| c.id == id) {
        id = format!("{base}-{n}");
        n += 1;
    }
    let first_of_kind = !existing.iter().any(|c| c.kind == kind);
    // Owned by the config, like the id.
    let name = if first_of_kind {
        name.to_string()
    } else {
        format!("{name} {}", n - 1)
    };
    ConnectorConfig {
        id,
        kind,
        name,
        key,
        base_url: None,
        config_dir: if first_of_kind {
            default_account_dir(kind)
        } else {
            None
        },
        server: None,
        agent: None,
        cli: None,
        own_models: None,
    }
}

impl Engine {
    /// Adds an account of `kind`, named `name` in the asking interface's language, picks it if
    /// nothing is picked yet, and runs its login: one already signed in works at once.
    pub fn add_account(&self, kind: ConnectorKind, name: &str) {
        // The settings are a copy out of the engine's lock, read before the connector goes in
        // (its id) and after (whether something is picked): one gesture, two small reads.
        let c = new_connector(kind, &self.config().connectors, None, name);
        // The config keeps one copy; this one goes on to the pick and the login.
        self.add_connector(c.clone());
        if self.config().default_pick.is_none() {
            self.set_config(|cfg| {
                cfg.default_pick = Some(Pick {
                    // The pick keeps its own id (the config's copy is behind the engine's lock).
                    connector: c.id.clone(),
                    model: default_model(&c),
                    effort: None,
                    speed: None,
                })
            });
        }
        self.login(c);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_second_connector_of_a_kind_gets_its_own_id_and_number() {
        let first = new_connector(ConnectorKind::AnthropicAccount, &[], None, "Claude");
        assert_eq!(
            (first.id.as_str(), first.name.as_str()),
            ("claude", "Claude")
        );
        assert_eq!(
            first.config_dir,
            default_account_dir(ConnectorKind::AnthropicAccount)
        );
        let second = new_connector(
            ConnectorKind::AnthropicAccount,
            std::slice::from_ref(&first),
            None,
            "Claude",
        );
        assert_eq!(
            (second.id.as_str(), second.name.as_str()),
            ("claude-2", "Claude 2")
        );
        assert_eq!(second.config_dir, None, "its own folder, made at login");
    }
}
