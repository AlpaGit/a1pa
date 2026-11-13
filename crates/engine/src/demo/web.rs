//! The `web-search` scenario: a conversation on an Anthropic API key whose turn searched the web
//! with the provider's own tool (`ToolHost::web_search`), logged as its connector logs it: the
//! call, then the pages it read, one a line (`title url`). Its steps unfold into the searches
//! and the pages under each. Nothing is asked of a provider.

use alpaa_core::{Kind, Pick};
use alpaa_memory::NewMsg;

use crate::Engine;
use crate::config::{ConnectorConfig, ConnectorKind};

pub(super) fn web_search(engine: &Engine) {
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
    let meta = engine.create();
    engine.rename(&meta.id, "Nouveautés de Rust 1.95".into());
    let pages = [
        (
            "Announcing Rust 1.95.0",
            "https://blog.rust-lang.org/2026/10/30/Rust-1.95.0/",
        ),
        (
            "Rust 1.95.0 release notes",
            "https://doc.rust-lang.org/stable/releases.html",
        ),
        (
            "Let chains are stable",
            "https://github.com/rust-lang/rust/pull/132833",
        ),
        (
            "What's new in Rust 1.95",
            "https://www.infoq.com/news/2026/11/rust-195/",
        ),
        (
            "This Week in Rust 621",
            "https://this-week-in-rust.org/blog/2026/11/05/",
        ),
        (
            "r/rust: 1.95 is out",
            "https://www.reddit.com/r/rust/comments/1x95/",
        ),
        (
            "Rust 1.95 changes, explained",
            "https://lwn.net/Articles/1043210/",
        ),
    ];
    // The pages as the connector logs them, one a line.
    let read: String = pages
        .iter()
        .map(|(title, url)| format!("{url} {title}\n"))
        .collect();
    engine.seed(
        &meta.id,
        vec![
            NewMsg::new(Kind::User, "Qu'est-ce qui change dans Rust 1.95 ?"),
            NewMsg::new(Kind::Tool, r#"web_search {"query":"Rust 1.95 release notes"}"#),
            NewMsg::new(Kind::Echo, read.trim_end()),
            NewMsg::new(
                Kind::Tool,
                r#"web_search {"query":"rust 1.95 let chains stabilized"}"#,
            ),
            NewMsg::new(
                Kind::Echo,
                "https://doc.rust-lang.org/edition-guide/rust-2024/let-chains.html\nhttps://rust-lang.github.io/rfcs/2497-if-let-chains.html Let chains in if and while",
            ),
            // A search the provider stopped: said failed, with no page.
            NewMsg::new(Kind::Tool, r#"web_search {"query":"Vec::pop_if stable"}"#),
            NewMsg::new(Kind::Echo, "error: max_uses_exceeded"),
            NewMsg::new(
                Kind::Agent,
                "Rust 1.95 est sorti le 30 octobre. Les points qui comptent :\n\n- les chaînes `let` sont stables dans `if` et `while`, en édition 2024 ;\n- `cargo` lit les dépendances de travail plus vite ;\n- quelques API de `std` sont stabilisées, dont `Vec::pop_if`.\n\nSources : l'annonce sur le blog de Rust et les notes de version.",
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
