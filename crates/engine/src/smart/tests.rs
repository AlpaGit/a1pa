use super::*;
use crate::config::Config;

fn meta(json: serde_json::Value) -> Meta {
    let mut base = serde_json::json!({"id": "c", "created": 1, "updated": 1});
    if let (Some(b), Some(extra)) = (base.as_object_mut(), json.as_object()) {
        b.extend(extra.clone());
    }
    serde_json::from_value(base).expect("a meta")
}

/// The handoff's budget: 16 000 bytes unless the file says otherwise, 64 000 at most.
#[test]
fn the_handoff_budget_has_a_default_and_a_ceiling() {
    let mut c = Config::default();
    assert_eq!(c.handoff(), 16_000);
    c.handoff = Some(40_000);
    assert_eq!(c.handoff(), 40_000);
    c.handoff = Some(1_000_000);
    assert_eq!(c.handoff(), 64_000);
}

/// The settings' switch alone, their pick on a model Smart-Compact suits.
fn switch(global: bool) -> Defaults {
    Defaults::new(global, None)
}

fn pick(model: &str) -> Pick {
    Pick {
        connector: "k".into(),
        model: model.into(),
        effort: None,
        speed: None,
    }
}

/// The conversation's choice wins over the setting; none follows it.
#[test]
fn the_conversations_choice_wins() {
    let follows = meta(serde_json::json!({}));
    assert!(compacts(&follows, switch(true)));
    assert!(!compacts(&follows, switch(false)));
    let off = meta(serde_json::json!({"smart": {"on": false}}));
    assert!(!compacts(&off, switch(true)));
    let on = meta(serde_json::json!({"smart": {"on": true}}));
    assert!(compacts(&on, switch(false)));
}

/// A GPT model manages its own context by default, by its pick or the settings' (behind a
/// provider's prefix too); the conversation's own choice still wins, and a flip back lands on
/// that default.
#[test]
fn a_gpt_model_manages_its_own_context_by_default() {
    let gpt = Defaults::new(true, Some(&pick("gpt-6.1-sol")));
    let claude = Defaults::new(true, Some(&pick("claude-opus-5-5")));
    let follows = meta(serde_json::json!({}));
    assert_eq!(state(&follows, gpt), (false, Source::Model));
    assert_eq!(state(&follows, claude), (true, Source::Settings));
    let own_gpt =
        meta(serde_json::json!({"pick": {"connector": "k", "model": "openai/gpt-6-luna"}}));
    assert_eq!(state(&own_gpt, claude), (false, Source::Model));
    let own_opus = meta(serde_json::json!({"pick": {"connector": "k", "model": "opus"}}));
    assert_eq!(state(&own_opus, gpt), (true, Source::Settings));
    assert_eq!(
        state(&follows, Defaults::new(false, Some(&pick("gpt-6.1-sol")))),
        (false, Source::Settings),
        "the switch off says it first"
    );
    let chose = meta(serde_json::json!({"smart": {"on": true}}));
    assert_eq!(state(&chose, gpt), (true, Source::Own));
    assert_eq!(
        flipped(true, gpt.on_for(&follows)),
        None,
        "back to its model's"
    );
    assert_eq!(flipped(false, gpt.on_for(&follows)), Some(true));
}

/// A meta holds nothing of it until something changes; then a few bytes: the choice, where it
/// changed, the session.
#[test]
fn a_meta_writes_it_in_a_few_bytes_only_once_it_holds_something() {
    let m = meta(serde_json::json!({}));
    assert!(!serde_json::to_string(&m).expect("json").contains("smart"));
    let mut m = m;
    m.smart = Smart {
        on: Some(false),
        turned: vec![Turned { at: 12, on: false }],
        session: Some(Session {
            connector: "claude-1".into(),
            id: "8b7f".into(),
            upto: 14,
            folder: String::new(),
        }),
    };
    let json = serde_json::to_string(&m.smart).expect("json");
    assert_eq!(
        json,
        r#"{"on":false,"turned":[[12,false]],"session":["claude-1","8b7f",14,""]}"#
    );
    let back: Meta = serde_json::from_str(&serde_json::to_string(&m).expect("json")).expect("meta");
    assert_eq!(back.smart, m.smart);
}

/// How the memory opens: off while it is off, or was when it last changed; on, the messages
/// before its last switch back on build in the background.
#[test]
fn the_memory_opens_as_it_last_was() {
    let never = meta(serde_json::json!({}));
    assert_eq!(summaries(&never, switch(true)), Summaries::On { behind: 0 });
    assert_eq!(summaries(&never, switch(false)), Summaries::Off);
    let back_on = meta(serde_json::json!({"smart": {"turned": [[3, false], [9, true]]}}));
    assert_eq!(
        summaries(&back_on, switch(true)),
        Summaries::On { behind: 9 }
    );
    // On by the settings since it was closed, its change not told yet: off until it is.
    let was_off = meta(serde_json::json!({"smart": {"turned": [[3, false]]}}));
    assert_eq!(summaries(&was_off, switch(true)), Summaries::Off);
}

/// The thread says one line per place, what the changes there came to, and none for a change
/// undone before a message or made before the first one.
#[test]
fn the_thread_says_what_the_changes_came_to() {
    let t = |at, on| Turned { at, on };
    let shown_of = |list: &[Turned]| -> Vec<(u64, bool)> {
        shown(list).iter().map(|t| (t.at, t.on)).collect()
    };
    assert_eq!(
        shown_of(&[t(2, false), t(4, true)]),
        [(2, false), (4, true)]
    );
    assert!(shown_of(&[t(0, false)]).is_empty(), "off from the start");
    assert_eq!(shown_of(&[t(0, false), t(5, true)]), [(5, true)]);
    assert!(shown_of(&[t(3, false), t(3, true)]).is_empty(), "undone");
    assert_eq!(
        shown_of(&[t(3, true), t(3, false)]),
        [(3, false)],
        "a no-op first"
    );
}

/// Flipped onto the settings' value, the conversation follows them again; off them, it keeps
/// its own choice.
#[test]
fn a_flip_lands_on_the_settings_or_keeps_a_choice() {
    assert_eq!(flipped(true, true), Some(false));
    assert_eq!(flipped(false, true), None);
    assert_eq!(flipped(false, false), Some(true));
    assert_eq!(flipped(true, false), None);
}

/// Each change goes before the user's message sent next; two before one message undo each
/// other; none before what is loaded, nor with no message after it yet.
#[test]
fn each_change_goes_before_the_next_message() {
    let t = |at, on| Turned { at, on };
    // The user's messages: 0, 2, 4 (the agent's answers in between).
    let users = [0u64, 2, 4];
    let next = |at: u64| users.iter().copied().find(|&u| u >= at);
    let at = |list: &[Turned], from: u64| placed(list, from, next);
    assert_eq!(at(&[t(2, false), t(3, true)], 0), [(2, false), (4, true)]);
    assert!(
        at(&[t(3, false), t(4, true)], 0).is_empty(),
        "both before message 4"
    );
    assert!(at(&[t(2, false)], 3).is_empty(), "before what is loaded");
    assert!(at(&[t(6, false)], 0).is_empty(), "no message after it yet");
}

/// With no pick saved yet, the model a conversation without its own runs on is the first
/// connector's default, as a turn takes it.
#[test]
fn without_a_saved_pick_the_first_connectors_model_decides() {
    use crate::config::ConnectorKind;
    let mut c = Config::default();
    c.connectors
        .push(crate::connect::tests::of(ConnectorKind::ChatgptAccount));
    assert!(!Defaults::of(&c).default_suits);
    c.connectors.insert(
        0,
        crate::connect::tests::of(ConnectorKind::AnthropicAccount),
    );
    assert!(Defaults::of(&c).default_suits);
}

/// A GPT model picked in another conversation becomes the default: an open conversation without
/// a pick of its own follows it at once, its change kept where it falls.
#[tokio::test]
async fn an_open_conversation_follows_a_new_default_model() {
    crate::tests_without_disk_flush();
    let dir = tempfile::tempdir().unwrap();
    let (engine, _events) = crate::Engine::start_on(
        tokio::runtime::Handle::current(),
        crate::Options {
            paths: crate::config::Paths::in_dir(dir.path()),
            factory: Arc::new(|_, _| None),
            pricer: Arc::new(|_, _| 0),
            features: Default::default(),
        },
    );
    engine.tests_without_search_index();
    let follows = engine.create().id;
    engine
        .inner
        .convs
        .lock()
        .update(&follows, |m| m.pick = None);
    let _open = engine.inner.chat(&follows).await.unwrap();
    let other = engine.create().id;
    engine.set_pick(&other, pick("gpt-6.1-sol"));
    let turned = engine
        .conversations()
        .into_iter()
        .find(|m| m.id == follows)
        .map(|m| m.smart.turned)
        .unwrap();
    assert_eq!(turned, [Turned { at: 0, on: false }]);
}
