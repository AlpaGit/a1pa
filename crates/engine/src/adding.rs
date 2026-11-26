//! A new connector, as each interface adds it: a unique id and its name in the interface's
//! language (each one says it its own way). An account, the first of its kind too, gets a folder
//! of its own (`connect::account_dir`): a sign-in made in a terminal never moves it. And an
//! account added in one gesture (an empty state that found its CLI, a terminal's palette): added,
//! picked if nothing is, its login run in its folder.

use alpaa_core::Pick;

use crate::Engine;
use crate::config::{ConnectorConfig, ConnectorKind};
use crate::connect::default_model;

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
        ConnectorKind::GoogleAccount => "google",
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
        // Its own folder under a1pa's data: never the CLI's, which a terminal's sign-in changes.
        config_dir: None,
        server: None,
        agent: None,
        cli: None,
        own_models: None,
    }
}

impl Engine {
    /// Adds an account of `kind`, named `name` in the asking interface's language, picks it if
    /// nothing is picked yet, and runs its login in its own folder (the browser usually needs
    /// one click when the user is signed in there already).
    pub fn add_account(&self, kind: ConnectorKind, name: &str) {
        // The settings are a copy out of the engine's lock, read before the connector goes in
        // (its id) and after (whether something is picked): one gesture, two small reads.
        let c = new_connector(kind, &self.config().connectors, None, name);
        // The config keeps one copy; this one goes on to the pick and the login.
        // Skip the immediate model probe for a new Google account: `login_google` reads it as soon
        // as sign-in finishes, avoiding a spurious reconnect flash while the browser login runs.
        if kind == ConnectorKind::GoogleAccount {
            self.insert_connector(c.clone());
        } else {
            self.add_connector(c.clone());
        }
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
    use crate::connect::account_dir;

    /// Each account gets its id, its name and a folder of its own, the first of its kind too:
    /// never the CLI's own, where a sign-in made in a terminal would change it.
    #[test]
    fn a_new_account_gets_its_own_id_name_and_folder() {
        let kind = ConnectorKind::AnthropicAccount;
        let paths = crate::config::Paths::in_dir(std::path::Path::new("data"));
        let first = new_connector(kind, &[], None, "Claude");
        assert_eq!(
            (first.id.as_str(), first.name.as_str()),
            ("claude", "Claude")
        );
        let second = new_connector(kind, std::slice::from_ref(&first), None, "Claude");
        assert_eq!(
            (second.id.as_str(), second.name.as_str()),
            ("claude-2", "Claude 2")
        );
        let (one, two) = (account_dir(&first, &paths), account_dir(&second, &paths));
        assert!(one.starts_with(paths.accounts()) && two.starts_with(paths.accounts()));
        assert_ne!(one, two);
        assert!(!crate::connect::follows_cli(&first, &paths));
    }
}
