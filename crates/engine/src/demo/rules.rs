//! The `tool-rules` scenario: a conversation in a project whose `AGENTS.md` lacks two rules that
//! Claude Code's memory of the folder keeps (`tool_rules`), as judged already (nothing is asked of
//! a model): the palettes and the folder's menu offer to add them.

use alpaa_core::{Kind, Pick};
use alpaa_memory::NewMsg;

use crate::Engine;
use crate::config::{ConnectorConfig, ConnectorKind};

pub(super) fn tool_rules(engine: &Engine) {
    // The scenario's own folders, in its throwaway data: nothing of the user's is read.
    let base = engine.inner.paths.data.join("demo-rules");
    let (folder, claude) = (base.join("site"), base.join("claude"));
    let memory = claude
        .join("projects")
        .join(crate::tool_rules::claude_project(&folder))
        .join("memory");
    let shared = "# Site\n\nRéponds en français.\n";
    let wrote = std::fs::create_dir_all(&memory)
        .and_then(|()| std::fs::create_dir_all(&folder))
        .and_then(|()| std::fs::write(folder.join(crate::tool_rules::SHARED), shared))
        .and_then(|()| {
            std::fs::write(
                memory.join("pnpm.md"),
                "---\nname: pnpm\ndescription: Toujours pnpm, jamais npm\ntype: feedback\n---\nInstalle et lance tout avec pnpm, jamais npm.\n",
            )
        })
        .and_then(|()| {
            std::fs::write(
                memory.join("captures.md"),
                "---\nname: captures\ndescription: Une capture avant chaque livraison\ntype: feedback\n---\nPrends une capture de chaque page touchée avant de livrer.\n",
            )
        });
    if let Err(e) = wrote {
        tracing::warn!("scenario tool-rules: {e}");
        return;
    }
    engine.add_connector(ConnectorConfig {
        id: "claude".into(),
        kind: ConnectorKind::AnthropicAccount,
        name: "Claude perso".into(),
        key: None,
        base_url: None,
        config_dir: Some(claude.clone()),
        server: None,
        agent: None,
        cli: None,
        own_models: None,
    });
    // Copied: the conversation keeps its folder.
    let meta = engine.create_in(vec![folder.clone()]);
    engine.rename(&meta.id, "Site vitrine".into());
    engine.seed(
        &meta.id,
        vec![
            NewMsg::new(Kind::User, "Ajoute une page Contact au site."),
            NewMsg::new(
                Kind::Agent,
                "C'est fait : la page Contact est en place, avec son formulaire.",
            ),
        ],
    );
    engine.set_pick(
        &meta.id,
        Pick {
            connector: "claude".into(),
            model: "opus".into(),
            effort: None,
            speed: None,
        },
    );
    // Judged already, both missing: what a light model would have said.
    let held = crate::tool_rules::found(&folder, &[claude], Some(shared));
    let judged: Vec<_> = held.iter().map(|r| (r.clone(), true)).collect();
    engine
        .inner
        .tool_rules
        .verdicts
        .keep(&folder, shared, &held, &judged);
}
