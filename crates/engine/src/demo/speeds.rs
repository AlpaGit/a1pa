//! The `speeds` scenario: a Claude account and a ChatGPT account as their CLIs told them at rest,
//! every model each can use (a larger window, older ones, their efforts, their default ones and
//! their speeds), and a conversation on Opus at the fast speed with a high effort: the composer's
//! button, the model's panel and the model list can be seen without a real account.

use alpaa_connectors::{Offer, OfferedModel, OfferedSpeed};
use alpaa_core::{FAST, Kind, Pick, ULTRAFAST};
use alpaa_memory::NewMsg;

use crate::Engine;
use crate::config::{ConnectorConfig, ConnectorKind};

const EFFORTS: [&str; 5] = ["low", "medium", "high", "xhigh", "max"];

/// A model as a CLI lists it, with its default effort as the account's reader finds it (Claude
/// Code's documentation: medium for the 5.5 family, high for the older ones; Codex's own list).
fn told(id: &str, model: &str, efforts: &[&str], speeds: &[OfferedSpeed]) -> OfferedModel {
    let default = if model.contains("5-5") || model.starts_with("gpt-") {
        "medium"
    } else {
        "high"
    };
    OfferedModel {
        id: id.into(),
        model: model.into(),
        name: String::new(),
        about: String::new(),
        efforts: efforts.iter().map(|e| e.to_string()).collect(),
        default_effort: efforts.contains(&default).then(|| default.to_string()),
        speeds: speeds.to_vec(),
    }
}

pub(super) fn speeds(engine: &Engine) {
    let fast = OfferedSpeed::bare(FAST);
    let codex_fast = OfferedSpeed {
        id: FAST.into(),
        name: "Fast".into(),
        about: "2x speed, increased usage".into(),
    };
    let codex_ultrafast = OfferedSpeed {
        id: ULTRAFAST.into(),
        name: "Ultrafast".into(),
        about: "Even faster, more expensive".into(),
    };
    let mut claude = vec![
        told(
            "default",
            "claude-opus-5-5",
            &EFFORTS,
            std::slice::from_ref(&fast),
        ),
        told("sonnet", "claude-sonnet-5-5", &EFFORTS, &[]),
        told("sonnet[1m]", "claude-sonnet-5-5", &EFFORTS, &[]),
        told("haiku", "claude-haiku-5-5", &EFFORTS, &[]),
        told(
            "claude-opus-4-8",
            "claude-opus-4-8",
            &["low", "medium", "high", "max"],
            std::slice::from_ref(&fast),
        ),
        told(
            "claude-haiku-4-5-20251001",
            "claude-haiku-4-5-20251001",
            &[],
            &[],
        ),
    ];
    let mut chatgpt = vec![
        told(
            "gpt-6-astra",
            "gpt-6-astra",
            &["low", "medium", "high", "xhigh"],
            &[codex_fast.clone(), codex_ultrafast],
        ),
        told(
            "gpt-6.1-sol",
            "gpt-6.1-sol",
            &["low", "medium", "high"],
            std::slice::from_ref(&codex_fast),
        ),
        // Every level, as Codex's own catalog lists it: its panel says from which it searches
        // its memory on its own (`Model::recalls_from`).
        told("gpt-6-luna", "gpt-6-luna", &EFFORTS, &[codex_fast]),
    ];
    // What each CLI's own list says of its models, as Claude Code 2.1.319 and Codex 0.166 say
    // it (none for the ones they say nothing of here): the list shows it after the name.
    for (m, about) in claude.iter_mut().zip([
        "Opus 5.5: best for everyday, complex tasks",
        "",
        "",
        "Fastest for quick answers",
        "",
        "Fastest for quick answers",
    ]) {
        m.about = about.into();
    }
    for (m, about) in chatgpt.iter_mut().zip([
        "Frontier intelligence for the most demanding work.",
        "Latest workhorse model for coding and everyday work.",
        "Fast and affordable model for easier tasks.",
    ]) {
        m.about = about.into();
    }
    for (id, kind, name, who, used, models) in [
        (
            "claude-perso",
            ConnectorKind::AnthropicAccount,
            "Claude perso",
            "moi@exemple.fr",
            0.42,
            claude,
        ),
        (
            "chatgpt-travail",
            ConnectorKind::ChatgptAccount,
            "ChatGPT travail",
            "travail@exemple.fr",
            0.12,
            chatgpt,
        ),
    ] {
        engine.add_connector(ConnectorConfig {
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
        });
        let mut usage = engine.inner.usage.lock();
        usage.offer(
            id,
            Offer {
                identity: Some(who.into()),
                models,
                commands: Vec::new(),
            },
        );
        usage.window_read(id, "five_hour", used, Some(7_200));
    }
    let meta = engine.create();
    engine.rename(&meta.id, "Revue du module de paiement".into());
    engine.seed(
        &meta.id,
        vec![
            NewMsg::new(
                Kind::User,
                "Relis le module de paiement et dis-moi ce qui coince.",
            ),
            NewMsg::new(
                Kind::Agent,
                "Trois points : la logique et l'IO sont mêlées, les erreurs sont avalées, et les montants passent en flottants. Je commence par les montants ?",
            ),
        ],
    );
    engine.set_pick(
        &meta.id,
        Pick {
            connector: "claude-perso".into(),
            model: "claude-opus-5-5".into(),
            effort: Some("high".into()),
            speed: Some(FAST.into()),
        },
    );
    engine.inner.emit_connectors();
}
