use std::sync::atomic::{AtomicUsize, Ordering};

use super::*;
use crate::config::{ConnectorKind, Paths};
use crate::{Factory, Link, Options};

pub(crate) fn engine(dir: &std::path::Path) -> Engine {
    let factory: Factory = Arc::new(|_: &ConnectorConfig, _: &crate::Build| None);
    let (engine, _rx) = Engine::start_on(
        tokio::runtime::Handle::current(),
        Options {
            paths: Paths::in_dir(dir),
            factory,
            pricer: Arc::new(|_, _| 0),
        },
    );
    engine.add_connector(account());
    engine
}

pub(crate) fn account() -> ConnectorConfig {
    ConnectorConfig {
        id: "acct".into(),
        kind: ConnectorKind::AnthropicAccount,
        name: "Perso".into(),
        key: None,
        base_url: None,
        config_dir: None,
        server: None,
        agent: None,
        cli: None,
        own_models: None,
    }
}

/// A reader that counts its reads and tells one window, `used` and resetting in `resets_in`.
fn reader(reads: Arc<AtomicUsize>, used: f32, resets_in: u64) -> PlanReader {
    Arc::new(move |_: &ConnectorConfig, _: &Paths, _: Duration| {
        reads.fetch_add(1, Ordering::SeqCst);
        Box::pin(async move {
            Some(Ok(PlanLimits {
                plan: Some("max".into()),
                windows: vec![Event::Window {
                    name: "five_hour".into(),
                    used,
                    resets_in: Some(resets_in),
                }],
                offer: None,
                resets: None,
            }))
        })
    })
}

#[tokio::test(flavor = "multi_thread")]
async fn windows_read_at_rest_reach_the_usage_book_once_per_pace() {
    let dir = tempfile::tempdir().unwrap();
    let engine = engine(dir.path());
    let inner = engine.inner.clone();
    let c = account();
    inner.read_plan(&c, cadence::FLOOR).await;
    assert!(
        inner.usage.lock().get("acct").is_none(),
        "no reader given (tests, demos): no CLI is ever started"
    );

    let reads = Arc::new(AtomicUsize::new(0));
    engine.read_plans(reader(reads.clone(), 0.42, 3600));
    engine.read_plans(reader(reads.clone(), 0.99, 60));
    inner.read_plan(&c, cadence::FLOOR).await;
    let view = engine
        .connectors()
        .into_iter()
        .find(|v| v.config.id == "acct");
    let usage = view.map(|v| v.usage).unwrap_or_default();
    assert_eq!(usage.plan.as_deref(), Some("max"));
    let (name, w) = usage.top_window(now_ms()).expect("the window read");
    assert_eq!(
        (name, w.used),
        ("five_hour", 0.42),
        "the first reader stays"
    );
    assert!(w.resets_at.is_some_and(|r| r > now_ms()));

    inner.read_plan(&c, cadence::FLOOR).await;
    assert_eq!(
        reads.load(Ordering::SeqCst),
        1,
        "told lately: not read again"
    );
    inner.read_plan(&c, Duration::ZERO).await;
    assert_eq!(reads.load(Ordering::SeqCst), 2, "asked for now");

    inner.link("acct", Link::Disconnected);
    inner.read_plan(&c, Duration::ZERO).await;
    assert_eq!(
        reads.load(Ordering::SeqCst),
        2,
        "a signed-out account is not read"
    );
}

/// A read whose session its provider revoked signs the account out, though its status file
/// says signed in; it counts as signed in again only once a read works. A read that merely
/// fails (offline) signs nothing out.
#[tokio::test(flavor = "multi_thread")]
async fn a_revoked_session_is_signed_out_until_a_read_works() {
    let dir = tempfile::tempdir().unwrap();
    let engine = engine(dir.path());
    let inner = engine.inner.clone();
    let c = account();
    let answer = Arc::new(std::sync::Mutex::new(Err::<(), &str>("offline")));
    let a = Arc::clone(&answer);
    let reader: PlanReader = Arc::new(move |_: &ConnectorConfig, _: &Paths, _: Duration| {
        let got = *a.lock().unwrap();
        Box::pin(async move {
            Some(match got {
                Ok(()) => Ok(PlanLimits::default()),
                Err(why) => Err(why.to_string()),
            })
        })
    });
    engine.read_plans(reader);
    let link = |inner: &Inner| inner.links.lock().get("acct").copied();

    inner.link("acct", Link::Connected);
    inner.read_plan(&c, Duration::ZERO).await;
    assert_eq!(link(&inner), Some(Link::Connected), "offline says nothing");

    *answer.lock().unwrap() = Err(
        "Codex: Your access token could not be refreshed because your \
        refresh token was revoked. Please log out and sign in again.",
    );
    inner.cadence.forget("acct");
    inner.read_plan(&c, Duration::ZERO).await;
    assert_eq!(link(&inner), Some(Link::Disconnected));
    assert!(!inner.session_works(&c).await);

    *answer.lock().unwrap() = Ok(());
    assert!(inner.session_works(&c).await);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_limit_lasts_until_the_reset_the_account_tells() {
    let dir = tempfile::tempdir().unwrap();
    let engine = engine(dir.path());
    let inner = engine.inner.clone();
    let reads = Arc::new(AtomicUsize::new(0));
    engine.read_plans(reader(reads.clone(), 1.0, 7200));
    // No window known when the limit comes: a guess first, then what the account reads.
    let pick = alpaa_core::Pick {
        connector: "acct".into(),
        model: "opus".into(),
        effort: None,
        speed: None,
    };
    let guess = inner.limit(&pick, crate::limits::Scope::Account, &[]);
    let deadline = tokio::time::Instant::now() + Duration::from_secs(20);
    let until = loop {
        let until = inner.limited("acct");
        if until != Some(guess) {
            break until;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "the account's window never replaced the guess"
        );
        tokio::time::sleep(Duration::from_millis(10)).await;
    };
    assert_eq!(reads.load(Ordering::SeqCst), 1, "read at once");
    let back_in = until.expect("still at its limit") - now_ms();
    assert!(
        (7_100_000..=7_200_000).contains(&back_in),
        "back when the used-up window resets: {back_in} ms"
    );
}

/// A banked reset spent lifts the account's limit at once, even one only its words told
/// (no window to show room).
#[tokio::test(flavor = "multi_thread")]
async fn a_reset_spent_lifts_the_limit_at_once() {
    let dir = tempfile::tempdir().unwrap();
    let engine = engine(dir.path());
    let inner = engine.inner.clone();
    inner.limit(&pick("opus"), crate::limits::Scope::Account, &[]);
    assert!(inner.limited("acct").is_some());
    inner.reset_spent("acct");
    assert_eq!(inner.limited("acct"), None);
}

fn pick(model: &str) -> alpaa_core::Pick {
    alpaa_core::Pick {
        connector: "acct".into(),
        model: model.into(),
        effort: None,
        speed: None,
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn the_same_reset_told_again_is_no_move() {
    let dir = tempfile::tempdir().unwrap();
    let engine = engine(dir.path());
    let inner = engine.inner.clone();
    inner
        .usage
        .lock()
        .window("acct", "five_hour", 1.0, Some(3_600));
    let until = inner.limit(&pick("opus"), crate::limits::Scope::Account, &[]);
    // Read again: the same reset, counted from another second (a second less, as a read a
    // moment later rounds it).
    inner
        .usage
        .lock()
        .window_read("acct", "five_hour", 1.0, Some(3_599));
    inner.relimit("acct");
    assert_eq!(
        inner.limited("acct"),
        Some(until),
        "a move would wake every wait"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_models_limit_keeps_the_reset_its_own_refusal_told() {
    let dir = tempfile::tempdir().unwrap();
    let engine = engine(dir.path());
    let inner = engine.inner.clone();
    // Another refusal's guess on the account, read away meanwhile: it changes nothing here.
    inner.usage.lock().window("acct", "limit", 1.0, Some(60));
    inner.usage.lock().drop_stand_ins("acct", |k| k.is_none());
    let at = now_ms() + 2 * 3_600_000;
    let told = [crate::limits::Told {
        name: "limit".into(),
        used: 1.0,
        resets_at: Some(at),
    }];
    let scope = crate::limits::Scope::Model("gpt-6.1-sol".into());
    let until = inner.limit(&pick("gpt-6.1-sol"), scope, &told);
    assert_eq!(until, at);
    assert_eq!(inner.limited("acct"), None);
    assert_eq!(inner.limited_for(&pick("gpt-6.1-sol")), Some(at));
    assert_eq!(inner.limited_for(&pick("gpt-6.1-terra")), None);
    let u = inner.usage.lock().current("acct");
    assert_eq!(u.windows["limit:gpt-6.1-sol"].resets_at, Some(at));
    assert!(u.top_window(now_ms()).is_none(), "{:?}", u.windows);
    // The model answered after all: its limit and its guess are over.
    inner.unlimit(&pick("gpt-6.1-sol"));
    assert_eq!(inner.limited_for(&pick("gpt-6.1-sol")), None);
    let u = inner.usage.lock().current("acct");
    assert_eq!(u.limit_resets_at(Some("gpt-6.1-sol"), now_ms()), None);
}

// On the paused clock, which the limits' wall clock follows in a test: the reset an hour away
// comes as the test's time reaches it.
#[tokio::test(start_paused = true)]
async fn a_limit_frees_the_model_at_its_reset() {
    let dir = tempfile::tempdir().unwrap();
    let engine = engine(dir.path());
    let inner = engine.inner.clone();
    let told = [crate::limits::Told {
        name: "seven_day_opus".into(),
        used: 1.0,
        resets_at: None,
    }];
    let now = crate::limits::now_ms();
    let window = crate::usage::Window {
        used: 1.0,
        resets_at: Some(now + 3_600_000),
        seen_at: now,
    };
    inner.usage.lock().put("acct", "seven_day_opus", window);
    let scope = crate::limits::Scope::Model("opus".into());
    let until = inner.limit(&pick("opus"), scope, &told);
    assert_eq!(until, now + 3_600_000, "until the window's reset");
    assert!(inner.limited_for(&pick("opus")).is_some());
    assert_eq!(inner.limited_models("acct").len(), 1);
    tokio::time::sleep(Duration::from_secs(3_599)).await;
    assert!(
        inner.limited_for(&pick("opus")).is_some(),
        "still limited a second before its reset"
    );
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert_eq!(inner.limited_for(&pick("opus")), None);
    assert!(
        inner.limited_models("acct").is_empty(),
        "the picker shows it free"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn windows_with_room_lift_a_limit_once_in_a_row() {
    let dir = tempfile::tempdir().unwrap();
    let engine = engine(dir.path());
    let inner = engine.inner.clone();
    let opus = pick("opus");
    let full = |inner: &Inner| {
        inner
            .usage
            .lock()
            .window("acct", "five_hour", 1.0, Some(3_600));
    };
    let room = |inner: &Arc<Inner>| {
        inner
            .usage
            .lock()
            .window_read("acct", "five_hour", 0.2, Some(3_600));
        inner.relimit("acct");
    };
    full(&inner);
    inner.limit(&opus, crate::limits::Scope::Account, &[]);
    room(&inner);
    assert_eq!(inner.limited("acct"), None, "an early reset lifts it");
    // Refused again all the same: those windows did not tell what refused.
    full(&inner);
    inner.limit(&opus, crate::limits::Scope::Account, &[]);
    room(&inner);
    assert!(inner.limited("acct").is_some(), "doubted: until its reset");
    // An answer trusts them again.
    inner.unlimit(&opus);
    full(&inner);
    inner.limit(&opus, crate::limits::Scope::Account, &[]);
    room(&inner);
    assert_eq!(inner.limited("acct"), None);
}
