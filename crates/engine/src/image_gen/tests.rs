//! The tool `generate_image` made through a scenario's stand-in, and the images a result names.

use std::sync::Arc;

use crate::config::{ConnectorConfig, ConnectorKind, Paths};
use crate::{Engine, Options};

fn key(id: &str, name: &str) -> ConnectorConfig {
    ConnectorConfig {
        id: id.into(),
        kind: ConnectorKind::OpenaiApi,
        name: name.into(),
        key: Some("sk-test".into()),
        base_url: None,
        config_dir: None,
        server: None,
        agent: None,
        cli: None,
        own_models: None,
    }
}

/// The tool exists only with a connector that makes images; the conversation's own maker
/// makes it (a scenario's picture stands in for the provider's), the image kept once and
/// named by where it is, sent to a model that reads images; a description is required.
#[test]
fn an_image_is_made_by_the_conversations_own_maker_and_kept() {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let (engine, _rx) = Engine::start_on(
        rt.handle().clone(),
        Options {
            paths: Paths::in_dir(dir.path()),
            factory: Arc::new(|_, _| None),
            pricer: Arc::new(|_, _| 0),
            features: Default::default(),
        },
    );
    let _ = engine
        .inner
        .pretend
        .set(crate::demo::machine::Machine::from_env());
    assert!(!engine.inner.makes_images());
    engine.add_connector(key("k1", "Clé 1"));
    engine.add_connector(key("k2", "Clé 2"));
    let id = engine.create().id;
    engine.set_pick(
        &id,
        alpaa_core::Pick {
            connector: "k2".into(),
            model: "gpt-6.1-sol".into(),
            effort: None,
            speed: None,
        },
    );
    assert!(engine.inner.image_tool_offered(&id));
    let inner = Arc::clone(&engine.inner);
    let input = serde_json::json!({"prompt": "a red bicycle"});
    let said = rt.block_on(inner.image_tool(&id, &input, true));
    assert!(said.text.contains("on \"Clé 2\""), "{}", said.text);
    assert_eq!(said.imgs.len(), 1);
    let made = super::made_in(&said.text);
    assert!(std::path::Path::new(&made[0].path).is_file(), "{made:?}");
    // As the journal keeps it: the store's name, no path of this machine's, and the image in
    // the record's images; an interface finds it back from the data folder.
    let kept = inner.files.shrink(&said.text);
    assert!(
        kept.contains(&format!("kept at files/{}.png", made[0].id)),
        "{kept}"
    );
    let ids = super::made_ids(&kept);
    assert_eq!(ids, [crate::files::parse(&made[0].id).unwrap()]);
    let named = super::made_in(&kept);
    let back = crate::files::on_machine(&dir.path().join("data"), &named[0].path);
    assert!(back.is_file(), "{back:?}");
    assert!(super::made_ids("the zoom quotes: kept at files/x.png").is_empty());
    let empty = rt.block_on(inner.image_tool(&id, &serde_json::json!({}), true));
    assert!(empty.imgs.is_empty() && empty.text.starts_with("error:"));
    // An image to start from: the one made, named as the journal names it; a path that is
    // no file, or a file that is no image, is said to the agent and nothing is made.
    let from = |named: &str| {
        let input = serde_json::json!({"prompt": "the same, in blue", "images": [named]});
        rt.block_on(inner.image_tool(&id, &input, false)).text
    };
    let journaled = format!("files/{}.png", made[0].id);
    assert!(
        from(&journaled).starts_with(super::MADE),
        "{}",
        from(&journaled)
    );
    let missing = from("files/nothing-here.png");
    assert!(
        missing.starts_with("error: files/nothing-here.png is not in the files"),
        "{missing}"
    );
    let text = dir.path().join("notes.txt");
    std::fs::write(&text, "not an image").unwrap();
    let not_image = from(&text.to_string_lossy());
    assert!(not_image.contains("is not a PNG"), "{not_image}");
    // A name relative to the conversation's folder, found there.
    let folder = dir.path().join("project");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::copy(&made[0].path, folder.join("bike.png")).unwrap();
    engine.set_folders(&id, vec![folder]);
    assert!(
        from("bike.png").starts_with(super::MADE),
        "{}",
        from("bike.png")
    );
    // Two images combined; one given as `image`, as a schema of before named it; a list too
    // long, or not of names, is said to the agent.
    let two = serde_json::json!({"prompt": "x", "images": ["bike.png", journaled]});
    let two = rt.block_on(inner.image_tool(&id, &two, false)).text;
    assert!(two.starts_with(super::MADE), "{two}");
    let one = serde_json::json!({"prompt": "x", "image": "bike.png"});
    assert!(
        rt.block_on(inner.image_tool(&id, &one, false))
            .text
            .starts_with(super::MADE)
    );
    for bad in [
        serde_json::json!({"prompt": "x", "images": vec!["bike.png"; 17]}),
        serde_json::json!({"prompt": "x", "images": [1]}),
    ] {
        let said = rt.block_on(inner.image_tool(&id, &bad, false)).text;
        assert!(said.starts_with("error: give the images"), "{said}");
    }
    // The user's order over the conversation's own: a Gemini server first, which makes no
    // image from another, then the first key.
    engine.add_connector(ConnectorConfig {
        kind: ConnectorKind::Server,
        // A model told: its list is never asked for (no network in a test).
        server: Some(crate::config::ServerSettings {
            preset: Some("google".into()),
            models: vec![crate::config::ServerModelSettings {
                id: "gemini-3-flash".into(),
                ..Default::default()
            }],
            ..Default::default()
        }),
        base_url: Some("http://127.0.0.1:9/v1".into()),
        ..key("g", "Gemini")
    });
    engine.set_image_order(super::moved(&engine.config(), "g", isize::MIN));
    assert_eq!(engine.config().image_order, ["g", "k1", "k2"]);
    let said = rt.block_on(inner.image_tool(&id, &input, false)).text;
    assert!(said.contains("on \"Gemini\""), "{said}");
    let from_bike = from("bike.png");
    assert!(from_bike.contains("on \"Clé 1\""), "{from_bike}");
    // A connector removed leaves the order; one with none left is automatic again, and a
    // conversation that picked nothing goes by the settings' default.
    engine.remove_connector("g");
    assert_eq!(engine.config().image_order, ["k1", "k2"]);
    engine.set_config(|c| {
        c.image_order.clear();
        c.default_pick = Some(alpaa_core::Pick {
            connector: "k2".into(),
            model: "gpt-6.1-sol".into(),
            effort: None,
            speed: None,
        });
    });
    inner.convs.lock().update(&id, |m| m.pick = None);
    let said = rt.block_on(inner.image_tool(&id, &input, false)).text;
    assert!(said.contains("on \"Clé 2\""), "{said}");
    engine.shutdown();
}

#[test]
fn the_images_a_result_names_are_read_by_their_id_and_path() {
    let id = "0123456789abcdef0123456789abcdef";
    let path = format!("/home/a b/data/files/{id}.png");
    let result = format!("Made the image (m, on \"k\"), kept at {path}. It shows.");
    let made = super::made_in(&result);
    assert_eq!(
        (made[0].id.as_str(), made[0].path.as_str()),
        (id, path.as_str())
    );
    assert!(super::made_in("kept at a photo.png of mine").is_empty());
    // A provider's JPEG, under a folder whose name holds an extension's letters.
    let path = format!("/srv/x.png_old/files/{id}.jpg");
    let made = super::made_in(&format!("Made the image (m, on \"k\"), kept at {path}."));
    assert_eq!(made[0].path, path);
}

/// A ChatGPT account makes images by its Codex: asked on its light model at the low effort, the
/// images to start from given by their files, the image it made kept and said made by Codex's
/// image model; a Free plan makes none.
#[test]
fn a_chatgpt_account_makes_images_by_its_codex() {
    use alpaa_connectors::image_gen::{CODEX_MODEL, Made};
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let (engine, _rx) = Engine::start_on(
        rt.handle().clone(),
        Options {
            paths: Paths::in_dir(dir.path()),
            factory: Arc::new(|_, _| None),
            pricer: Arc::new(|_, _| 0),
            features: Default::default(),
        },
    );
    engine.add_connector(ConnectorConfig {
        kind: ConnectorKind::ChatgptAccount,
        key: None,
        ..key("chatgpt", "ChatGPT")
    });
    let id = engine.create().id;
    assert!(engine.inner.image_tool_offered(&id));
    let asked = Arc::new(std::sync::Mutex::new(Vec::new()));
    let seen = Arc::clone(&asked);
    engine.make_images(Arc::new(move |c, _, ask| {
        seen.lock().unwrap().push((
            c.id.clone(),
            ask.model,
            ask.effort,
            ask.size,
            ask.start.len(),
        ));
        let made = crate::image_gen::stand_in(CODEX_MODEL);
        Box::pin(async move { Ok::<Made, _>(made) })
    }));
    let inner = Arc::clone(&engine.inner);
    let input = serde_json::json!({"prompt": "a red bicycle", "size": "1024x1024"});
    let said = rt.block_on(inner.image_tool(&id, &input, false)).text;
    assert!(
        said.starts_with(&format!("{}{CODEX_MODEL}, on \"ChatGPT\")", super::MADE)),
        "{said}"
    );
    let made = super::made_in(&said);
    let from = serde_json::json!({"prompt": "the same, in blue", "images": [made[0].path]});
    let again = rt.block_on(inner.image_tool(&id, &from, false)).text;
    assert!(again.starts_with(super::MADE), "{again}");
    assert_eq!(
        *asked.lock().unwrap(),
        [
            (
                "chatgpt".to_string(),
                "gpt-6-luna".to_string(),
                Some("low".to_string()),
                Some("1024x1024".to_string()),
                0
            ),
            (
                "chatgpt".to_string(),
                "gpt-6-luna".to_string(),
                Some("low".to_string()),
                None,
                1
            )
        ]
    );
    // A Free plan, as the account told it, has no image tool: none is offered.
    engine.inner.usage.lock().plan("chatgpt", "free".into());
    assert!(!engine.inner.image_tool_offered(&id));
    engine.shutdown();
}
