//! The connectors as the app shows them: their models' names, a new connector's name and id.
//! Everything that reaches a provider (building it, prices, accounts' status and login) lives in
//! the engine (`alpaa_engine::connect`, AGENTS.md §6: the app never depends on `connectors`).

use std::sync::Arc;

use alpaa_engine::Engine;
use alpaa_engine::config::{ConnectorConfig, ConnectorKind};
pub use alpaa_engine::connect::default_model;

/// A model's name as people say it (`alpaa_engine::connect::model_label`).
pub fn model_label(id: &str) -> String {
    alpaa_engine::connect::model_label(id, crate::strings::demo())
}

/// Runs an account's official login; the engine answers what waited on it once signed in.
pub fn login(c: ConnectorConfig, engine: Arc<Engine>) {
    engine.login(c);
}

/// Adds an account of `kind` in a folder of its own, the default pick if there is none yet, and
/// runs its login there.
pub fn add_account(kind: ConnectorKind, engine: &Arc<Engine>) {
    engine.add_account(kind, name(kind));
}

/// A new connector of a kind, with a unique id among `existing`, named in the interface's
/// language (`alpaa_engine::adding`).
pub fn new_connector(
    kind: ConnectorKind,
    existing: &[ConnectorConfig],
    key: Option<String>,
) -> ConnectorConfig {
    alpaa_engine::adding::new_connector(kind, existing, key, name(kind))
}

/// A new connector's name, in the interface's language.
fn name(kind: ConnectorKind) -> &'static str {
    match kind {
        ConnectorKind::AnthropicApi => crate::strings::api_anthropic(),
        ConnectorKind::OpenaiApi => crate::strings::api_openai(),
        ConnectorKind::AnthropicAccount => crate::strings::account_claude(),
        ConnectorKind::ChatgptAccount => crate::strings::account_chatgpt(),
        ConnectorKind::Server => crate::strings::server(),
        ConnectorKind::Agent => crate::strings::acp_agent(),
        ConnectorKind::GoogleAccount => crate::strings::account_google(),
        ConnectorKind::Demo => crate::strings::demo(),
    }
}
