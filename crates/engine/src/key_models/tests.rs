use std::collections::VecDeque;
use std::sync::atomic::{AtomicUsize, Ordering};

use alpaa_connectors::EFFORTS;
use alpaa_memory::prompt::Features;

use super::*;
use crate::config::Paths;
use crate::connect::Offering;
use crate::{Factory, Options};

/// A model as a provider lists it: released `created` (seconds), with the efforts it says.
fn listed(id: &str, created: i64, efforts: Option<&[&str]>) -> ListedModel {
    ListedModel {
        id: id.into(),
        created: Some(created),
        efforts: efforts.map(|e| e.iter().map(|e| e.to_string()).collect()),
        ..ListedModel::default()
    }
}

const SEPT: i64 = 1_789_948_800; // 2026-09-21, Opus 5.5's release in Anthropic's docs.
const LATER: i64 = SEPT + 30 * 86_400;
const EARLIER: i64 = SEPT - 60 * 86_400;

/// What both know comes first, in the catalog's order, with what the catalog adds; what only the
/// provider knows follows, as it says it, however old; what it says is on its way out and a
/// pinned version of a model it lists are left out, as is a model of the catalog the provider no
/// longer lists. One the catalog knows, listed only pinned, is offered under the catalog's id;
/// one the list says takes no effort takes none.
#[test]
fn a_keys_picker_is_its_providers_list_filled_by_the_catalog() {
    let mut opus6 = listed(
        "claude-opus-6",
        LATER,
        Some(&["low", "medium", "high", "max"]),
    );
    opus6.name = Some("Claude Opus 6".into());
    let mut retiring = listed("claude-sonnet-4-5-20250929", EARLIER, None);
    retiring.retiring = true;
    // Newest first, as Anthropic lists them.
    let list = [
        listed("claude-opus-6-20261021", LATER, None),
        opus6,
        listed("claude-opus-5-5", SEPT, None),
        listed("claude-sonnet-5-5-20260801", EARLIER, Some(&[])),
        listed("claude-fable-5-1", SEPT - 1, Some(&EFFORTS)),
        retiring,
    ];
    let got = offered(alpaa_connectors::ANTHROPIC, &list);
    let ids: Vec<&str> = got.iter().map(|m| m.id.as_str()).collect();
    assert_eq!(
        ids,
        [
            "claude-opus-5-5",
            "claude-sonnet-5-5",
            "claude-opus-6",
            "claude-fable-5-1"
        ],
        "an unknown model older than the newest known one shows too"
    );
    let (opus, sonnet, new) = (&got[0], &got[1], &got[2]);
    assert_eq!(opus.efforts, EFFORTS, "the catalog's, the list said none");
    assert_eq!(opus.default_effort.as_deref(), Some("medium"));
    assert_eq!(opus.speeds.len(), 1, "fast, which the list does not tell");
    assert!(
        sonnet.efforts.is_empty(),
        "the list says it takes no effort"
    );
    assert_eq!(new.efforts, ["low", "medium", "high", "max"]);
    assert_eq!(new.name, "Claude Opus 6");
    assert!(new.speeds.is_empty() && new.default_effort.is_none());

    // Those only the provider knows come newest first, one without a date after; a pinned
    // version of one listed (`-MMDD` too) is left out.
    let other = [
        ListedModel {
            id: "gpt-7".into(),
            ..ListedModel::default()
        },
        listed("gpt-4o", EARLIER, None),
        listed("gpt-4", EARLIER - 1, None),
        listed("gpt-4-0613", EARLIER - 2, None),
        listed("gpt-6.2", LATER, None),
    ];
    let ids: Vec<String> = offered(alpaa_connectors::OPENAI, &other)
        .into_iter()
        .map(|m| m.id)
        .collect();
    assert_eq!(ids, ["gpt-6.2", "gpt-4o", "gpt-4", "gpt-7"]);
}

fn engine_with(dir: &std::path::Path, factory: Factory) -> Engine {
    let (engine, _rx) = Engine::start_on(
        tokio::runtime::Handle::current(),
        Options {
            paths: Paths::in_dir(dir),
            factory,
            pricer: Arc::new(|_, _| 0),
            features: Features::default(),
        },
    );
    engine.add_connector(key());
    engine
}

fn engine(dir: &std::path::Path) -> Engine {
    engine_with(dir, Arc::new(|_: &ConnectorConfig, _: &crate::Build| None))
}

fn key() -> ConnectorConfig {
    ConnectorConfig {
        id: "key".into(),
        kind: ConnectorKind::AnthropicApi,
        name: "Clé".into(),
        key: Some("sk-ant-one".into()),
        base_url: None,
        config_dir: None,
        server: None,
        agent: None,
        cli: None,
        own_models: None,
    }
}

/// A reader that answers as scripted, one answer a read, and counts its reads.
fn scripted(
    reads: Arc<AtomicUsize>,
    answers: Vec<Result<Vec<ListedModel>, &'static str>>,
) -> ModelReader {
    let answers = Arc::new(parking_lot::Mutex::new(VecDeque::from(answers)));
    Arc::new(move |_: &ConnectorConfig| {
        reads.fetch_add(1, Ordering::SeqCst);
        let next = answers.lock().pop_front();
        Box::pin(async move {
            next.map(|a| {
                a.map(Arc::from).map_err(|why| ListFailure {
                    refused: why.starts_with("HTTP 4"),
                    why: why.to_string(),
                })
            })
        })
    })
}

fn picker(engine: &Engine) -> Vec<String> {
    let view = engine
        .connectors()
        .into_iter()
        .find(|v| v.config.id == "key")
        .expect("the key");
    Offering::of(&view)
        .models()
        .into_iter()
        .map(str::to_string)
        .collect()
}

/// Polls the picker until it shows `want` (at once on a quiet machine).
async fn until_picker(engine: &Engine, want: &[&str]) {
    let start = std::time::Instant::now();
    while picker(engine) != want {
        assert!(
            start.elapsed() < Duration::from_secs(20),
            "{want:?}, not {:?}",
            picker(engine)
        );
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

const CATALOG: [&str; 3] = ["claude-opus-5-5", "claude-sonnet-5-5", "claude-haiku-5-5"];

/// Nothing read yet, the catalog shows; the reads at rest show the provider's list; within its
/// pace, a key is not asked again; a read that fails keeps the list; another key starts from the
/// catalog again and is read at once.
#[tokio::test(flavor = "multi_thread")]
async fn a_keys_list_is_kept_until_a_read_says_more() {
    let dir = tempfile::tempdir().unwrap();
    let engine = engine(dir.path());
    let inner = engine.inner.clone();
    inner.read_models_of(key(), Read::Now).await;
    assert_eq!(picker(&engine), CATALOG, "no reader given: nothing asked");

    let reads = Arc::new(AtomicUsize::new(0));
    let first = vec![
        listed("claude-opus-5-5", SEPT, None),
        listed("claude-opus-6", LATER, None),
    ];
    let other = vec![listed("claude-sonnet-5-5", SEPT, None)];
    engine.read_models(scripted(
        Arc::clone(&reads),
        vec![Ok(first), Err("HTTP 500: overloaded"), Ok(other)],
    ));
    until_picker(&engine, &["claude-opus-5-5", "claude-opus-6"]).await;
    inner.read_models_of(key(), Read::Pace(EVERY_MS)).await;
    assert_eq!(reads.load(Ordering::SeqCst), 1, "read within its pace");
    inner.read_models_of(key(), Read::Now).await;
    assert_eq!(
        picker(&engine),
        ["claude-opus-5-5", "claude-opus-6"],
        "a failed read keeps the last list"
    );

    engine.set_config(|c| c.connectors[0].key = Some("sk-ant-two".into()));
    until_picker(&engine, &["claude-sonnet-5-5"]).await;
    assert_eq!(reads.load(Ordering::SeqCst), 3);
}

/// A key its provider refused its list is read at once when one of its models is chosen, even
/// during its wait, which stays as it was; another gesture within the minute asks nothing more,
/// one a minute later reads it again.
#[tokio::test(flavor = "multi_thread")]
async fn a_gesture_reads_a_refused_key_at_once() {
    let dir = tempfile::tempdir().unwrap();
    let engine = engine(dir.path());
    let inner = engine.inner.clone();
    let reads = Arc::new(AtomicUsize::new(0));
    let refused = || Err("HTTP 403: Missing scopes: api.model.read");
    engine.read_models(scripted(
        Arc::clone(&reads),
        vec![
            refused(),
            refused(),
            Ok(vec![listed("claude-opus-6", LATER, None)]),
        ],
    ));
    let until_reads = |n: usize| {
        let reads = Arc::clone(&reads);
        async move {
            let start = std::time::Instant::now();
            while reads.load(Ordering::SeqCst) < n {
                assert!(start.elapsed() < Duration::from_secs(20), "read {n}");
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        }
    };
    until_reads(1).await;
    let start = std::time::Instant::now();
    while !inner.cadence.kept("key").refused {
        assert!(start.elapsed() < Duration::from_secs(20), "kept as refused");
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    let waiting = inner.cadence.kept("key");
    let meta = engine.create();
    engine.set_pick(
        &meta.id,
        alpaa_core::Pick {
            connector: "key".into(),
            model: "claude-opus-5-5".into(),
            effort: None,
            speed: None,
        },
    );
    until_reads(2).await;
    // Its read over (it holds one of the reads at a time until it has told what it found).
    let start = std::time::Instant::now();
    while inner.cadence.reading.available_permits() < 2 {
        assert!(start.elapsed() < Duration::from_secs(20), "its read over");
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    let touched = inner.cadence.kept("key").touched;
    assert!(touched.is_some());
    let after = crate::plans::cadence::Kept {
        touched: None,
        ..inner.cadence.kept("key")
    };
    assert_eq!(after, waiting, "refused again: its wait as it was");
    engine.models_touched("key");
    assert_eq!(
        inner.cadence.kept("key").touched,
        touched,
        "within the minute"
    );
    assert_eq!(reads.load(Ordering::SeqCst), 2);
    // A minute later (its last gesture's read put back by as much).
    let back = touched.unwrap() - 61_000;
    assert!(inner.cadence.touch("key", back));
    engine.models_touched("key");
    until_picker(&engine, &["claude-opus-6"]).await;
    let kept = inner.cadence.kept("key");
    assert!(!kept.refused && kept.failures == 0, "listed: its pace");
    engine.shutdown();
}

/// An OpenAI key none of whose listed models a1pa knows: the settings' pick and a new
/// conversation take the newest it lists of a range the catalog knows, at the catalog's place
/// for it, never a model for completions only, nor a variant before the range's own model.
#[tokio::test(flavor = "multi_thread")]
async fn a_key_of_unknown_models_starts_on_a_general_one() {
    let dir = tempfile::tempdir().unwrap();
    let engine = engine(dir.path());
    let mut openai = key();
    openai.kind = ConnectorKind::OpenaiApi;
    openai.key = Some("sk-one".into());
    engine.set_config(|c| {
        c.connectors[0] = openai;
        c.default_pick = Some(alpaa_core::Pick {
            connector: "key".into(),
            model: "gpt-6-luna".into(),
            effort: None,
            speed: None,
        });
    });
    engine.read_models(scripted(
        Arc::new(AtomicUsize::new(0)),
        vec![Ok(vec![
            listed("gpt-7-luna-instruct", LATER + 3, None),
            listed("gpt-7-luna-mini", LATER + 2, None),
            listed("gpt-7-luna", LATER + 1, None),
            listed("gpt-7-sol", LATER, None),
        ])],
    ));
    until_picker(
        &engine,
        &[
            "gpt-7-luna-instruct",
            "gpt-7-luna-mini",
            "gpt-7-luna",
            "gpt-7-sol",
        ],
    )
    .await;
    let start = std::time::Instant::now();
    while engine.config().default_pick.map(|p| p.model).as_deref() != Some("gpt-7-luna") {
        assert!(start.elapsed() < Duration::from_secs(20), "the pick moved");
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    let meta = engine.create();
    assert_eq!(meta.pick.map(|p| p.model).as_deref(), Some("gpt-7-luna"));
    engine.shutdown();
}

/// A read that answers after its key changed says nothing of the new key: its list never shows
/// for it.
#[tokio::test(flavor = "multi_thread")]
async fn a_list_read_for_a_key_since_changed_is_dropped() {
    let dir = tempfile::tempdir().unwrap();
    let engine = engine(dir.path());
    let inner = engine.inner.clone();
    let reads = Arc::new(AtomicUsize::new(0));
    let go = Arc::new(tokio::sync::Notify::new());
    let (counted, held) = (Arc::clone(&reads), Arc::clone(&go));
    let reader: ModelReader = Arc::new(move |c: &ConnectorConfig| {
        counted.fetch_add(1, Ordering::SeqCst);
        let old = c.key.as_deref() == Some("sk-ant-one");
        let held = Arc::clone(&held);
        Box::pin(async move {
            if !old {
                return Some(Err(ListFailure {
                    refused: true,
                    why: "HTTP 401: invalid x-api-key".to_string(),
                }));
            }
            held.notified().await;
            Some(Ok(Arc::from(vec![listed("claude-opus-6", LATER, None)])))
        })
    });
    inner.models.set(reader).ok();
    let old = tokio::spawn({
        let inner = Arc::clone(&inner);
        async move { inner.read_models_of(key(), Read::Now).await }
    });
    let start = std::time::Instant::now();
    while reads.load(Ordering::SeqCst) == 0 {
        assert!(
            start.elapsed() < Duration::from_secs(20),
            "the old key read"
        );
        tokio::time::sleep(Duration::from_millis(1)).await;
    }
    engine.set_config(|c| c.connectors[0].key = Some("sk-ant-two".into()));
    go.notify_one();
    tokio::time::timeout(Duration::from_secs(20), old)
        .await
        .expect("the old key's read ended in time")
        .unwrap();
    assert_eq!(picker(&engine), CATALOG);
}

/// A restart starts from the list the last run read: the picker shows it, and the key's
/// connector knows what a model only the provider lists can do, before any read of this run.
#[tokio::test(flavor = "multi_thread")]
async fn a_restart_starts_from_the_last_list() {
    let dir = tempfile::tempdir().unwrap();
    let engine = engine(dir.path());
    let mut opus6 = listed("claude-opus-6", LATER, None);
    opus6.context = Some(400_000);
    engine.read_models(scripted(
        Arc::new(AtomicUsize::new(0)),
        vec![Ok(vec![listed("claude-opus-5-5", SEPT, None), opus6])],
    ));
    until_picker(&engine, &["claude-opus-5-5", "claude-opus-6"]).await;
    engine.shutdown();

    let again = engine_with(dir.path(), crate::connect::factory(false));
    assert_eq!(picker(&again), ["claude-opus-5-5", "claude-opus-6"]);
    let provider = again.inner.provider("key").expect("the key's connector");
    assert_eq!(provider.caps("claude-opus-6").context, 400_000);
    again.shutdown();
}

/// Once a key's list is read, a new conversation, a commit message and the goal's reviewer never
/// take a model it no longer lists (the last pick, Haiku 5.5, moves to the key's best listed
/// model), and the switch maps a model only one provider's list knows to the same one on
/// another key that lists it.
#[tokio::test(flavor = "multi_thread")]
async fn what_a_key_no_longer_lists_is_never_picked() {
    let dir = tempfile::tempdir().unwrap();
    let engine = engine_with(dir.path(), crate::connect::factory(false));
    let pick = |connector: &str, model: &str| alpaa_core::Pick {
        connector: connector.into(),
        model: model.into(),
        effort: None,
        speed: None,
    };
    engine.set_config(|c| c.default_pick = Some(pick("key", "claude-haiku-5-5")));
    engine.read_models(scripted(
        Arc::new(AtomicUsize::new(0)),
        vec![Ok(vec![
            listed("claude-opus-6", LATER, None),
            listed("claude-opus-5-5", SEPT, None),
        ])],
    ));
    until_picker(&engine, &["claude-opus-5-5", "claude-opus-6"]).await;

    // The settings' pick moved once the list was read: every interface shows the same.
    let default = engine.config().default_pick.map(|p| p.model);
    assert_eq!(default.as_deref(), Some("claude-opus-5-5"));
    let meta = engine.create();
    assert_eq!(
        meta.pick.map(|p| p.model).as_deref(),
        Some("claude-opus-5-5")
    );
    let models = |picks: Vec<alpaa_core::Pick>| -> Vec<String> {
        picks.into_iter().map(|p| p.model).collect()
    };
    // No light model listed, nor a middle one: the conversation's own model alone.
    let commit = models(engine.inner.commit_picks(Some(&meta.id)));
    assert_eq!(commit, ["claude-opus-5-5"]);
    let judges = models(engine.inner.judge_picks(&meta.id));
    assert_eq!(judges, ["claude-opus-5-5"]);

    // A second key that lists Opus 6 too: the switch keeps it.
    let mut second = key();
    second.id = "key2".into();
    second.key = Some("sk-ant-two".into());
    engine.add_connector(second);
    let list = [listed("claude-opus-6", LATER, None)];
    engine.inner.usage.lock().offer(
        "key2",
        Offer {
            identity: None,
            models: offered(alpaa_connectors::ANTHROPIC, &list),
            commands: Vec::new(),
        },
    );
    let cfg = engine.config();
    let moved =
        crate::chat::switch::moved(&engine.inner, &cfg, &pick("key", "claude-opus-6"), "key2");
    assert_eq!(moved.map(|p| p.model).as_deref(), Some("claude-opus-6"));
    engine.shutdown();
}
