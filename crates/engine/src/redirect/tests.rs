use alpaa_connectors::{Offer, OfferedModel};
use alpaa_core::Pick;

use super::*;
use crate::config::{AgentModelSettings, AgentSettings, ConnectorConfig, ConnectorKind};
use crate::{ConnectorView, Link};

fn pick(connector: &str, model: &str, effort: Option<&str>) -> Pick {
    Pick {
        connector: connector.into(),
        model: model.into(),
        effort: effort.map(str::to_string),
        speed: None,
    }
}

fn claude(id: &str) -> ConnectorConfig {
    ConnectorConfig {
        id: id.into(),
        kind: ConnectorKind::AnthropicAccount,
        name: id.into(),
        key: None,
        base_url: None,
        config_dir: None,
        server: None,
        agent: None,
        cli: None,
        own_models: None,
    }
}

fn google(id: &str) -> ConnectorConfig {
    ConnectorConfig {
        id: id.into(),
        kind: ConnectorKind::GoogleAccount,
        name: id.into(),
        key: None,
        base_url: None,
        config_dir: None,
        server: None,
        agent: Some(AgentSettings {
            models: vec![
                AgentModelSettings {
                    id: "gemini-4-neon".into(),
                    name: Some("Gemini 4 Neon".into()),
                    efforts: vec!["low".into(), "medium".into(), "high".into(), "xhigh".into()],
                },
                AgentModelSettings {
                    id: "claude-opus-5-5".into(),
                    name: Some("Claude Opus 5.5".into()),
                    efforts: vec!["low".into(), "medium".into(), "high".into()],
                },
            ],
            ..Default::default()
        }),
        cli: None,
        own_models: None,
    }
}

fn rule(from: &str, connector: &str, model: &str) -> ModelRedirect {
    ModelRedirect {
        from: from.into(),
        connector: connector.into(),
        model: model.into(),
        effort: None,
        enabled: true,
        more: toml::Table::new(),
    }
}

fn claude_offer() -> Offer {
    Offer {
        models: vec![
            OfferedModel {
                id: "opus".into(),
                model: "claude-opus-5".into(),
                name: "Opus 5".into(),
                about: String::new(),
                efforts: vec![
                    "low".into(),
                    "medium".into(),
                    "high".into(),
                    "xhigh".into(),
                    "max".into(),
                ],
                default_effort: Some("high".into()),
                speeds: Vec::new(),
            },
            OfferedModel {
                id: "fable".into(),
                model: "claude-fable-5-1".into(),
                name: "Fable 5.1".into(),
                about: String::new(),
                efforts: vec!["low".into(), "medium".into(), "high".into(), "max".into()],
                default_effort: Some("high".into()),
                speeds: Vec::new(),
            },
            OfferedModel {
                id: "claude-opus-4-8".into(),
                model: "claude-opus-4-8".into(),
                name: "Opus 4.8".into(),
                about: String::new(),
                efforts: vec!["low".into(), "medium".into(), "high".into()],
                default_effort: Some("high".into()),
                speeds: Vec::new(),
            },
            OfferedModel {
                id: "sonnet".into(),
                model: "claude-sonnet-5".into(),
                name: "Sonnet 5".into(),
                about: String::new(),
                efforts: vec!["low".into(), "medium".into(), "high".into()],
                default_effort: Some("medium".into()),
                speeds: Vec::new(),
            },
        ],
        ..Offer::default()
    }
}

fn view(config: ConnectorConfig, offered: Vec<OfferedModel>) -> ConnectorView {
    ConnectorView {
        config,
        link: Link::Connected,
        usage: Default::default(),
        limited: None,
        limited_models: Default::default(),
        modes: Vec::new(),
        listing: None,
        cli: None,
        offered,
        commands: Vec::new(),
        in_folders: Vec::new(),
        images: false,
        apart: false,
        follows_cli: false,
        usage_place: 0,
    }
}

#[test]
fn family_rules_redirect_across_any_connector_and_version() {
    let connectors = [claude("claude"), claude("claude-2"), google("google-3")];
    let rules = [
        rule("opus", "google-3", "gemini-4-neon"),
        rule("fable", "google-3", "gemini-4-neon"),
    ];
    let offer = claude_offer();
    let offer_of = |id: &str| id.starts_with("claude").then_some(&offer);

    for req in [
        pick("claude", "opus", Some("high")),
        pick("claude-2", "opus[1m]", Some("high")),
        pick("claude-2", "claude-opus-5", Some("high")),
        pick("claude", "claude-opus-4-8", Some("high")),
        pick("google-3", "claude-opus-5-5", Some("high")),
        pick("claude", "fable", Some("high")),
        pick("claude-2", "claude-fable-5-1", Some("high")),
    ] {
        let got = resolve(&rules, &connectors, offer_of, &req);
        assert_eq!(
            got,
            Some(pick("google-3", "gemini-4-neon", Some("high"))),
            "request {req:?} should redirect"
        );
    }

    // Non-matching model stays untouched.
    assert_eq!(
        resolve(
            &rules,
            &connectors,
            offer_of,
            &pick("claude", "sonnet", Some("high"))
        ),
        None
    );
}

#[test]
fn exact_rule_matches_resolved_alias_and_beats_family_rule() {
    let connectors = [claude("claude"), google("google-2"), google("google-3")];
    let rules = [
        rule("opus", "google-3", "gemini-4-neon"),
        rule("claude-opus-5", "google-2", "gemini-4-neon"),
    ];
    let offer = claude_offer();
    let offer_of = |id: &str| (id == "claude").then_some(&offer);

    // `opus` on `claude` resolves to `claude-opus-5`, so the exact rule wins over the family rule.
    assert_eq!(
        resolve(&rules, &connectors, offer_of, &pick("claude", "opus", None)),
        Some(pick("google-2", "gemini-4-neon", None))
    );
    // `claude-opus-4-8` does not match `claude-opus-5`, so it falls through to the `opus` family rule.
    assert_eq!(
        resolve(
            &rules,
            &connectors,
            offer_of,
            &pick("claude", "claude-opus-4-8", None)
        ),
        Some(pick("google-3", "gemini-4-neon", None))
    );
}

#[test]
fn self_target_is_noop_and_prevents_loops() {
    let connectors = [claude("claude"), claude("claude-2")];
    let rules = [rule("opus", "claude-2", "opus")];
    let offer = claude_offer();
    let offer_of = |_: &str| Some(&offer);

    // Coming from another account redirects to claude-2.
    assert_eq!(
        resolve(&rules, &connectors, offer_of, &pick("claude", "opus", None)),
        Some(pick("claude-2", "opus", None))
    );
    // Already on claude-2 with opus (or its resolved id claude-opus-5) is a no-op.
    assert_eq!(
        resolve(
            &rules,
            &connectors,
            offer_of,
            &pick("claude-2", "opus", None)
        ),
        None
    );
    assert_eq!(
        resolve(
            &rules,
            &connectors,
            offer_of,
            &pick("claude-2", "claude-opus-5", None)
        ),
        None
    );
}

#[test]
fn effort_override_and_filtering_work() {
    let connectors = [claude("claude"), google("google-3")];
    let offer = claude_offer();
    let offer_of = |id: &str| (id == "claude").then_some(&offer);

    // Without fixed effort, unsupported `max` is filtered out on gemini-4-neon.
    let keep = [rule("opus", "google-3", "gemini-4-neon")];
    assert_eq!(
        resolve(
            &keep,
            &connectors,
            offer_of,
            &pick("claude", "opus", Some("max"))
        ),
        Some(pick("google-3", "gemini-4-neon", None))
    );

    // With fixed effort `xhigh`, target always gets `xhigh`.
    let mut fixed = rule("opus", "google-3", "gemini-4-neon");
    fixed.effort = Some("xhigh".into());
    assert_eq!(
        resolve(
            &[fixed],
            &connectors,
            offer_of,
            &pick("claude", "opus", Some("low"))
        ),
        Some(pick("google-3", "gemini-4-neon", Some("xhigh")))
    );
}

#[test]
fn disabled_or_missing_target_rules_are_ignored() {
    let connectors = [claude("claude"), google("google-3")];
    let mut paused = rule("opus", "google-3", "gemini-4-neon");
    paused.enabled = false;
    let missing = rule("fable", "gone", "gemini-4-neon");
    let rules = [paused, missing];
    let no_offer = |_: &str| None;

    assert_eq!(
        resolve(&rules, &connectors, no_offer, &pick("claude", "opus", None)),
        None
    );
    assert_eq!(
        resolve(
            &rules,
            &connectors,
            no_offer,
            &pick("claude", "fable", None)
        ),
        None
    );
}

#[test]
fn redirect_changes_add_dedup_toggle_remove_and_restore() {
    let mut cfg = Config::default();
    RedirectChange::Add(rule("opus", "google-3", "gemini-4-neon")).apply(&mut cfg);
    RedirectChange::Add(rule("fable", "google-3", "gemini-4-neon")).apply(&mut cfg);
    // Adding `OPUS` updates the existing `opus` rule instead of duplicating it.
    RedirectChange::Add(rule("OPUS", "google-2", "gemini-4-carbon")).apply(&mut cfg);
    assert_eq!(cfg.redirects.len(), 2);
    assert_eq!(cfg.redirects[0].connector, "google-2");
    assert_eq!(cfg.redirects[0].model, "gemini-4-carbon");

    RedirectChange::SetEnabled {
        from: "fable".into(),
        enabled: false,
    }
    .apply(&mut cfg);
    assert!(!cfg.redirects[1].enabled);

    // Updating effort by key preserves `enabled = false` even if another rule shifted indices.
    RedirectChange::Update {
        key: "fable".into(),
        from: None,
        target: None,
        effort: Some(Some("high".into())),
    }
    .apply(&mut cfg);
    assert!(!cfg.redirects[1].enabled);
    assert_eq!(cfg.redirects[1].effort.as_deref(), Some("high"));

    let saved = cfg.redirects[0].clone();
    RedirectChange::Remove {
        from: "opus".into(),
    }
    .apply(&mut cfg);
    assert_eq!(cfg.redirects.len(), 1);
    assert_eq!(cfg.redirects[0].from, "fable");

    RedirectChange::Restore {
        index: 0,
        rule: saved.clone(),
    }
    .apply(&mut cfg);
    assert_eq!(cfg.redirects.len(), 2);
    assert_eq!(cfg.redirects[0], saved);
}

#[test]
fn gemini_sub_ranges_and_broad_gemini_match() {
    let connectors = [google("google-1"), google("google-3"), claude("claude")];
    let rules = [
        rule("gemini", "claude", "claude-sonnet-5"),
        rule("neon", "google-3", "gemini-4-neon"),
        rule("flash", "claude", "claude-haiku-5-5"),
    ];
    let no_offer = |_: &str| None;

    // Specific sub-range `neon` beats broad `gemini`.
    assert_eq!(
        resolve(
            &rules,
            &connectors,
            no_offer,
            &pick("google-1", "gemini-4-neon", None)
        ),
        Some(pick("google-3", "gemini-4-neon", None))
    );
    // `flash` matches both Flash and Flash-Lite variants.
    assert_eq!(
        resolve(
            &rules,
            &connectors,
            no_offer,
            &pick("google-1", "gemini-3.8-flash", None)
        ),
        Some(pick("claude", "claude-haiku-5-5", None))
    );
    assert_eq!(
        resolve(
            &rules,
            &connectors,
            no_offer,
            &pick("google-1", "gemini-3.5-flash-lite", None)
        ),
        Some(pick("claude", "claude-haiku-5-5", None))
    );
    // Broad `gemini` still catches other Gemini sub-ranges (`hydrogen`).
    assert_eq!(
        resolve(
            &rules,
            &connectors,
            no_offer,
            &pick("google-1", "gemini-4-hydrogen", None)
        ),
        Some(pick("claude", "claude-sonnet-5", None))
    );
}

#[test]
fn noop_guard_respects_context_suffix_unsupported_effort_and_alias_suffix() {
    let connectors = [claude("claude"), claude("claude-2"), google("google-3")];
    let offer = claude_offer();
    let offer_of = |id: &str| id.starts_with("claude").then_some(&offer);

    // Redirecting `opus` to `claude-2 / opus[1m]` must NOT be a no-op when on `claude-2 / opus`,
    // and MUST be a no-op once on `claude-2 / opus[1m]`.
    let ctx_rule = [rule("opus", "claude-2", "opus[1m]")];
    assert_eq!(
        resolve(
            &ctx_rule,
            &connectors,
            offer_of,
            &pick("claude-2", "opus", None)
        ),
        Some(pick("claude-2", "opus[1m]", None))
    );
    assert_eq!(
        resolve(
            &ctx_rule,
            &connectors,
            offer_of,
            &pick("claude-2", "opus[1m]", None)
        ),
        None
    );

    // Unsupported fixed effort (`max` on gemini-4-neon) keeps the user's effort and stays a no-op
    // when already on the target connector and model.
    let mut bad_eff = rule("neon", "google-3", "gemini-4-neon");
    bad_eff.effort = Some("max".into());
    assert_eq!(
        resolve(
            &[bad_eff],
            &connectors,
            offer_of,
            &pick("google-3", "gemini-4-neon", Some("high"))
        ),
        None
    );

    // `opus[1m]` resolves through the bare `opus` offer alias to `claude-opus-5`, matching an
    // exact rule for `claude-opus-5` ahead of the family rule `opus`.
    let rules = [
        rule("opus", "google-3", "gemini-4-neon"),
        rule("claude-opus-5", "claude-2", "opus"),
    ];
    assert_eq!(
        resolve(
            &rules,
            &connectors,
            offer_of,
            &pick("claude", "opus[1m]", None)
        ),
        Some(pick("claude-2", "opus", None))
    );
}

#[test]
fn lenient_deduplicates_hand_edited_redirect_keys() {
    let raw = r#"
[[redirect]]
from = "opus"
connector = "google-3"
model = "gemini-4-neon"

[[redirect]]
from = "OPUS"
connector = "google-2"
model = "gemini-4-carbon"
"#;
    let cfg = Config::parse(raw).unwrap();
    assert_eq!(cfg.redirects.len(), 1);
    assert_eq!(cfg.redirects[0].connector, "google-3");
}

#[test]
fn sources_lists_families_first_then_deduplicated_models() {
    let offer = claude_offer();
    let views = [
        view(claude("claude"), offer.models.clone()),
        view(claude("claude-2"), offer.models),
        view(google("google-3"), Vec::new()),
    ];
    let opts = sources(&views, "Demo");
    let families: Vec<&str> = opts
        .iter()
        .filter(|o| o.family)
        .map(|o| o.id.as_str())
        .collect();
    let models: Vec<&str> = opts
        .iter()
        .filter(|o| !o.family)
        .map(|o| o.id.as_str())
        .collect();
    assert!(families.contains(&"opus"), "{families:?}");
    assert!(families.contains(&"fable"), "{families:?}");
    assert!(families.contains(&"sonnet"), "{families:?}");
    // Bare alias `opus` is not duplicated under concrete models, while specific ids stay once.
    assert!(!models.contains(&"opus"));
    assert_eq!(
        models.iter().filter(|m| **m == "claude-opus-4-8").count(),
        1
    );
    assert!(models.contains(&"gemini-4-neon"));
    assert!(models.contains(&"claude-opus-5-5"));
}

#[test]
fn both_languages_say_the_same() {
    let holes = |s: &str| {
        let mut v: Vec<String> = s
            .split('{')
            .skip(1)
            .filter_map(|p| p.split_once('}').map(|(h, _)| h.to_string()))
            .collect();
        v.sort();
        v
    };
    for (name, fr, en) in said::ALL {
        assert!(!fr.is_empty() && !en.is_empty(), "{name}");
        assert_eq!(holes(fr), holes(en), "{name}");
    }
}
