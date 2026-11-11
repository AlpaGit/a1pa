//! The `profiles` scenario: a Kiro agent as it told its models and its profiles (its own agents,
//! each with what it says of it), and a conversation on it in the Spec profile: the model's panel,
//! the profile's list and the palette can be seen without the agent. Put straight into the
//! settings: nothing is started or called.

use alpaa_core::{Kind, Pick};
use alpaa_memory::NewMsg;

use crate::Engine;
use crate::config::{
    AgentModelSettings, AgentProfileSettings, AgentSettings, ConnectorConfig, ConnectorKind,
};

pub(super) fn profiles(engine: &Engine) {
    // Owned strings: the settings keep them (a demo, once at start).
    let profile = |id: &str, name: &str, about: Option<&str>| AgentProfileSettings {
        id: id.into(),
        name: Some(name.into()),
        about: about.map(str::to_string),
    };
    let model = |id: &str, name: &str| AgentModelSettings {
        id: id.into(),
        name: Some(name.into()),
        efforts: vec!["low".into(), "medium".into(), "high".into()],
    };
    let kiro = ConnectorConfig {
        id: "kiro".into(),
        kind: ConnectorKind::Agent,
        name: "Kiro".into(),
        key: None,
        base_url: None,
        config_dir: None,
        server: None,
        agent: Some(AgentSettings {
            preset: Some("kiro".into()),
            // A program no machine has: a scenario never starts the user's agent.
            command: "a1pa-demo-kiro".into(),
            args: vec!["acp".into()],
            models: vec![
                model("auto", "Auto"),
                model("claude-sonnet-5-5", "Claude Sonnet 5.5"),
            ],
            images: Some(true),
            profiles: vec![
                profile(
                    "kiro_default",
                    "Default",
                    Some("General-purpose agent for everyday coding tasks."),
                ),
                profile(
                    "kiro_spec",
                    "Spec",
                    Some("Turns an idea into requirements, a design and tasks before any code."),
                ),
                profile(
                    "kiro_planner",
                    "Plan",
                    Some("Explores the codebase and plans, without changing a file."),
                ),
                profile("reviewer", "reviewer", None),
            ],
            profile: Some("kiro_default".into()),
            ..Default::default()
        }),
        cli: None,
        own_models: None,
    };
    engine.set_config(|c| {
        c.connectors.push(kiro);
        c.default_pick = Some(Pick {
            connector: "kiro".into(),
            model: "auto".into(),
            effort: None,
            speed: None,
        });
    });
    let meta = engine.create();
    engine.rename(&meta.id, "Spécification du module d'export".into());
    engine.seed(
        &meta.id,
        vec![
            NewMsg::new(
                Kind::User,
                "Écris la spécification de l'export CSV des factures.",
            ),
            NewMsg::new(
                Kind::Agent,
                "Voici les exigences, puis la conception et les tâches, avant tout code.",
            ),
        ],
    );
    engine.set_profile(&meta.id, Some("kiro_spec".into()));
}
