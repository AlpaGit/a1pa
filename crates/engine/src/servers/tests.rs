use super::*;
use crate::config::{CacheStyle, Protocol};

fn listed(id: &str) -> ListedModel {
    ListedModel {
        id: id.into(),
        ..ListedModel::default()
    }
}

#[test]
fn a_fresh_list_keeps_what_the_user_set_and_learns_the_rest() {
    let mut models = vec![
        ServerModelSettings {
            id: "typed-by-hand".into(),
            ..ServerModelSettings::default()
        },
        ServerModelSettings {
            id: "abliterated-model-large-v2".into(),
            context: Some(500_000),
            tools: Some(false),
            ..ServerModelSettings::default()
        },
    ];
    let fresh = vec![
        ListedModel {
            context: Some(1_000_000),
            vision: Some(true),
            ..listed("abliterated-model-large-v2")
        },
        ListedModel {
            efforts: Some(vec!["low".into(), "high".into()]),
            explicit_cache: Some(true),
            ..listed("new-one")
        },
    ];
    merge(&mut models, fresh, preset("abliteration"));
    let ids: Vec<&str> = models.iter().map(|m| m.id.as_str()).collect();
    assert_eq!(
        ids,
        ["abliterated-model-large-v2", "new-one", "typed-by-hand"],
        "the server's order, then what it no longer lists"
    );
    let v2 = &models[0];
    assert_eq!(v2.context, Some(500_000), "the user's value stays");
    assert_eq!(v2.tools, Some(false), "the user's value stays");
    assert_eq!(v2.vision, Some(true), "the list's, where nothing was set");
    assert_eq!(
        v2.max_output,
        Some(999_990),
        "the docs', where the list says nothing"
    );
    assert_eq!(v2.efforts, ["low", "high", "max"]);
    assert_eq!(models[1].efforts, ["low", "high"]);
    assert_eq!(models[1].cache, Some(CacheStyle::Explicit));
}

#[test]
fn a_servers_runtime_window_stands_for_models_nobody_described() {
    let mut models = Vec::new();
    merge(&mut models, vec![listed("llama3.2")], preset("ollama"));
    assert_eq!(models[0].context, Some(4096));
    let mut models = Vec::new();
    merge(&mut models, vec![listed("m")], preset("openrouter"));
    assert_eq!(models[0].context, None, "unknown stays unknown");
}

#[test]
fn a_server_connector_from_a_preset_or_from_nothing() {
    let first = new_server(
        preset("openrouter"),
        |_| false,
        Some(" sk-or ".into()),
        None,
    );
    assert_eq!(first.kind, ConnectorKind::Server);
    assert_eq!(
        first.base_url.as_deref(),
        Some("https://openrouter.ai/api/v1")
    );
    let second = new_server(preset("openrouter"), |id| id == first.id, None, None);
    assert_ne!(first.id, second.id);
    assert_eq!(second.name, "OpenRouter 2");
    assert_eq!(second.key, None);
    let own = new_server(
        None,
        |_| false,
        Some("  ".into()),
        Some("http://192.168.1.20:8080/v1".into()),
    );
    assert_eq!(own.name, "192.168.1.20");
    assert_eq!(own.key, None, "a blank key is none");
    assert_eq!(own.server.unwrap().protocol, Protocol::Chat);
}

/// A Gemini key's list, as Google's endpoint may name its models (as paths): Google's models
/// come first in its written order, with their window, images, efforts and price, the deprecated
/// ones left out, and its tiers resolve among them.
#[test]
fn a_gemini_keys_models_take_googles_facts_and_tiers() {
    use alpaa_core::{Provider, Usage};

    let mut c = new_server(preset("google"), |_| false, Some("k".into()), None);
    let fresh = [
        "models/gemini-2.5-pro",
        "models/gemma-4-27b",
        "models/gemini-3.5-flash-lite",
        "models/gemini-4-hydrogen",
        "gemini-3.8-flash",
    ]
    .map(listed)
    .to_vec();
    let settings = c.server.as_mut().unwrap();
    merge(&mut settings.models, fresh, preset("google"));
    let ids: Vec<&str> = settings.models.iter().map(|m| m.id.as_str()).collect();
    assert_eq!(
        ids,
        [
            "gemini-4-hydrogen",
            "gemini-3.8-flash",
            "gemini-3.5-flash-lite",
            "models/gemma-4-27b"
        ]
    );

    let o = crate::connect::Offering::settings(&c);
    assert_eq!(o.default_model(), Some("gemini-4-hydrogen"));
    assert_eq!(o.light_model(), Some("gemini-3.5-flash-lite"));
    assert_eq!(o.middle_model(), Some("gemini-3.8-flash"));
    assert_eq!(
        o.efforts("gemini-4-hydrogen"),
        ["low", "medium", "high", "xhigh"]
    );
    assert_eq!(o.default_effort("gemini-4-hydrogen"), Some("high"));
    assert_eq!(o.default_effort("gemini-3.5-flash-lite"), Some("minimal"));

    let caps = alpaa_connectors::ServerApi::new(config(&c)).caps("gemini-4-hydrogen");
    assert_eq!(caps.context, 1_048_576);
    assert!(caps.vision && caps.reasoning && caps.tools);
    assert!(!caps.cache.explicit, "Google's cache is implicit");

    let pick = alpaa_core::Pick {
        connector: c.id.clone(),
        model: "gemini-4-hydrogen".into(),
        effort: None,
        speed: None,
    };
    let usage = Usage {
        input: 1_000_000,
        ..Usage::default()
    };
    assert_eq!(crate::connect::pricer()(&pick, &usage), 1_500_000, "$1.50");
}

/// A server read before Google's ids were documented: a model it holds as a path, set by the
/// user, keeps what was set under the documented id, once; the retired ones it held leave.
#[test]
fn a_reread_gemini_key_keeps_its_settings_under_the_documented_ids() {
    let held = |id: &str| ServerModelSettings {
        id: id.into(),
        ..ServerModelSettings::default()
    };
    let mut models = vec![
        ServerModelSettings {
            context: Some(500_000),
            ..held("models/gemini-4-hydrogen")
        },
        held("gemini-2.5-pro"),
        held("models/gemini-2.5-flash"),
        ServerModelSettings {
            vision: Some(false),
            ..held("models/gemini-3.8-flash")
        },
        held("gemini-3.8-flash"),
    ];
    let fresh = vec![listed("models/gemini-4-hydrogen")];
    merge(&mut models, fresh, preset("google"));
    let ids: Vec<&str> = models.iter().map(|m| m.id.as_str()).collect();
    assert_eq!(ids, ["gemini-4-hydrogen", "gemini-3.8-flash"]);
    assert_eq!(models[0].context, Some(500_000), "the user's value stays");
    assert_eq!(
        models[0].vision,
        Some(true),
        "the docs', where nothing was set"
    );
    assert_eq!(
        models[1].vision,
        Some(false),
        "the held entry's setting wins"
    );
}

/// A Gemini server whose list was read before this version, its settings without Google's
/// facts: what it offers and what a call takes hold them at once, without a new read.
#[test]
fn a_gemini_key_read_before_takes_googles_facts_at_once() {
    use alpaa_core::Provider;

    let mut c = new_server(preset("google"), |_| false, Some("k".into()), None);
    c.server.as_mut().unwrap().models = [
        "models/gemini-3.8-flash",
        "gemini-2.5-pro",
        "gemini-4-hydrogen",
    ]
    .map(|id| ServerModelSettings {
        id: id.into(),
        ..ServerModelSettings::default()
    })
    .to_vec();
    let o = crate::connect::Offering::settings(&c);
    assert_eq!(o.models(), ["gemini-4-hydrogen", "models/gemini-3.8-flash"]);
    assert_eq!(o.default_model(), Some("gemini-4-hydrogen"));
    assert_eq!(o.middle_model(), Some("models/gemini-3.8-flash"));
    assert_eq!(
        o.efforts("gemini-4-hydrogen"),
        ["low", "medium", "high", "xhigh"]
    );
    assert_eq!(o.default_effort("gemini-4-hydrogen"), Some("high"));
    assert_eq!(o.default_effort("models/gemini-3.8-flash"), Some("medium"));
    assert_eq!(
        crate::connect::model_label("models/gemini-3.8-flash", ""),
        "Gemini 3.8 Flash"
    );

    let api = alpaa_connectors::ServerApi::new(config(&c));
    let caps = api.caps("gemini-4-hydrogen");
    assert_eq!(caps.context, 1_048_576);
    assert!(caps.vision && caps.reasoning);
    assert_eq!(api.caps("models/gemini-3.8-flash").context, 1_048_576);

    // A pick made under the path while the settings hold the documented id runs as it, at its
    // price.
    assert_eq!(
        held_as(&c, "models/gemini-4-hydrogen"),
        Some("gemini-4-hydrogen")
    );
    assert_eq!(held_as(&c, "elsewhere"), None);
    let pick = alpaa_core::Pick {
        connector: c.id.clone(),
        model: "models/gemini-3.8-flash".into(),
        effort: None,
        speed: None,
    };
    let usage = alpaa_core::Usage {
        output: 1_000_000,
        ..alpaa_core::Usage::default()
    };
    assert!(crate::connect::pricer()(&pick, &usage) > 0, "priced");
}

#[test]
fn what_nobody_told_takes_safe_values_for_a_request() {
    let mut c = new_server(preset("mistral"), |_| false, Some("k".into()), None);
    c.server.as_mut().unwrap().models = vec![
        ServerModelSettings {
            id: "plain".into(),
            ..ServerModelSettings::default()
        },
        ServerModelSettings {
            id: "thinker".into(),
            efforts: vec!["high".into()],
            ..ServerModelSettings::default()
        },
    ];
    let s = config(&c);
    assert!(!s.usage_option, "the preset says its server refuses it");
    assert_eq!(
        (s.models[0].tools, s.models[0].vision, s.models[0].reasoning),
        (true, false, false)
    );
    assert!(s.models[1].reasoning, "a model that lists efforts reasons");
    assert_eq!(s.api.key, "k");
}

#[test]
fn each_preset_makes_a_server_of_its_address_and_protocol() {
    for p in PRESETS {
        let c = new_server(Some(p), |_| false, None, None);
        let s = config(&c);
        assert_eq!(c.id, p.id);
        assert_eq!(s.api.base_url.as_deref(), Some(p.base_url), "{}", p.id);
        assert_eq!(s.protocol, p.protocol, "{}", p.id);
        // A server of this machine runs one call at a time; a hosted one as many as the memory.
        assert_eq!(s.jobs, if p.local { LOCAL_JOBS } else { JOBS }, "{}", p.id);
        // `{base}/models` and `{base}/chat/completions` hold no `//`, and a hosted service is
        // reached over TLS.
        assert!(!p.base_url.ends_with('/'), "{}", p.id);
        assert_eq!(!p.local, p.base_url.starts_with("https://"), "{}", p.id);
        assert_eq!(on_machine(&c), p.local, "{}", p.id);
    }
    // A server of one's own is on this machine by its address: the loopback, nothing else.
    let mut own = new_server(None, |_| false, None, None);
    for (url, here) in [
        ("http://127.0.0.1:8080/v1", true),
        ("http://[::1]:1234/v1", true),
        ("http://user@LOCALHOST:5000", true),
        ("http://localhost.example.com/v1", false),
        ("http://192.168.1.20:11434/v1", false),
    ] {
        own.base_url = Some(url.into());
        assert_eq!(on_machine(&own), here, "{url}");
    }
    assert_eq!(
        PRESETS[0].name, "abliteration.ai",
        "the user's own service comes first"
    );
}

#[test]
fn a_servers_settings_come_back_from_the_file_as_they_were() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.toml");
    let mut c = new_server(preset("abliteration"), |_| false, Some("ak_1".into()), None);
    let s = c.server.as_mut().unwrap();
    s.protocol = Protocol::Messages;
    s.headers.insert("X-Title".into(), "a1pa".into());
    s.timeout = Some(600);
    s.models = vec![ServerModelSettings {
        id: "abliterated-model".into(),
        context: Some(262_144),
        max_output: Some(8192),
        vision: Some(true),
        tools: Some(false),
        reasoning: Some(true),
        efforts: vec!["low".into(), "high".into()],
        speeds: Vec::new(),
        cache: Some(CacheStyle::Explicit),
    }];
    let config = crate::config::Config {
        connectors: vec![c],
        ..Default::default()
    };
    config.write(&path).unwrap();
    assert_eq!(crate::config::Config::read(&path), Some(config));
}

/// A server on this machine, answering one canned model list.
async fn serving(status: u16, body: &'static str) -> String {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/v1", listener.local_addr().unwrap());
    tokio::spawn(async move {
        while let Ok((mut socket, _)) = listener.accept().await {
            let mut buf = [0u8; 4096];
            let _ = socket.read(&mut buf).await;
            let head = format!(
                "HTTP/1.1 {status} X\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
                body.len()
            );
            let _ = socket.write_all(head.as_bytes()).await;
            let _ = socket.write_all(body.as_bytes()).await;
        }
    });
    url
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_model_list_is_read_into_the_settings_and_a_failure_is_shown() {
    let dir = tempfile::tempdir().unwrap();
    let (engine, mut rx) = crate::Engine::start_on(
        tokio::runtime::Handle::current(),
        crate::Options {
            paths: crate::config::Paths::in_dir(dir.path()),
            factory: Arc::new(|_, _| None),
            pricer: Arc::new(|_, _| 0),
            features: Default::default(),
        },
    );
    let good = serving(
        200,
        r#"{"data": [{"id": "qwen3", "context_length": 40960}]}"#,
    )
    .await;
    let mut c = new_server(None, |_| false, None, Some(good));
    c.id = "local".into();
    engine.add_connector(c);
    let read = || engine.config().connector("local").cloned().unwrap();
    // The engine says when its connectors change: each one is looked at, 20 s at most in all
    // (other events keep coming meanwhile).
    let mut until = async |what: &str, done: &dyn Fn() -> bool| {
        let end = tokio::time::Instant::now() + Duration::from_secs(20);
        while !done() {
            match tokio::time::timeout_at(end, rx.recv()).await {
                Ok(Some(_)) => {}
                Ok(None) => panic!("the engine stopped before: {what}"),
                Err(_) => panic!("never came: {what}"),
            }
        }
    };
    until("the server's models", &|| {
        !read().server.unwrap().models.is_empty()
    })
    .await;
    let models = read().server.unwrap().models;
    assert_eq!(models.len(), 1, "read on its own once the server was added");
    assert_eq!(
        (models[0].id.as_str(), models[0].context),
        ("qwen3", Some(40960))
    );
    assert!(crate::connect::models(&read()).contains(&"qwen3"));

    let bad = serving(401, r#"{"error": {"message": "Invalid API key"}}"#).await;
    engine.set_config(|cfg| cfg.connectors[0].base_url = Some(bad));
    engine.refresh_models("local");
    let listing = || {
        engine
            .connectors()
            .into_iter()
            .find(|v| v.config.id == "local")
            .and_then(|v| v.listing)
    };
    until("the failed read", &|| {
        matches!(listing(), Some(Listing::Failed(_)))
    })
    .await;
    match listing() {
        Some(Listing::Failed(why)) => assert!(why.contains("Invalid API key"), "{why}"),
        other => panic!("{other:?}"),
    }
    assert_eq!(
        read().server.unwrap().models.len(),
        1,
        "what was read stays"
    );
}
