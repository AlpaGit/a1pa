//! Codex for a chat or a background call, through its app server: our tools only, its limits, its
//! failures, its plan windows.

use std::time::Duration;

use alpaa_connectors::image_gen::CodexImage;
use alpaa_connectors::{CodexCli, ResetOutcome};
use alpaa_core::{Event, Kind, Stop};
use serde_json::Value;

use crate::fake_cli::{LIMIT_SECS, LOGIN_WORDS, image};
use crate::{Stopped, ask, call, config, entries, scratch_gone, sign_in, work};

pub async fn codex_tools() {
    let p = CodexCli::new(config("codex"));
    let (end, events) = call(&p, ask("gpt-6.1-sol", "tools", true), |_, _| {}).await;
    assert!(end.ok, "{end:?}");
    assert_eq!(end.text, "codex reply");
    assert_eq!(
        entries(&events),
        vec![
            (Kind::Tool, r#"lookup {"id":0,"n":2}"#.to_string()),
            (Kind::Echo, "0+1|hello".to_string()),
            (Kind::Agent, "codex reply".to_string()),
        ]
    );
    assert!(
        events
            .iter()
            .any(|e| matches!(e, Event::Usage(u) if u.input == 20 && u.cache_read == 100))
    );
    assert!(scratch_gone("codex").await, "the scratch dir is removed");
}

/// A chat on Codex: never asking, nothing written, and of the account's setup neither its MCP
/// servers nor its notify program, nor Codex's own tools: our tools only, as tools of their own,
/// with the code mode the account's setup turns off turned on.
pub async fn codex_chat_setup() {
    let cfg = config("codex-chat-setup");
    sign_in(&cfg.config_dir, "chatgpt");
    std::fs::write(
        cfg.config_dir.join("config.toml"),
        "[mcp_servers.docs]\ncommand = \"docs\"\n[features]\ncode_mode_host = false\n",
    )
    .expect("its config");
    let p = CodexCli::new(cfg.clone());
    // Its speed always said (the account's config may set one): Fast as Codex's tier, then
    // normal as its explicit default.
    let mut fast = ask("gpt-6.1-sol", "hello", true);
    fast.pick.speed = Some(alpaa_core::FAST.into());
    let (end, _) = call(&p, fast, |_, _| {}).await;
    assert!(end.ok, "{end:?}");
    let turn = work::recorded(&cfg.config_dir, "turn.json");
    assert_eq!(turn["serviceTier"], "priority");
    let (end, events) = call(&p, ask("gpt-6.1-sol", "tools", true), |_, _| {}).await;
    assert!(end.ok, "{end:?}");
    assert_eq!(
        entries(&events).first(),
        Some(&(Kind::Tool, r#"lookup {"id":0,"n":2}"#.to_string())),
        "our lookup reached"
    );
    let turn = work::recorded(&cfg.config_dir, "turn.json");
    assert_eq!(turn["serviceTier"], "default");
    let got = work::recorded(&cfg.config_dir, "thread.json");
    let args: Vec<&str> = got["args"]
        .as_array()
        .map(|a| a.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    // The whole list is the arguments' own test (`codex_args`): here, that the account's setup
    // reaches them, its server off and its code mode on again.
    assert!(
        args.windows(2)
            .any(|w| w == ["-c", "mcp_servers.docs.enabled=false"]),
        "{args:?}"
    );
    assert!(
        args.windows(2).any(|w| w == ["--disable", "shell_tool"])
            && args.windows(2).any(|w| w == ["--enable", "code_mode_host"]),
        "{args:?}"
    );
    assert_eq!(got["params"]["approvalPolicy"], "never");
    assert_eq!(got["params"]["sandbox"], "read-only");
    let _ = std::fs::remove_dir_all(&cfg.config_dir);
}

pub async fn codex_limit() {
    let p = CodexCli::new(config("codex"));
    let (end, events) = call(&p, ask("gpt-6.1-sol", "limit, unread", false), |_, _| {}).await;
    assert_eq!(end.stop, Some(Stop::Limit), "{end:?}");
    // When it lifts, as Codex words it: the queue waits until then, and goes on its own.
    assert!(lifts_as_said(&events), "{events:?}");
}

/// The limit's window, read from Codex's words ("try again at 8:30 PM"): about `LIMIT_SECS`
/// away, give or take the minute Codex leaves out.
pub fn lifts_as_said(events: &[Event]) -> bool {
    events.iter().any(|e| {
        matches!(
            e,
            Event::Window { name, used, resets_in: Some(r) }
                if name == "limit" && *used == 1.0 && (LIMIT_SECS - 70..=LIMIT_SECS).contains(r)
        )
    })
}

pub async fn codex_capacity() {
    let p = CodexCli::new(config("codex"));
    let (end, _) = call(&p, ask("gpt-6.1-sol", "capacity", true), |_, _| {}).await;
    assert_eq!(end.stop, Some(Stop::Down), "a turn is asked again: {end:?}");
}

pub async fn codex_stop() {
    let cfg = config("codex-stop");
    sign_in(&cfg.config_dir, "chatgpt");
    let p = CodexCli::new(cfg.clone());
    let stopped = Stopped::default();
    let stopping = stopped.clone();
    // Its turn started: the fake recorded it.
    let running = cfg.config_dir.join("turn.json");
    let (end, _) = call(&p, ask("gpt-6.1-sol", "hang", false), move |_, stop| {
        stopping.once_running(stop, running)
    })
    .await;
    assert_eq!(end.stop, Some(Stop::Lost));
    assert_eq!(stopped.at_once(), Ok(()));
}

pub async fn codex_api_key() {
    let cfg = config("codex-api-key");
    sign_in(&cfg.config_dir, "api-key");
    let p = CodexCli::new(cfg.clone());
    let (end, events) = call(&p, ask("gpt-6.1-sol", "hello", true), |_, _| {}).await;
    assert_eq!(end.stop, Some(Stop::Auth), "{end:?}");
    assert!(end.text.contains("API key"), "{}", end.text);
    assert!(events.is_empty(), "no windows read for it either");
    assert!(!cfg.config_dir.join("launched").exists());
    let _ = std::fs::remove_dir_all(&cfg.config_dir);
}

pub async fn codex_login_words() {
    let p = CodexCli::new(config("codex"));
    let (end, _) = call(&p, ask("gpt-6.1-sol", "login-words", false), |_, _| {}).await;
    assert!(end.ok, "{end:?}");
    assert_eq!(end.text, LOGIN_WORDS);
}

/// What Codex writes beside the protocol (its own logs, its error output) may quote the
/// conversation: none of it goes above `trace`, so the diagnostic never carries it (failed on the
/// code the review found).
pub async fn codex_beside_the_protocol() {
    let p = CodexCli::new(config("codex"));
    let (end, _) = call(
        &p,
        ask("gpt-6.1-sol", "a secret recipe, chatty", false),
        |_, _| {},
    )
    .await;
    assert!(!end.ok);
    let kept = crate::acp::logged::at_least(tracing::Level::DEBUG);
    assert!(
        !kept.iter().any(|l| l.contains("secret recipe")),
        "{kept:#?}"
    );
    let said = crate::acp::logged::at_least(tracing::Level::TRACE);
    assert!(said.iter().any(|l| l.contains("secret recipe")));
}

pub async fn codex_rejected() {
    let p = CodexCli::new(config("codex"));
    let (end, _) = call(&p, ask("gpt-6.1-sol", "reject", true), |_, _| {}).await;
    assert_eq!(end.stop, Some(Stop::Fail), "a turn: {end:?}");
    assert!(end.text.contains("not supported"), "{}", end.text);
    let (end, _) = call(&p, ask("gpt-6.1-sol", "reject", false), |_, _| {}).await;
    assert_eq!(end.stop, Some(Stop::Down), "a background call: {end:?}");
}

pub async fn codex_windows() {
    let p = CodexCli::new(config("codex"));
    let (end, events) = call(&p, ask("gpt-6.1-sol", "hello", false), |_, _| {}).await;
    assert!(end.ok, "{end:?}");
    let windows: Vec<(String, f32)> = events
        .iter()
        .filter_map(|e| match e {
            Event::Window { name, used, .. } => Some((name.clone(), *used)),
            _ => None,
        })
        .collect();
    assert_eq!(
        windows,
        vec![
            ("five_hour".to_string(), 0.42),
            ("seven_day".to_string(), 0.07)
        ]
    );
    let limits = p
        .limits(Duration::ZERO)
        .await
        .expect("read now")
        .expect("the windows at rest");
    assert_eq!(limits.plan.as_deref(), Some("pro"));
    assert_eq!(limits.windows.len(), 2);
    // What the account offers, on the same connection: its models and their speeds.
    let offered: Vec<(String, Vec<String>)> = limits
        .offer
        .expect("the models listed")
        .models
        .into_iter()
        .map(|m| (m.id, m.speeds.into_iter().map(|s| s.id).collect()))
        .collect();
    assert_eq!(
        offered,
        [
            (
                "gpt-6-astra".to_string(),
                vec!["fast".into(), "ultrafast".into()]
            ),
            ("gpt-6-luna".to_string(), vec!["fast".into()]),
        ]
    );
    assert!(
        p.limits(Duration::from_secs(300)).await.is_none(),
        "at rest, not again so soon"
    );
}

/// A ChatGPT account's banked resets, as Codex 0.166's app server answers (recorded shapes): the
/// count comes with the windows; one is spent under a key, and the windows read right after show
/// it; no reset left, and a failure in Codex's words. Each attempt sends its own key.
pub async fn codex_resets() {
    let cfg = config("codex-resets");
    std::fs::create_dir_all(&cfg.config_dir).expect("its home");
    std::fs::write(cfg.config_dir.join("resets"), "2").expect("its reserve");
    let p = CodexCli::new(cfg.clone());
    let limits = p
        .limits(Duration::ZERO)
        .await
        .expect("read now")
        .expect("the windows at rest");
    assert_eq!(limits.resets, Some(2));
    let spent = p.use_reset("k-1").await.expect("spent");
    assert_eq!(spent.outcome, ResetOutcome::Reset);
    let after = spent.limits.expect("the windows read again");
    assert_eq!(after.resets, Some(1));
    assert!(
        matches!(&after.windows[0], Event::Window { name, used, .. } if name == "five_hour" && *used == 0.0),
        "{:?}",
        after.windows
    );
    std::fs::write(cfg.config_dir.join("reset-outcome"), "noCredit").expect("the outcome");
    let none = p.use_reset("k-2").await.expect("answered");
    assert_eq!(none.outcome, ResetOutcome::NoCredit);
    std::fs::write(cfg.config_dir.join("reset-outcome"), "error").expect("the outcome");
    let why = p.use_reset("k-3").await.expect_err("failed");
    assert!(why.contains("backend unavailable"), "{why}");
    let keys = std::fs::read_to_string(cfg.config_dir.join("consumed")).expect("the keys");
    assert_eq!(keys.lines().collect::<Vec<_>>(), ["k-1", "k-2", "k-3"]);
    let _ = std::fs::remove_dir_all(&cfg.config_dir);
}

/// An image made by a ChatGPT account's Codex: a thread that keeps nothing, its image tool the
/// only one left on, the shape said in words and the images by their paths, the light model at
/// its effort and the normal tier; the turn interrupted once the image came, Codex's copy read
/// and removed. A limit says when it lifts, a refusal is the content's in the tool's words, a
/// turn that made no image passes to the next connector, its words said.
pub async fn codex_image() {
    let cfg = config("codex-image");
    sign_in(&cfg.config_dir, "chatgpt");
    let p = CodexCli::new(cfg.clone());
    let ask = |prompt: &str| CodexImage {
        prompt: prompt.into(),
        size: Some("1536x1024".into()),
        start: vec![std::path::PathBuf::from("C:/files/start.png")],
        model: "gpt-6-luna".into(),
        effort: Some("low".into()),
    };
    let made = p.make_image(&ask("a red bicycle")).await.expect("made");
    assert_eq!(made.bytes, image::PNG);
    assert_eq!(made.model, alpaa_connectors::image_gen::CODEX_MODEL);
    assert!(!cfg.config_dir.join("generated_images").exists());
    assert!(cfg.config_dir.join("interrupted").exists());
    let turn = work::recorded(&cfg.config_dir, "image-turn.json");
    let text = turn["input"][0]["text"].as_str().unwrap_or_default();
    assert!(text.contains("a red bicycle"), "{text}");
    assert!(text.contains("Shape: landscape"), "{text}");
    assert!(text.contains("- C:/files/start.png"), "{text}");
    assert_eq!(turn["model"], "gpt-6-luna");
    assert_eq!(turn["effort"], "low");
    assert_eq!(turn["serviceTier"], "default");
    let limit = p.make_image(&ask("limit")).await.err().expect("limited");
    assert_eq!(limit.back, Some(image::RESETS_AT * 1000));
    assert!(!limit.passing() && !limit.refused() && !limit.lacking);
    let refused = p.make_image(&ask("refuse")).await.err().expect("refused");
    assert!(refused.refused(), "{}", refused.why);
    assert!(refused.why.contains("safety system"), "{}", refused.why);
    let none = p.make_image(&ask("no tool")).await.err().expect("no tool");
    assert!(!none.passing() && !none.refused(), "{}", none.why);
    assert!(none.why.contains("cannot make images"), "{}", none.why);
    let _ = std::fs::remove_dir_all(&cfg.config_dir);
}
