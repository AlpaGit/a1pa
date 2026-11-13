//! A repository weighed by the engine, on a temporary folder: no network, no provider.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use alpaa_core::Kind;
use alpaa_memory::NewMsg;
use tokio::sync::mpsc::UnboundedReceiver;

use super::*;
use crate::config::Paths;
use crate::git::Op;
use crate::{Engine, EngineEvent, Options};

/// `git args` in `dir`, quietly; false when it did not go through (the test is skipped without
/// git).
fn git(dir: &Path, args: &[&str]) -> bool {
    std::process::Command::new("git")
        .args(["-c", "user.name=t", "-c", "user.email=t@example.invalid"])
        .args(args)
        .current_dir(dir)
        .output()
        .is_ok_and(|o| o.status.success())
}

/// A file of `bytes`, made at once (its length set, nothing written).
fn sized(path: &Path, bytes: u64) {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).unwrap();
    }
    std::fs::File::create(path)
        .and_then(|f| f.set_len(bytes))
        .unwrap();
}

/// The next event `f` keeps, 20 s at most.
async fn next<T>(
    events: &mut UnboundedReceiver<EngineEvent>,
    f: impl Fn(EngineEvent) -> Option<T>,
) -> T {
    let wait = async {
        loop {
            if let Some(t) = events.recv().await.and_then(&f) {
                return t;
            }
        }
    };
    tokio::time::timeout(Duration::from_secs(20), wait)
        .await
        .expect("in time")
}

/// The weighing told for the repository at `repo`.
async fn weighed(events: &mut UnboundedReceiver<EngineEvent>, repo: &Path) -> Weighed {
    next(events, |e| match e {
        EngineEvent::Git {
            folder,
            update: crate::git::GitUpdate::Weighed(w),
        } if folder == repo => Some(w),
        _ => None,
    })
    .await
}

/// A heavy entry is said to come from the conversation one of whose calls names it, never from
/// one that only says a word of its name ("cargo run" is no `run/`). Put aside past its Undo's
/// time, it goes on to the system's trash at the next look, and its row goes.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_heavy_entry_names_its_conversation_and_goes_to_the_trash() {
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path().join("shop");
    std::fs::create_dir_all(&repo).unwrap();
    std::fs::write(repo.join("a.txt"), "a\n").unwrap();
    let ok = git(&repo, &["init", "-q", "-b", "main"])
        && git(&repo, &["add", "-A"])
        && git(&repo, &["commit", "-q", "-m", "init"]);
    if !ok {
        return;
    }
    let (engine, mut events) = Engine::start_on(
        tokio::runtime::Handle::current(),
        Options {
            paths: Paths::in_dir(&dir.path().join("data")),
            factory: Arc::new(|_, _| None),
            pricer: Arc::new(|_, _| 0),
            features: Default::default(),
        },
    );
    let maker = engine.create_in(vec![repo.clone()]);
    let other = engine.create_in(vec![repo.clone()]);
    engine.seed(
        &maker.id,
        vec![NewMsg::new(
            Kind::Tool,
            "Bash {\"command\":\"tar czf evidence.tar.gz .cache\"}",
        )],
    );
    engine.seed(
        &other.id,
        vec![NewMsg::new(Kind::Tool, "Bash {\"command\":\"cargo run\"}")],
    );
    for _ in 0..2 {
        next(&mut events, |e| {
            matches!(e, EngineEvent::Logged { .. }).then_some(())
        })
        .await;
    }
    sized(&repo.join("evidence.tar.gz"), 2 << 20);
    sized(&repo.join("run/dump.sql"), 3 << 20);

    engine.git(repo.clone(), None);
    let w = weighed(&mut events, &repo).await;
    let rows: Vec<(&str, Option<&str>)> = w
        .rows
        .iter()
        .map(|l| (l.heavy.path.as_str(), l.by.as_deref()))
        .collect();
    assert_eq!(
        rows,
        vec![("run/", None), ("evidence.tar.gz", Some(maker.id.as_str()))]
    );

    // Put aside by a run long gone: past its Undo and the wait a look leaves to that run.
    let stamp = (chrono::Utc::now().timestamp_millis() as u64)
        .saturating_sub(UNDO_FOR.as_millis() as u64 + 3_600_000);
    engine.git(
        repo.clone(),
        Some(Op::SetAside {
            path: "evidence.tar.gz".into(),
            stamp,
        }),
    );
    let w = weighed(&mut events, &repo).await;
    assert_eq!(w.rows.len(), 1, "{w:?}");
    assert!(
        alpaa_git::left_aside(&repo, true).await.is_empty(),
        "sent on"
    );
    tokio::task::spawn_blocking(move || engine.shutdown())
        .await
        .unwrap();
}

/// An entry a1pa left aside goes on to the system's trash at a later look, never while a send
/// holds where the repository's entries wait (it is counted meanwhile); restored from there to
/// where it waited, however long after, it goes back where it came from.
#[tokio::test(flavor = "current_thread")]
async fn a_late_entry_is_sent_and_one_restored_goes_home() {
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path().join("shop");
    std::fs::create_dir_all(&repo).unwrap();
    if !git(&repo, &["init", "-q"]) {
        return;
    }
    sized(&repo.join("run/dump.sql"), 10);
    let stamp = (chrono::Utc::now().timestamp_millis() as u64)
        .saturating_sub(UNDO_FOR.as_millis() as u64 + 3_600_000);
    let aside = Op::SetAside {
        path: "run/".into(),
        stamp,
    };
    alpaa_git::act(&repo, &aside).await.unwrap();
    let waiting = trash::Lock::default();
    let sweep = || trash::sweep(&repo, chrono::Utc::now().timestamp(), Arc::clone(&waiting));
    let sending = waiting.lock().await;
    assert_eq!(sweep().await, (1, 10), "counted while a send runs");
    drop(sending);
    assert_eq!(sweep().await, (0, 0), "sent");
    // A later look takes its empty folder away; the user restores it from the system's trash.
    assert!(alpaa_git::left_aside(&repo, true).await.is_empty());
    let at = alpaa_git::trash_dir(&repo).await.unwrap();
    sized(&at.join(stamp.to_string()).join("run/dump.sql"), 10);
    assert_eq!(sweep().await, (0, 0));
    assert!(repo.join("run/dump.sql").exists(), "home again");
    assert!(alpaa_git::left_aside(&repo, true).await.is_empty());
}

/// A call names an entry only as a path: from the root or with the root before it, written on
/// any system; a name with no dot at the root only with `./` or `.\` before it or, a folder, a
/// separator after it; never inside a longer name, at the end of another path, before a JSON
/// escape, nor a file with a path going on past it.
#[test]
fn a_call_names_an_entry_only_as_a_path() {
    use super::proof::Needle;
    let root = std::path::Path::new(r"D:\w\shop");
    let run = Needle::of(root, "run/");
    for t in [
        "ls run/",
        "rm -r ./run",
        r#"du "run\\a.sql""#,
        r"cat D:\w\shop\run",
        r#"x="D:/w/shop/run""#,
    ] {
        assert!(run.in_text(t), "{t}");
    }
    for t in [
        "cargo run",
        r#"{"command":"cargo build\ncargo run\n"}"#,
        "rerun/",
        "/tmp/run/x",
        "run.sh",
    ] {
        assert!(!run.in_text(t), "{t}");
    }
    let core = Needle::of(root, "core");
    assert!(core.in_text("rm ./core") && core.in_text(r"del .\core"));
    assert!(!core.in_text("git log -- core") && !core.in_text("cat ./core/src/lib.rs"));
    assert!(run.in_text(r"rmdir .\run"));
    let tar = Needle::of(root, ".cache/evidence.tar.gz");
    assert!(tar.in_text(r#"{"command":"tar czf .cache/evidence.tar.gz traces/\n"}"#));
    assert!(!tar.in_text("ls ~/.cache/evidence.tar.gz"));
}
