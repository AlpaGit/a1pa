//! The providers set up in every state a row shows, for the screenshots of the settings: a
//! Claude account as its CLI told it at rest (who, plan, a window), an OpenAI key that spent a
//! little today, a Google account as agy told it (its plan, its models), an OpenRouter server with its models, a Google Gemini server with Google's,
//! and two agents whose program is not on
//! the machine: Gemini CLI, the user's to install, and Antigravity, which a1pa fetches. The
//! accounts' state is the pretended machine's (`A1PA_CLIS`: `claude:in`, `agy:in` connected, else
//! signed out); nothing is started or called.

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
    // A Gemini key's list as Google's endpoint gives it, read through the preset: Google's
    // models in its order, with their facts.
    let mut google_models = Vec::new();
    crate::servers::merge(
        &mut google_models,
        alpaa_connectors::google::GEMINI
            .iter()
            .rev()
            .map(|g| alpaa_connectors::ListedModel {
                // Owned: the list a read would give, once at start.
                id: format!("models/{}", g.model.id),
                ..Default::default()
            })
            .collect(),
        crate::servers::preset("google"),
    );
    let google = ConnectorConfig {
        key: Some("gemini-demo".into()),
        base_url: Some("https://generativelanguage.googleapis.com/v1beta/openai".into()),
        server: Some(ServerSettings {
            preset: Some("google".into()),
            models: google_models,
            ..Default::default()
        }),
        ..connector("google", ConnectorKind::Server, "Google Gemini")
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
    // A Google account as a read of agy leaves it: a Pro plan's models, with their names.
    let pro = || {
        [
            ("gemini-4-neon", "Gemini 4 Neon"),
            ("gemini-4-hydrogen", "Gemini 4 Hydrogen"),
            ("gemini-3.8-flash", "Gemini 3.8 Flash"),
            ("claude-opus-5-5", "Claude Opus 5.5"),
        ]
        .map(|(id, name)| crate::config::AgentModelSettings {
            id: id.into(),
            name: Some(name.into()),
            efforts: vec!["low".into(), "medium".into(), "high".into()],
        })
    };
    let google_account = ConnectorConfig {
        agent: Some(AgentSettings {
            images: Some(true),
            models: pro().into(),
            ..Default::default()
        }),
        ..connector(
            "google-account",
            ConnectorKind::GoogleAccount,
            "Compte Google",
        )
    };
    let google_account_2 = ConnectorConfig {
        agent: Some(AgentSettings {
            images: Some(true),
            models: pro().into(),
            ..Default::default()
        }),
        ..connector(
            "google-account-2",
            ConnectorKind::GoogleAccount,
            "Compte Google 2",
        )
    };
    // Straight into the settings: added the usual way, the server's models and the agents would
    // be read, and the scenario calls nothing.
    engine.set_config(|c| {
        c.connectors.extend([
            key,
            google_account,
            google_account_2,
            openrouter,
            google,
            gemini,
            antigravity,
        ])
    });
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
    usage.plan("google-account", "Google AI Pro".into());
    usage.window_read("google-account", "five_hour_gemini", 0.38, Some(10_800));
    usage.window_read("google-account", "seven_day_gemini", 0.12, Some(432_000));
    usage.plan("google-account-2", "Google AI Pro".into());
    usage.window_read("google-account-2", "five_hour_gemini", 0.15, Some(14_400));
    usage.add("openai", Usage::default(), 1_240_000, false, None);
}
