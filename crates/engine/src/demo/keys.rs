//! The `key-models` scenario: an Anthropic API key whose provider lists a model a1pa's catalog
//! does not know yet, and no longer lists one it does, as a read at rest finds them
//! (`key_models::offered`, from the entries of Anthropic's own model list): the picker shows the
//! new one after the known ones, and the one gone is no longer there. Nothing is asked of a
//! provider.

use alpaa_connectors::{EFFORTS, ListedModel, Offer};
use alpaa_core::{Kind, Pick};
use alpaa_memory::NewMsg;

use crate::Engine;
use crate::config::{ConnectorConfig, ConnectorKind};

/// 2026-09-21, Opus 5.5's release as Anthropic's list gives it.
const SEPT: i64 = 1_789_948_800;

/// An entry as the list reads it: its name, its release, its window, its efforts.
fn listed(id: &str, name: &str, created: i64, efforts: &[&str]) -> ListedModel {
    // Owned: a demo's list, made once at start.
    ListedModel {
        id: id.into(),
        name: Some(name.into()),
        created: Some(created),
        context: Some(1_000_000),
        max_output: Some(128_000),
        vision: Some(true),
        reasoning: Some(true),
        pdf: Some(true),
        efforts: Some(efforts.iter().map(|e| e.to_string()).collect()),
        ..ListedModel::default()
    }
}

pub(super) fn key_models(engine: &Engine) {
    engine.add_connector(ConnectorConfig {
        id: "anthropic-key".into(),
        kind: ConnectorKind::AnthropicApi,
        name: "Clé Anthropic".into(),
        key: Some("sk-ant-demo".into()),
        base_url: None,
        config_dir: None,
        server: None,
        agent: None,
        cli: None,
        own_models: None,
    });
    // Newest first, as Anthropic lists them: a model released after the catalog was written,
    // the two it knows that are still listed (Haiku 5.5 no longer is).
    let list = [
        listed(
            "claude-opus-6",
            "Claude Opus 6",
            SEPT + 45 * 86_400,
            &["low", "medium", "high", "max"],
        ),
        listed("claude-opus-5-5", "Claude Opus 5.5", SEPT, &EFFORTS),
        listed(
            "claude-sonnet-5-5",
            "Claude Sonnet 5.5",
            SEPT - 20 * 86_400,
            &EFFORTS,
        ),
    ];
    let models = crate::key_models::offered(alpaa_connectors::ANTHROPIC, &list);
    engine.inner.usage.lock().offer(
        "anthropic-key",
        Offer {
            identity: None,
            models,
            commands: Vec::new(),
        },
    );
    let meta = engine.create();
    engine.rename(&meta.id, "Plan de migration".into());
    engine.seed(
        &meta.id,
        vec![
            NewMsg::new(Kind::User, "Résume le plan de migration en trois étapes."),
            NewMsg::new(
                Kind::Agent,
                "Un : copier les tables en lecture seule. Deux : basculer les écritures. Trois : vérifier les comptes, puis couper l'ancienne base.",
            ),
        ],
    );
    engine.set_pick(
        &meta.id,
        Pick {
            connector: "anthropic-key".into(),
            model: "claude-opus-5-5".into(),
            effort: None,
            speed: None,
        },
    );
    engine.inner.emit_connectors();
}
