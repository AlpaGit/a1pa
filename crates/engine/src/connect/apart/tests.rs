//! A login apart, its CLI's login played by a test (`Aparts::fake`): no CLI is started.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use alpaa_connectors::Offer;
use alpaa_core::Event;
use futures::FutureExt;

use super::*;
use crate::config::Paths;
use crate::connect::{PlanLimits, PlanReader};
use crate::plans::tests::{account, engine};

/// An engine whose account `acct` follows its CLI's sign-in (its folder is the CLI's own), and
/// that folder.
fn following(dir: &Path) -> (Engine, PathBuf) {
    crate::tests_without_disk_flush();
    let engine = engine(dir);
    // Claude Code's own folder in the test's home: never the user's (`Paths::in_dir`).
    let cli = default_account_dir(ConnectorKind::AnthropicAccount, &engine.inner.paths)
        .expect("the test's home");
    let dir = cli.clone();
    engine.inner.set_config(move |cfg| {
        if let Some(c) = cfg.connectors.iter_mut().find(|c| c.id == "acct") {
            c.config_dir = Some(dir);
        }
    });
    (engine, cli)
}

fn folder_of(engine: &Engine) -> Option<PathBuf> {
    engine
        .config()
        .connector("acct")
        .and_then(|c| c.config_dir.clone())
}

/// Waits for `what`, 20 s at most.
async fn until(what: &str, mut ok: impl FnMut() -> bool) {
    let end = tokio::time::Instant::now() + Duration::from_secs(20);
    while !ok() {
        assert!(tokio::time::Instant::now() < end, "waited for {what}");
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
}

/// A read of the account signed in as `who`, its window `used`.
fn limits(who: &str, used: f32) -> PlanLimits {
    PlanLimits {
        plan: Some("max".into()),
        windows: vec![Event::Window {
            name: "five_hour".into(),
            used,
            resets_in: Some(3_600),
        }],
        offer: Some(Offer {
            identity: Some(who.into()),
            ..Default::default()
        }),
        resets: None,
    }
}

/// The login starts in a folder made for it, empty, never one an earlier login left signed in;
/// the account takes it only once the login ended signed in: one given up changes nothing and
/// leaves nothing.
#[tokio::test(flavor = "multi_thread")]
async fn a_login_apart_takes_only_a_fresh_folder_it_signed_in() {
    let dir = tempfile::tempdir().unwrap();
    let (engine, cli) = following(dir.path());
    let accounts = Paths::in_dir(dir.path()).accounts();
    let left = accounts.join("acct.1");
    std::fs::create_dir_all(&left).unwrap();
    std::fs::write(left.join(".credentials.json"), "{}").unwrap();
    let ends = Arc::new(Mutex::new(vec![Ended::NotSignedIn, Ended::SignedIn]));
    let given = Arc::new(Mutex::new(Vec::new()));
    let (e, g) = (Arc::clone(&ends), Arc::clone(&given));
    let fake: FakeLogin = Arc::new(move |there: ConnectorConfig| {
        let d = there.config_dir.expect("a folder made for it");
        // Empty but for its mark.
        let empty = std::fs::read_dir(&d)
            .unwrap()
            .all(|e| e.unwrap().file_name() == super::folders::UNTAKEN);
        g.lock().unwrap().push((d, empty));
        let end = e.lock().unwrap().remove(0);
        async move { end }.boxed()
    });
    assert!(engine.inner.aparts.fake.set(fake).is_ok());

    engine.sign_in_apart("acct");
    until("the login given up", || !engine.inner.aparts.runs("acct")).await;
    let fresh = accounts.join("acct.2");
    assert_eq!(given.lock().unwrap()[0], (fresh.clone(), true));
    assert_eq!(folder_of(&engine), Some(cli), "given up: nothing changes");
    assert!(!fresh.exists(), "nor is anything left");
    assert!(left.join(".credentials.json").exists());

    engine.sign_in_apart("acct");
    until("the login signed in", || !engine.inner.aparts.runs("acct")).await;
    assert_eq!(given.lock().unwrap()[1], (fresh.clone(), true));
    assert!(
        !fresh.join(super::folders::UNTAKEN).exists(),
        "taken, unmarked"
    );
    assert_eq!(folder_of(&engine), Some(fresh));
}

/// Signing an account in again always runs its login, in its own folder, whatever its status
/// file says (a revoked session still reads as signed in there), and it counts as connected
/// only once that login ended signed in.
#[tokio::test(flavor = "multi_thread")]
async fn signing_in_again_always_runs_the_login_in_its_own_folder() {
    let dir = tempfile::tempdir().unwrap();
    crate::tests_without_disk_flush();
    let engine = engine(dir.path());
    engine.inner.link("acct", Link::Disconnected);
    let given = Arc::new(Mutex::new(Vec::new()));
    let g = Arc::clone(&given);
    let fake: FakeLogin = Arc::new(move |there: ConnectorConfig| {
        g.lock().unwrap().push(there.config_dir);
        async { Ended::SignedIn }.boxed()
    });
    assert!(engine.inner.aparts.fake.set(fake).is_ok());

    engine.login(account());
    until("the login", || !given.lock().unwrap().is_empty()).await;
    until("its end", || !engine.inner.aparts.runs("acct")).await;
    assert_eq!(*given.lock().unwrap(), [None], "its own folder, unmoved");
    assert_eq!(folder_of(&engine), None);
    let link = engine.inner.links.lock().get("acct").copied();
    assert_eq!(link, Some(Link::Connected));
}

/// Two gestures start one login, said under way in the account's view. The account removed
/// meanwhile takes nothing of it, even once its id is given again, and its folder goes.
#[tokio::test(flavor = "multi_thread")]
async fn one_login_apart_per_account_and_a_late_one_takes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let (engine, _) = following(dir.path());
    let calls = Arc::new(AtomicUsize::new(0));
    let started = Arc::new(tokio::sync::Notify::new());
    let go = Arc::new(tokio::sync::Notify::new());
    let given = Arc::new(Mutex::new(None));
    let (n, s, g, f) = (
        Arc::clone(&calls),
        Arc::clone(&started),
        Arc::clone(&go),
        Arc::clone(&given),
    );
    let fake: FakeLogin = Arc::new(move |there: ConnectorConfig| {
        n.fetch_add(1, Ordering::SeqCst);
        *f.lock().unwrap() = there.config_dir;
        s.notify_one();
        let g = Arc::clone(&g);
        async move {
            g.notified().await;
            Ended::SignedIn
        }
        .boxed()
    });
    assert!(engine.inner.aparts.fake.set(fake).is_ok());
    let apart = |engine: &Engine| {
        engine
            .connectors()
            .iter()
            .any(|v| v.config.id == "acct" && v.apart)
    };

    engine.sign_in_apart("acct");
    engine.sign_in_apart("acct");
    tokio::time::timeout(Duration::from_secs(20), started.notified())
        .await
        .expect("the login starts");
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    assert!(apart(&engine));

    engine.remove_connector("acct");
    engine.add_connector(account());
    go.notify_one();
    let made = given.lock().unwrap().clone().expect("its folder");
    until("the late login's folder to go", || !made.exists()).await;
    assert_eq!(
        folder_of(&engine),
        None,
        "the new account keeps its own folder"
    );
    assert!(!apart(&engine));
    assert_eq!(calls.load(Ordering::SeqCst), 1);
}

/// Once the account signed in apart, a read of the sign-in it left that ends later records
/// nothing, and the new sign-in is read at once though the last read failed and would wait.
#[tokio::test(flavor = "multi_thread")]
async fn the_sign_in_left_tells_nothing_and_the_new_one_is_read_at_once() {
    let dir = tempfile::tempdir().unwrap();
    let (engine, cli) = following(dir.path());
    let (started, release) = (
        Arc::new(tokio::sync::Notify::new()),
        Arc::new(tokio::sync::Notify::new()),
    );
    let old_reads = Arc::new(AtomicUsize::new(0));
    let (s, r, o) = (
        Arc::clone(&started),
        Arc::clone(&release),
        Arc::clone(&old_reads),
    );
    // The CLI's folder (the sign-in left) answers its first read late, as a spent account, and
    // fails the next at once; the new folder answers as another account.
    let reader: PlanReader = Arc::new(move |c: &ConnectorConfig, _: &Paths, _: Duration| {
        let old = c.config_dir.as_deref() == Some(cli.as_path());
        let n = if old {
            o.fetch_add(1, Ordering::SeqCst)
        } else {
            0
        };
        let (s, r) = (Arc::clone(&s), Arc::clone(&r));
        Box::pin(async move {
            match (old, n) {
                (true, 0) => {
                    s.notify_one();
                    r.notified().await;
                    Some(Ok(limits("perso@exemple.fr", 1.0)))
                }
                (true, _) => Some(Err("offline".into())),
                (false, _) => Some(Ok(limits("travail@exemple.fr", 0.1))),
            }
        })
    });
    assert!(engine.inner.plans.set(reader).is_ok());
    let fake: FakeLogin = Arc::new(|_| async { Ended::SignedIn }.boxed());
    assert!(engine.inner.aparts.fake.set(fake).is_ok());
    let before = engine.config().connector("acct").cloned().unwrap();

    let (inner, c) = (Arc::clone(&engine.inner), before.clone());
    let late = tokio::spawn(async move { inner.read_plan(&c, Duration::ZERO).await });
    tokio::time::timeout(Duration::from_secs(20), started.notified())
        .await
        .expect("the late read starts");
    engine.inner.read_plan(&before, Duration::ZERO).await;
    let now = crate::limits::now_ms();
    assert!(
        !engine.inner.cadence.may_read("acct", now, 0),
        "a failed read waits"
    );

    engine.sign_in_apart("acct");
    until("the login apart", || !engine.inner.aparts.runs("acct")).await;
    release.notify_one();
    late.await.unwrap();

    let view = engine
        .connectors()
        .into_iter()
        .find(|v| v.config.id == "acct");
    let usage = view.map(|v| v.usage).unwrap_or_default();
    assert_eq!(usage.identity.as_deref(), Some("travail@exemple.fr"));
    let (_, w) = usage.top_window(now).expect("the new sign-in's window");
    assert_eq!(w.used, 0.1);
    assert_eq!(old_reads.load(Ordering::SeqCst), 2);
}
