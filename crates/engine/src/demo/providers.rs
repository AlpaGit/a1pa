//! The providers set up in every state a row shows, for the screenshots of the settings: a
//! Claude account as its CLI told it at rest (who, plan, a window), an OpenAI key that spent a
//! little today, an OpenRouter server with its models, and two agents whose program is not on
//! the machine: Gemini CLI, the user's to install, and Antigravity, which a1pa fetches. The
//! account's state is the pretended machine's (`A1PA_CLIS`: `claude:in` connected, else signed
//! out); nothing is started or called.

use alpaa_core::Usage;

use crate::config::{
    AgentSettings, ConnectorConfig, ConnectorKind, ServerModelSettings, ServerSettings,
};
use crate::{Engine, Link};

/// A connector of the scenario, its kind's settings left to the caller.
fn connector(id: &str, kind: ConnectorKind, name: &str) -> ConnectorConfig {
    // Owned strings: the settings keep them (a demo, once at start).
    ConnectorConfig {
        id: id.into(),
        kind,
        name: name.into(),
        key: None,
        base_url: None,
        config_dir: None,
        server: None,
        agent: None,
        cli: None,
        own_models: None,
    }
}

pub(super) fn providers(engine: &Engine) {
    engine.add_connector(connector(
        "claude-perso",
        ConnectorKind::AnthropicAccount,
        "Compte Claude",
    ));
    let key = ConnectorConfig {
        key: Some("sk-demo".into()),
        ..connector("openai", ConnectorKind::OpenaiApi, "Clé API")
    };
    let models = [
        "openai/gpt-6.1",
        "anthropic/claude-opus-5.5",
        "deepseek/deepseek-v4",
    ]
    .map(|id| ServerModelSettings {
        id: id.into(),
        ..Default::default()
    });
    let openrouter = ConnectorConfig {
        key: Some("sk-or-demo".into()),
        base_url: Some("https://openrouter.ai/api/v1".into()),
        server: Some(ServerSettings {
            preset: Some("openrouter".into()),
            models: models.into(),
            ..Default::default()
        }),
        ..connector("openrouter", ConnectorKind::Server, "OpenRouter")
    };
    let gemini = ConnectorConfig {
        agent: Some(AgentSettings {
            preset: Some("gemini".into()),
            command: "gemini".into(),
            args: vec!["--acp".into()],
            ..Default::default()
        }),
        ..connector("gemini", ConnectorKind::Agent, "Gemini CLI")
    };
    let antigravity = ConnectorConfig {
        agent: Some(AgentSettings {
            preset: Some("antigravity".into()),
            command: "agy".into(),
            args: vec!["acp".into()],
            ..Default::default()
        }),
        ..connector("antigravity", ConnectorKind::Agent, "Antigravity")
    };
    // Straight into the settings: added the usual way, the server's models and the agents would
    // be read, and the scenario calls nothing.
    engine.set_config(|c| c.connectors.extend([key, openrouter, gemini, antigravity]));
    engine.inner.link("gemini", Link::Missing);
    // As a read finds it: its program missing, said by its listing.
    engine
        .inner
        .listing_failed("antigravity", crate::servers::Listing::Missing);
    let mut usage = engine.inner.usage.lock();
    usage.offer(
        "claude-perso",
        alpaa_connectors::Offer {
            identity: Some("moi@exemple.fr".into()),
            ..Default::default()
        },
    );
    usage.window_read("claude-perso", "five_hour", 0.42, Some(7_200));
    usage.plan("claude-perso", "max".into());
    usage.add("openai", Usage::default(), 1_240_000, false, None);
}
