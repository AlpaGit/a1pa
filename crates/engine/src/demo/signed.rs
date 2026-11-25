//! Accounts as their cards say who they are signed in as (docs/CONNECTORS.md §1.2 and §3), for
//! the screenshots of the settings: a Claude account that follows Claude Code's sign-in on this
//! computer (its folder is the CLI's own), and three ChatGPT accounts signed in as one, the first
//! moved there by a sign-in made behind it an hour ago and signing in again apart now. Their
//! state is the pretended machine's (`A1PA_CLIS=claude:in,codex:in` shows them signed in);
//! nothing is started or called.

use crate::Engine;
use crate::config::{ConnectorConfig, ConnectorKind};
use crate::usage::Was;

pub(super) fn signed_in(engine: &Engine) {
    let claude = ConnectorKind::AnthropicAccount;
    let chatgpt = ConnectorKind::ChatgptAccount;
    for (id, kind, name) in [
        ("claude", claude, "Compte Claude"),
        ("chatgpt", chatgpt, "Compte ChatGPT"),
        ("chatgpt-2", chatgpt, "Compte ChatGPT 2"),
        ("chatgpt-3", chatgpt, "Compte ChatGPT 3"),
    ] {
        // Owned strings: the settings keep them (a demo, once at start).
        engine.add_connector(ConnectorConfig {
            id: id.into(),
            kind,
            name: name.into(),
            key: None,
            base_url: None,
            // The first Claude account as a1pa gave it before each had its own: the CLI's.
            config_dir: (kind == claude)
                .then(|| crate::connect::default_account_dir(claude, &engine.inner.paths))
                .flatten(),
            server: None,
            agent: None,
            cli: None,
            own_models: None,
        });
    }
    let now = crate::limits::now_ms();
    let mut usage = engine.inner.usage.lock();
    for (id, who, plan, used) in [
        ("claude", "moi@exemple.fr", "max", 0.42),
        ("chatgpt", "travail@exemple.fr", "plus", 0.12),
        ("chatgpt-2", "travail@exemple.fr", "plus", 0.12),
        ("chatgpt-3", "travail@exemple.fr", "plus", 0.12),
    ] {
        usage.offer(
            id,
            alpaa_connectors::Offer {
                identity: Some(who.into()),
                ..Default::default()
            },
        );
        usage.window_read(id, "five_hour", used, Some(7_200));
        usage.plan(id, plan.into());
    }
    if let Some(u) = usage.by.get_mut("chatgpt") {
        // Owned: the book keeps who it was.
        u.was = Some(Was("perso@exemple.fr".into(), now - 3_600_000));
    }
    drop(usage);
    // Its login apart under way for as long as the scenario runs: nothing ends it, no CLI
    // starts.
    engine.inner.aparts.pretend_under_way("chatgpt");
}
