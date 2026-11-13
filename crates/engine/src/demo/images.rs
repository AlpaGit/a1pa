//! The `image-made` scenario: a conversation whose turn had a1pa make an image
//! (`generate_image`, `image_gen`) on an OpenAI key, logged as the tool logs it: the call, then
//! the answer that says where the image is kept. The image shows under the steps' line. Nothing
//! is asked of a provider: the scenario's picture stands in. `image-makers`: the same, with
//! servers of xAI and Google Gemini and a ChatGPT account (by its Codex) that make images too
//! (the "Image model" setting's order).

use alpaa_core::{Kind, Pick};
use alpaa_memory::NewMsg;

use crate::Engine;
use crate::config::{ConnectorConfig, ConnectorKind};

pub(super) fn image_made(engine: &Engine) {
    engine.add_connector(ConnectorConfig {
        id: "openai-key".into(),
        kind: ConnectorKind::OpenaiApi,
        name: "Clé OpenAI".into(),
        key: Some("sk-demo".into()),
        base_url: None,
        config_dir: None,
        server: None,
        agent: None,
        cli: None,
        own_models: None,
    });
    let meta = engine.create();
    engine.rename(&meta.id, "Logo du site".into());
    let made = crate::image_gen::stand_in(alpaa_connectors::image_gen::Maker::OpenAi.models()[0]);
    let Ok(hex) = engine.inner.files.put(&made.bytes) else {
        return;
    };
    let named = engine.inner.files.link(&hex, Some("png"));
    // The tool's answer as it says it, the path where it is on this machine.
    let said = format!(
        "Made the image ({}, on \"Clé OpenAI\"), {} {named}. It shows in the chat: the user sees it.",
        made.model,
        crate::files::KEPT_AT
    );
    let said = engine.inner.files.expand(&said).into_owned();
    engine.seed(
        &meta.id,
        vec![
            NewMsg::new(
                Kind::User,
                "Fais-moi un logo pour le site : une montagne, des tons doux.",
            ),
            NewMsg::new(
                Kind::Tool,
                r#"generate_image {"prompt":"A soft mountain logo, pastel tones","size":"1024x1024"}"#,
            ),
            NewMsg::new(Kind::Echo, &said),
            NewMsg::new(
                Kind::Agent,
                "Voici une première version : une montagne en dégradé doux. Je peux varier les couleurs si tu veux.",
            ),
        ],
    );
    engine.set_pick(
        &meta.id,
        Pick {
            connector: "openai-key".into(),
            model: "gpt-6.1-sol".into(),
            effort: None,
            speed: None,
        },
    );
    engine.inner.emit_connectors();
}

pub(super) fn image_makers(engine: &Engine) {
    image_made(engine);
    // Allocated: each server's settings, owned by the engine's (a scenario, once).
    for (id, name, preset, base, model) in [
        ("xai", "xAI", "xai", "https://api.x.ai/v1", "grok-5"),
        (
            "gemini",
            "Google Gemini",
            "google",
            "https://generativelanguage.googleapis.com/v1beta/openai",
            "gemini-3-flash",
        ),
    ] {
        engine.add_connector(ConnectorConfig {
            id: id.into(),
            kind: ConnectorKind::Server,
            name: name.into(),
            key: Some("demo-key".into()),
            base_url: Some(base.into()),
            config_dir: None,
            // A model told: its list is never asked for (a scenario reaches no provider).
            server: Some(crate::config::ServerSettings {
                preset: Some(preset.into()),
                models: vec![crate::config::ServerModelSettings {
                    id: model.into(),
                    ..Default::default()
                }],
                ..Default::default()
            }),
            agent: None,
            cli: None,
            own_models: None,
        });
    }
    // A ChatGPT account makes them by its Codex (never started in a scenario).
    engine.add_connector(ConnectorConfig {
        id: "chatgpt".into(),
        kind: ConnectorKind::ChatgptAccount,
        name: "Compte ChatGPT".into(),
        key: None,
        base_url: None,
        config_dir: None,
        server: None,
        agent: None,
        cli: None,
        own_models: None,
    });
}
