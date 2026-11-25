#[test]
fn model_names_read_as_people_say_them() {
    assert_eq!(super::model_label("claude-opus-5-5", "Demo"), "Opus 5.5");
    assert_eq!(super::model_label("opus", "Demo"), "Opus");
    assert_eq!(super::model_label("gpt-6.1-sol", "Demo"), "GPT-6.1 Sol");
    assert_eq!(
        super::model_label("gpt-5.6-terra", "Demo"),
        "GPT-5.6 Terra",
        "a model of a known family no catalog lists yet"
    );
    assert_eq!(super::model_label("demo", "Démo"), "Démo");
    assert_eq!(
        super::model_label("claude-haiku-4-5-20251001", "Demo"),
        "Haiku 4.5"
    );
    assert_eq!(
        super::model_label("claude-sonnet-4-20250514", "Demo"),
        "Sonnet 4"
    );
    assert_eq!(super::model_label("sonnet[1m]", "Demo"), "Sonnet 1M");
    assert_eq!(
        super::model_label("claude-opus-4-6[1m]", "Demo"),
        "Opus 4.6 1M"
    );
    assert_eq!(
        super::model_label("qwen3-30b-a3b", "Demo"),
        "qwen3-30b-a3b",
        "a server's model keeps the name its owner knows"
    );
    crate::lang::set(crate::lang::Lang::En);
    assert_eq!(super::model_label("demo-limit", "Demo"), "Demo (limit)");
    assert_eq!(super::model_label("demo-refuse", "Demo"), "Demo (refusal)");
}

use super::*;
use ConnectorKind::*;

/// A connector of a kind, as the settings hold it.
pub(crate) fn of(kind: ConnectorKind) -> ConnectorConfig {
    ConnectorConfig {
        id: format!("{kind:?}"),
        kind,
        name: String::new(),
        key: None,
        base_url: None,
        config_dir: None,
        server: None,
        agent: None,
        cli: None,
        own_models: None,
    }
}

/// A server whose settings list these models, each taking these efforts.
fn server(models: &[(&str, &[&str])]) -> ConnectorConfig {
    let models = models
        .iter()
        .map(|(id, efforts)| crate::config::ServerModelSettings {
            id: id.to_string(),
            efforts: efforts.iter().map(|e| e.to_string()).collect(),
            ..Default::default()
        })
        .collect();
    ConnectorConfig {
        server: Some(crate::config::ServerSettings {
            models,
            ..Default::default()
        }),
        ..of(Server)
    }
}

#[test]
fn a_model_maps_by_family_and_range() {
    let eq = |from, model, to| {
        let (from, to) = (of(from), of(to));
        equivalent(Offering::settings(&from), model, Offering::settings(&to)).map(str::to_string)
    };
    assert_eq!(
        eq(AnthropicAccount, "opus", AnthropicApi).as_deref(),
        Some("claude-opus-5-5")
    );
    assert_eq!(
        eq(AnthropicApi, "claude-haiku-5-5", AnthropicAccount).as_deref(),
        Some("haiku")
    );
    assert_eq!(
        eq(OpenaiApi, "gpt-6.1-sol", ChatgptAccount).as_deref(),
        Some("gpt-6.1-sol")
    );
    // Terra is on a key only once its list names it; nothing close across families either.
    assert_eq!(eq(ChatgptAccount, "gpt-6.1-terra", OpenaiApi), None);
    assert_eq!(eq(AnthropicApi, "claude-opus-5-5", OpenaiApi), None);
    assert_eq!(eq(AnthropicApi, "", AnthropicAccount), None);
}

#[test]
fn a_servers_models_are_its_own() {
    let s = server(&[("claude-opus-5-5", &[]), ("qwen3", &["low", "high"])]);
    assert_eq!(models(&s), ["claude-opus-5-5", "qwen3"]);
    assert_eq!(default_model(&s), "claude-opus-5-5");
    let o = Offering::settings(&s);
    assert_eq!(o.light_model(), None, "its models declare no tier");
    // The same id maps; a range does not reach into a server, nor out of it.
    let (key, account, api) = (of(AnthropicApi), of(AnthropicAccount), of(OpenaiApi));
    let settings = Offering::settings;
    assert_eq!(
        equivalent(settings(&key), "claude-opus-5-5", o),
        Some("claude-opus-5-5")
    );
    assert_eq!(equivalent(settings(&account), "opus", o), None);
    assert_eq!(equivalent(o, "qwen3", settings(&api)), None);
    assert_eq!(efforts(&s, "qwen3"), ["low", "high"]);
    assert!(takes_effort(&s, "qwen3", "high") && !takes_effort(&s, "qwen3", "max"));
    assert!(takes_efforts(&s, "qwen3") && !takes_efforts(&s, "claude-opus-5-5"));
    assert!(!takes_speed(&s, "qwen3", "fast"));
}

#[test]
fn the_demo_answers_only_on_a_demo_run() {
    let paths = Paths::in_dir(std::path::Path::new("unused"));
    let build = crate::Build {
        paths: &paths,
        long_cache: false,
    };
    assert!(
        factory(false)(&demo::connector(), &build).is_none(),
        "a demo connector left in the user's settings never answers"
    );
    assert!(factory(true)(&demo::connector(), &build).is_some());
}

#[test]
fn efforts_and_speeds_only_where_they_apply() {
    assert!(takes_effort(&of(AnthropicApi), "claude-opus-5-5", "high"));
    assert!(!takes_effort(&of(AnthropicApi), "claude-opus-5-5", "turbo"));
    assert!(takes_effort(&of(Demo), demo::MODEL, "high"));
    assert!(!takes_effort(&of(Demo), "no-such-model", "high"));
    assert!(takes_speed(&of(AnthropicApi), "claude-opus-5-5", "fast"));
    assert!(!takes_speed(&of(AnthropicApi), "claude-sonnet-5-5", "fast"));
    assert!(takes_speed(&of(AnthropicAccount), "opus", "fast"));
    assert!(!takes_speed(&of(AnthropicAccount), "opus", "ultrafast"));
    assert!(takes_speed(&of(OpenaiApi), "gpt-6.1-sol", "ultrafast"));
    assert!(!takes_speed(
        &of(ChatgptAccount),
        "gpt-6.1-sol",
        "ultrafast"
    ));
    assert_eq!(default_model(&of(OpenaiApi)), "gpt-6.1-sol");
}

/// Each kind of connector has one light model, the cheap end of its catalog.
#[test]
fn every_connector_has_a_light_model() {
    let light_model = |kind| {
        Offering::settings(&of(kind))
            .light_model()
            .map(str::to_string)
    };
    assert_eq!(light_model(AnthropicAccount).as_deref(), Some("haiku"));
    assert_eq!(
        light_model(AnthropicApi).as_deref(),
        Some("claude-haiku-5-5")
    );
    assert_eq!(light_model(ChatgptAccount).as_deref(), Some("gpt-6-luna"));
    assert_eq!(light_model(OpenaiApi).as_deref(), Some("gpt-6-luna"));
    assert_eq!(light_model(Demo).as_deref(), Some(demo::MODEL));
    // An OpenAI key has a middle model only once its list names Terra: before, titles and commit
    // messages fall to the light one, and the picker does not show Terra.
    let key = of(OpenaiApi);
    assert_eq!(Offering::settings(&key).middle_model(), None);
    assert!(!models(&key).contains(&"gpt-6.1-terra"));
    let list: Vec<alpaa_connectors::ListedModel> = ["gpt-6.1-terra", "gpt-6.1-sol", "gpt-6-luna"]
        .iter()
        .map(|id| alpaa_connectors::ListedModel {
            id: (*id).into(),
            ..Default::default()
        })
        .collect();
    let offer = alpaa_connectors::Offer {
        identity: None,
        models: crate::key_models::offered(alpaa_connectors::OPENAI, &list),
        commands: Vec::new(),
    };
    let read = Offering::with_offer(&key, Some(&offer));
    assert_eq!(
        read.models(),
        ["gpt-6.1-sol", "gpt-6.1-terra", "gpt-6-luna"]
    );
    assert_eq!(read.middle_model(), Some("gpt-6.1-terra"));
    let codex = of(ChatgptAccount);
    assert_eq!(
        equivalent(Offering::settings(&codex), "gpt-6.1-terra", read),
        Some("gpt-6.1-terra")
    );
    // The light one is the cheapest where prices are known.
    let on = alpaa_connectors::Day::ymd(2026, 11, 21);
    for kind in [AnthropicApi, OpenaiApi] {
        let light = alpaa_connectors::rate(&light_model(kind).unwrap(), on).unwrap();
        for m in models(&of(kind)) {
            if let Some(r) = alpaa_connectors::rate(m, on) {
                assert!(light.output <= r.output, "{m}");
            }
        }
    }
}

/// An account added after another provider's joins its own provider's, and one changed (renamed)
/// keeps its place: the interfaces list them as the settings hold them.
#[tokio::test]
async fn an_account_added_or_changed_stands_among_its_providers() {
    let dir = tempfile::tempdir().unwrap();
    let (engine, _rx) = crate::Engine::start_on(
        tokio::runtime::Handle::current(),
        crate::Options {
            paths: Paths::in_dir(dir.path()),
            factory: std::sync::Arc::new(|_, _| None),
            pricer: std::sync::Arc::new(|_, _| 0),
            features: Default::default(),
        },
    );
    for (id, name, kind) in [
        ("perso", "Perso", AnthropicAccount),
        ("chatgpt", "ChatGPT", ChatgptAccount),
        ("work", "Work", AnthropicAccount),
        ("perso", "Home", AnthropicAccount),
    ] {
        engine.add_connector(ConnectorConfig {
            id: id.into(),
            name: name.into(),
            ..of(kind)
        });
    }
    let names: Vec<String> = engine
        .connectors()
        .into_iter()
        .map(|v| v.config.name)
        .collect();
    assert_eq!(names, ["Home", "Work", "ChatGPT"]);
    engine.shutdown();
}

/// An account whose CLI is not on this machine says so once checked, never "connecting" for
/// good; the other account, signed in, is connected.
#[tokio::test]
async fn an_account_whose_cli_is_missing_is_said_not_installed() {
    let dir = tempfile::tempdir().unwrap();
    let (engine, mut rx) = crate::Engine::start_on(
        tokio::runtime::Handle::current(),
        crate::Options {
            paths: Paths::in_dir(dir.path()),
            factory: std::sync::Arc::new(|_, _| None),
            pricer: std::sync::Arc::new(|_, _| 0),
            features: Default::default(),
        },
    );
    engine.pretend(crate::demo::machine::Machine::parse(
        "claude:missing, codex:in",
    ));
    let claude = ConnectorConfig {
        id: "claude".into(),
        ..of(AnthropicAccount)
    };
    let codex = ConnectorConfig {
        id: "codex".into(),
        ..of(ChatgptAccount)
    };
    engine.add_connector(claude);
    engine.add_connector(codex);
    engine.check_accounts();
    let links = |views: &[crate::ConnectorView]| -> Vec<(String, Link)> {
        views
            .iter()
            .map(|v| (v.config.id.clone(), v.link))
            .collect()
    };
    let want = vec![
        ("claude".to_string(), Link::Missing),
        ("codex".to_string(), Link::Connected),
    ];
    let mut last = Vec::new();
    let seen = tokio::time::timeout(std::time::Duration::from_secs(20), async {
        while let Some(ev) = rx.recv().await {
            if let crate::EngineEvent::Connectors(views) = ev {
                last = links(&views);
                if last == want {
                    return true;
                }
            }
        }
        false
    })
    .await;
    assert_eq!(seen, Ok(true), "{last:?}");
    engine.shutdown();
}

/// Two ChatGPT accounts, or two Claude accounts, reach each other's sessions (a session goes on
/// in either); a Claude account and a ChatGPT one do not, nor two keys.
#[test]
fn two_accounts_of_one_cli_share_their_sessions() {
    let with = |id: &str, kind| ConnectorConfig {
        id: id.into(),
        ..of(kind)
    };
    let config = crate::config::Config {
        connectors: vec![
            with("a", ConnectorKind::ChatgptAccount),
            with("b", ConnectorKind::ChatgptAccount),
            with("c", ConnectorKind::AnthropicAccount),
            with("d", ConnectorKind::AnthropicAccount),
            with("k", ConnectorKind::AnthropicApi),
            with("l", ConnectorKind::AnthropicApi),
        ],
        ..Default::default()
    };
    assert!(super::share_sessions(&config, "a", "b"));
    assert!(super::share_sessions(&config, "c", "d"));
    assert!(super::share_sessions(&config, "k", "k"));
    assert!(!super::share_sessions(&config, "a", "c"));
    assert!(!super::share_sessions(&config, "k", "l"));
}

/// What a key's provider listed decides, once read: the default, light and middle models are
/// models it still lists (a newer one of the tier's range in place of one gone, none when the
/// range is gone too), and a model maps to the same one on another key that lists it, else to
/// the same range there.
#[test]
fn a_keys_read_list_decides_its_models() {
    let key = of(AnthropicApi);
    let listed = |ids: &[&str]| -> alpaa_connectors::Offer {
        let list: Vec<alpaa_connectors::ListedModel> = ids
            .iter()
            .map(|id| alpaa_connectors::ListedModel {
                id: (*id).into(),
                ..Default::default()
            })
            .collect();
        alpaa_connectors::Offer {
            identity: None,
            models: crate::key_models::offered(alpaa_connectors::ANTHROPIC, &list),
            commands: Vec::new(),
        }
    };
    let six = listed(&["claude-opus-6", "claude-opus-5-5", "claude-sonnet-5-5"]);
    let o = Offering::with_offer(&key, Some(&six));
    assert_eq!(o.default_model(), Some("claude-opus-5-5"));
    assert_eq!(
        o.light_model(),
        None,
        "Haiku 5.5 no longer listed, nor any Haiku"
    );
    assert_eq!(o.middle_model(), Some("claude-sonnet-5-5"));
    assert!(o.offers("claude-opus-6") && !o.offers("claude-haiku-5-5"));
    let newer = listed(&["claude-haiku-6", "claude-opus-5-5"]);
    assert_eq!(
        Offering::with_offer(&key, Some(&newer)).light_model(),
        Some("claude-haiku-6"),
        "the newer one of its range"
    );
    // Between two keys: Opus 6 stays Opus 6 where it is listed; else the same range.
    let plain = Offering::settings(&key);
    let (on_six, on_newer) = (
        Offering::with_offer(&key, Some(&six)),
        Offering::with_offer(&key, Some(&newer)),
    );
    assert_eq!(
        equivalent(plain, "claude-opus-6", on_six),
        Some("claude-opus-6")
    );
    assert_eq!(
        equivalent(plain, "claude-opus-6", on_newer),
        Some("claude-opus-5-5")
    );
    assert_eq!(
        equivalent(plain, "claude-opus-6", plain),
        Some("claude-opus-5-5"),
        "nothing read: the catalog's"
    );
    // An account's alias, as the model its account resolves it to: `opus` on an account that
    // runs Opus 6 is Opus 6 on a key that lists it.
    let account = of(AnthropicAccount);
    let told = [alpaa_connectors::OfferedModel {
        id: "default".into(),
        model: "claude-opus-6".into(),
        ..Default::default()
    }];
    let runs_six = Offering {
        config: &account,
        offered: &told,
    };
    assert_eq!(equivalent(runs_six, "opus", on_six), Some("claude-opus-6"));
}

/// A key none of whose listed models a1pa knows: its default is the newest it lists of a range
/// the catalog knows, at the catalog's place for that range, else its newest general model,
/// never one for completions only (its list comes newest first).
#[test]
fn a_key_of_unknown_models_defaults_to_its_newest_general_one() {
    let key = of(OpenaiApi);
    let listed = |ids: &[(&str, i64)]| -> alpaa_connectors::Offer {
        let list: Vec<alpaa_connectors::ListedModel> = ids
            .iter()
            .map(|(id, created)| alpaa_connectors::ListedModel {
                id: (*id).into(),
                created: Some(*created),
                ..Default::default()
            })
            .collect();
        alpaa_connectors::Offer {
            identity: None,
            models: crate::key_models::offered(alpaa_connectors::OPENAI, &list),
            commands: Vec::new(),
        }
    };
    let ranged = listed(&[
        ("gpt-7-sol", 10),
        ("gpt-7-luna", 20),
        ("gpt-7-luna-instruct", 25),
        ("gpt-7.5", 30),
        ("davinci-003", 50),
    ]);
    let o = Offering::with_offer(&key, Some(&ranged));
    assert_eq!(o.models()[0], "davinci-003", "shown, newest first");
    assert_eq!(
        o.default_model(),
        Some("gpt-7-sol"),
        "the catalog's first range"
    );
    assert_eq!(o.light_model(), Some("gpt-7-luna"), "never for completions");
    let general = listed(&[
        ("gpt-7.5-instruct", 40),
        ("babbage-003", 35),
        ("gpt-7.5", 30),
        ("o9", 20),
    ]);
    let o = Offering::with_offer(&key, Some(&general));
    assert_eq!(
        o.default_model(),
        Some("gpt-7.5"),
        "its newest general model"
    );
    assert_eq!(o.best_model(), Some("gpt-7.5"));
    let known = listed(&[("gpt-7.5", 30), ("gpt-6.1-sol", 10)]);
    assert_eq!(
        Offering::with_offer(&key, Some(&known)).default_model(),
        Some("gpt-6.1-sol"),
        "a model the catalog knows first"
    );
}

/// An account's most capable model goes by the tier its catalog declares, never by its place in
/// the catalog: a model of the top tier before a middle one listed earlier.
#[test]
fn an_accounts_best_model_is_its_top_tier() {
    let account = of(ChatgptAccount);
    let told: Vec<alpaa_connectors::OfferedModel> = ["gpt-6.1-terra", "gpt-6-astra", "gpt-6-luna"]
        .iter()
        .map(|id| alpaa_connectors::OfferedModel {
            id: (*id).into(),
            model: (*id).into(),
            ..Default::default()
        })
        .collect();
    let o = Offering {
        config: &account,
        offered: &told,
    };
    assert_eq!(o.best_model(), Some("gpt-6-astra"));
    assert_eq!(
        Offering::settings(&account).best_model(),
        Some("gpt-6.1-sol")
    );
    // A newer model of a top tier's range the catalog does not know yet: at that tier, under the
    // catalog's id, which stands for it there.
    let newer: Vec<alpaa_connectors::OfferedModel> = ["gpt-6.1-terra", "gpt-7-sol"]
        .iter()
        .map(|id| alpaa_connectors::OfferedModel {
            id: (*id).into(),
            model: (*id).into(),
            ..Default::default()
        })
        .collect();
    let o = Offering {
        config: &account,
        offered: &newer,
    };
    assert_eq!(o.best_model(), Some("gpt-6.1-sol"));
    assert_eq!(o.resolved("gpt-6.1-sol"), "gpt-7-sol");
}

/// An account's tiers stay its catalog's aliases, which its CLI takes for the latest of each
/// family, whatever its own list names (Claude Code may list no Sonnet).
#[test]
fn an_accounts_tiers_are_its_catalogs_aliases() {
    let account = of(AnthropicAccount);
    let told = [
        alpaa_connectors::OfferedModel {
            id: "default".into(),
            model: "claude-opus-6".into(),
            ..Default::default()
        },
        alpaa_connectors::OfferedModel {
            id: "haiku".into(),
            model: "claude-haiku-4-5-20251001".into(),
            ..Default::default()
        },
    ];
    let o = Offering {
        config: &account,
        offered: &told,
    };
    assert_eq!(o.middle_model(), Some("sonnet"));
    assert_eq!(o.light_model(), Some("haiku"));
    assert_eq!(o.default_model(), Some("claude-opus-6"));
}
