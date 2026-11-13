//! The palette's settings entries (`palette::settings`): each setting found, by its words.

use super::*;
use alpaa_engine::search::fold;
use alpaa_engine::setting_list::ALL;

/// A model hidden, and a key that makes images: each setting has its section.
fn with_key() -> Config {
    Config {
        hidden_models: vec!["k/m".into()],
        connectors: vec![alpaa_engine::config::ConnectorConfig {
            id: "k".into(),
            kind: alpaa_engine::config::ConnectorKind::OpenaiApi,
            name: "Clé".into(),
            key: Some("sk".into()),
            base_url: None,
            config_dir: None,
            server: None,
            agent: None,
            cli: None,
            own_models: None,
        }],
        ..Config::default()
    }
}

#[test]
fn every_setting_the_window_shows_has_its_entry() {
    let cfg = with_key();
    let entries = setting_entries(&cfg);
    for about in ALL.iter().filter(|a| a.window) {
        assert!(
            entries
                .iter()
                .any(|e| setting_of(&e.does) == Some(about.setting)),
            "{:?} has no entry",
            about.setting
        );
    }
    // Without models hidden, nor a connector, there is no card to open.
    let bare = setting_entries(&Config::default());
    for setting in [
        Setting::HiddenModels,
        Setting::ImageModel,
        Setting::CommitModel,
        Setting::GoalJudge,
        Setting::ReviewModel,
    ] {
        assert!(!bare.iter().any(|e| setting_of(&e.does) == Some(setting)));
    }
}

#[test]
fn a_setting_is_found_by_its_words_in_either_language() {
    let entries = setting_entries(&with_key());
    let found = |typed: &str| {
        let words: Vec<String> = typed.split_whitespace().map(fold).collect();
        entries
            .iter()
            .filter(|e| words.iter().all(|w| e.key.contains(w.as_str())))
            .filter_map(|e| setting_of(&e.does))
            .collect::<Vec<_>>()
    };
    assert!(found("dark").contains(&Setting::Theme));
    assert!(found("Thème sombre").contains(&Setting::Theme));
    assert!(found("bascule").contains(&Setting::AutoSwitch));
    assert!(found("automatic switch").contains(&Setting::AutoSwitch));
    assert!(found("règles").contains(&Setting::Rules));
    assert!(found("full access").contains(&Setting::DefaultMode));
}

/// Found by a value in either language, that value comes first: Enter sets what was typed.
#[test]
fn the_value_typed_comes_first() {
    let entries = setting_entries(&Config::default());
    let first = |typed: &str| {
        let words: Vec<String> = typed.split_whitespace().map(fold).collect();
        let mut shown: Vec<&Entry> = entries
            .iter()
            .filter(|e| words.iter().all(|w| e.key.contains(w.as_str())))
            .collect();
        shown.sort_by_key(|e| !words.iter().all(|w| e.strong.contains(w.as_str())));
        shown.first().map(|e| match &e.does {
            Does::Theme(m) => format!("{m:?}"),
            Does::Language(l) => format!("{l:?}"),
            Does::Change(c) => format!("{c:?}"),
            _ => String::new(),
        })
    };
    assert_eq!(first("light").as_deref(), Some("Light"));
    assert_eq!(first("clair").as_deref(), Some("Light"));
    assert!(
        first("personnalisé")
            .as_deref()
            .is_some_and(|m| m.starts_with("Custom")),
        "a theme of one's own, from its first colors"
    );
    assert_eq!(first("english").as_deref(), Some("English"));
    assert_eq!(first("full access").as_deref(), Some("DefaultMode(Full)"));
    assert_eq!(first("jamais").as_deref(), Some("PutAway(0)"));
}
