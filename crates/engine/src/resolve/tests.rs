//! Conflicts resolved on throwaway repositories made by the tests, by a fake provider that keeps
//! both sides of each conflict (and leaves the files it is told to): never a real model or a real
//! repository.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use alpaa_core::{Ask, BoxFuture, CacheCaps, Caps, End, Event, Provider};
use alpaa_git::{ChangeKind, Operation, Probe};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender};

use super::*;
use crate::config::Paths;
use crate::{Options, demo};

/// Keeps both sides of every conflict, ours first, except in a file whose request names `leave`
/// (left unresolved) or `hang` (never answered).
struct Resolver {
    leave: &'static str,
    hang: &'static str,
}

impl Provider for Resolver {
    fn caps(&self, _model: &str) -> Caps {
        Caps {
            vision: false,
            tools: false,
            reasoning: false,
            context: 200_000,
            cache: CacheCaps {
                explicit: false,
                marks: 0,
                lookback: 0,
                ttl_ms: 0,
            },
            concurrency: 4,
            images: alpaa_core::ImageCaps::ANY,
            pdf_bytes: 0,
        }
    }

    fn call(
        &self,
        ask: Ask,
        _events: UnboundedSender<Event>,
        _inbox: UnboundedReceiver<alpaa_core::Input>,
        _stop: CancellationToken,
    ) -> BoxFuture<'static, End> {
        let request = ask
            .blocks
            .last()
            .map(|b| b.text.clone())
            .unwrap_or_default();
        if request.contains(&format!("File: {}\n", self.hang)) {
            return Box::pin(std::future::pending());
        }
        let answer = if request.contains(&format!("File: {}\n", self.leave)) {
            "<unresolved n=\"1\"/>".to_string()
        } else {
            both_sides(&request)
        };
        Box::pin(async move { End::ok(answer) })
    }
}

fn rt() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .expect("runtime")
}

fn engine(
    rt: &tokio::runtime::Runtime,
    dir: &Path,
    leave: &'static str,
    hang: &'static str,
) -> (Engine, UnboundedReceiver<EngineEvent>) {
    let (e, rx) = Engine::start_on(
        rt.handle().clone(),
        Options {
            paths: Paths::in_dir(dir),
            factory: Arc::new(move |_, _| {
                Some(Arc::new(Resolver { leave, hang }) as Arc<dyn alpaa_core::Provider>)
            }),
            pricer: Arc::new(|_, _| 0),
            features: Default::default(),
        },
    );
    e.add_connector(demo::connector());
    (e, rx)
}

/// Git in `dir`, to its end; None where git is missing (the test is skipped) or it failed.
fn git(dir: &Path, args: &[&str]) -> Option<String> {
    alpaa_git::blocking_command()
        .arg("-C")
        .arg(dir)
        .args(args)
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
}

/// A repository on `main` with `files` committed, then a branch `other` changing them one way
/// and `main` the other: the line in the middle of each file differs on both sides.
fn diverged(dir: &Path, files: &[&str]) -> Option<()> {
    git(dir, &["init", "--quiet", "--initial-branch=main"])?;
    // Nothing of the machine's own configuration changes what git does here. Written in one go
    // rather than by a git process each (tens of milliseconds apiece on Windows).
    let mut config = std::fs::OpenOptions::new()
        .append(true)
        .open(dir.join(".git").join("config"))
        .ok()?;
    std::io::Write::write_all(
        &mut config,
        b"[user]\n\tname = Test\n\temail = test@example.com\n\
          [core]\n\tautocrlf = false\n\thooksPath = .git/no-hooks\n\
          [commit]\n\tgpgsign = false\n\
          [merge]\n\tconflictStyle = merge\n\
          [rebase]\n\tautoStash = false\n\tupdateRefs = false\n\
          [rerere]\n\tenabled = false\n\
          [maintenance]\n\tauto = false\n",
    )
    .ok()?;
    let write = |side: &str| {
        for f in files {
            std::fs::write(dir.join(f), format!("top\n{side}\nbottom\n")).ok();
        }
    };
    write("base");
    git(dir, &["add", "--all"])?;
    git(dir, &["commit", "--quiet", "-m", "base"])?;
    git(dir, &["switch", "--quiet", "-c", "other"])?;
    write("theirs");
    git(dir, &["commit", "--quiet", "-am", "theirs"])?;
    git(dir, &["switch", "--quiet", "main"])?;
    write("ours");
    git(dir, &["commit", "--quiet", "-am", "ours"])?;
    Some(())
}

/// A merge of `other` into `main` stopped on its conflicts in `a.txt`, `b.txt` and `c.txt` (made
/// by `diverged`), `n.txt` committed on `main` beside them: what the panel's resolution starts
/// from. Made by git once per test binary, then written as files for each test
/// (`tempfile::Tree`); None without git.
fn merge_stopped(dir: &Path) -> Option<()> {
    static MADE: std::sync::OnceLock<Option<tempfile::Tree>> = std::sync::OnceLock::new();
    let tree = MADE
        .get_or_init(|| {
            let at = tempfile::tempdir().ok()?;
            let dir = at.path();
            diverged(dir, &["a.txt", "b.txt", "c.txt"])?;
            std::fs::write(dir.join("n.txt"), "n\n").ok()?;
            git(dir, &["add", "n.txt"])?;
            git(dir, &["commit", "--quiet", "-m", "n"])?;
            // Stopped on its conflicts: git says it failed.
            if git(dir, &["merge", "--quiet", "other"]).is_some() {
                return None;
            }
            Some(tempfile::Tree::take(dir, dir))
        })
        .as_ref()?;
    tree.put(dir, dir);
    Some(())
}

/// The kinds git sees, by path: the order git lists them in is not the test's.
fn sorted(mut kinds: Vec<(&str, ChangeKind)>) -> Vec<(&str, ChangeKind)> {
    kinds.sort_by_key(|(path, _)| *path);
    kinds
}

/// What the resolution said, until it ended (or 20 s), each update shown to `on` as it came.
fn resolution(
    rt: &tokio::runtime::Runtime,
    rx: &mut UnboundedReceiver<EngineEvent>,
    on: impl Fn(&Resolving),
) -> (Vec<Resolving>, Resolved) {
    rt.block_on(async {
        let mut seen = Vec::new();
        let deadline = tokio::time::Instant::now() + Duration::from_secs(20);
        while let Ok(Some(ev)) = tokio::time::timeout_at(deadline, rx.recv()).await {
            if let EngineEvent::Git {
                update: GitUpdate::Resolve(_, r),
                ..
            } = ev
            {
                if let Resolving::Done(done) = r {
                    return (seen, *done);
                }
                on(&r);
                seen.push(r);
            }
        }
        panic!("no end: {seen:?}")
    })
}

fn continuing(seen: &[Resolving]) -> bool {
    seen.iter().any(|r| matches!(r, Resolving::Continuing(_)))
}

fn read(dir: &Path, file: &str) -> String {
    std::fs::read_to_string(dir.join(file)).unwrap()
}

/// Each file's path and how git sees it.
fn kinds(s: &alpaa_git::Status) -> Vec<(&str, ChangeKind)> {
    s.changes
        .iter()
        .map(|c| (c.path.as_str(), c.kind))
        .collect()
}

fn status(rt: &tokio::runtime::Runtime, dir: &Path) -> alpaa_git::Status {
    match rt.block_on(alpaa_git::probe(dir)) {
        Probe::Repo(s) => s,
        other => panic!("a repository: {other:?}"),
    }
}

/// A merge stopped on conflicts, a file changed and one untracked beside them: each file in
/// conflict resolved by the model, written and added, the merge committed by itself without git's
/// list of conflicts; Undo puts back the merge waiting, its conflicts and their markers, and keeps
/// what the user changed meanwhile, before and after.
#[test]
fn a_merge_is_resolved_continued_and_taken_back() {
    let _heavy = tempfile::heavy();
    let rt = rt();
    let (data, work) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let dir = work.path();
    if merge_stopped(dir).is_none() {
        return;
    }
    std::fs::write(dir.join("n.txt"), "n changed\n").unwrap();
    std::fs::write(dir.join("notes.txt"), "mine\n").unwrap();
    let marked = read(dir, "a.txt");
    let (e, mut rx) = engine(&rt, data.path(), "none", "none");
    e.resolve_conflicts(dir.to_path_buf(), None);
    let (seen, done) = resolution(&rt, &mut rx, |_| {});

    assert!(continuing(&seen), "{seen:?}");
    assert!(
        seen.iter()
            .any(|r| matches!(r, Resolving::File { at: 3, of: 3, .. }))
    );
    assert_eq!(done.files, ["a.txt", "b.txt", "c.txt"]);
    assert_eq!((done.conflicts, done.left.as_slice()), (3, &[][..]));
    assert!(done.pick.is_some());
    assert_eq!(done.continued, Some(Ok(())));
    assert_eq!(read(dir, "a.txt"), "top\nours\ntheirs\nbottom\n");
    let s = status(&rt, dir);
    assert_eq!(s.operation, None);
    assert_eq!(
        sorted(kinds(&s)),
        [
            ("n.txt", ChangeKind::Modified),
            ("notes.txt", ChangeKind::Untracked)
        ]
    );
    let message = git(dir, &["log", "-1", "--format=%B"]).unwrap();
    assert!(!message.contains("Conflicts"), "{message}");

    // The user goes on with a resolved file before taking the resolution back.
    std::fs::write(dir.join("b.txt"), "top\nmine\nbottom\n").unwrap();
    let undo = done.undo.expect("something to take back");
    rt.block_on(alpaa_git::act(dir, &undo)).expect("undo");
    let s = status(&rt, dir);
    assert_eq!(s.operation, Some(Operation::Merge));
    assert_eq!(s.conflicts(), 3);
    assert_eq!(read(dir, "a.txt"), marked);
    assert_eq!(read(dir, "b.txt"), "top\nmine\nbottom\n");
    assert_eq!(read(dir, "n.txt"), "n changed\n");
    assert_eq!(read(dir, "notes.txt"), "mine\n");
    assert_eq!(
        git(dir, &["rev-list", "--count", "--merges", "HEAD"])
            .unwrap()
            .trim(),
        "0"
    );
}

/// A file the model leaves stays in conflict and says so; the other is resolved and added, and
/// the merge waits.
#[test]
fn a_file_left_stays_in_conflict_and_the_merge_waits() {
    let _heavy = tempfile::heavy();
    let rt = rt();
    let (data, work) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let dir = work.path();
    if merge_stopped(dir).is_none() {
        return;
    }
    let (e, mut rx) = engine(&rt, data.path(), "b.txt", "none");
    e.resolve_conflicts(dir.to_path_buf(), None);
    let (seen, done) = resolution(&rt, &mut rx, |_| {});

    assert!(!continuing(&seen), "{seen:?}");
    assert_eq!(done.files, ["a.txt", "c.txt"]);
    assert_eq!(done.left, [("b.txt".to_string(), Left::Unresolved)]);
    assert_eq!(done.continued, None);
    let s = status(&rt, dir);
    assert_eq!(s.operation, Some(Operation::Merge));
    assert_eq!(
        sorted(kinds(&s)),
        [
            ("a.txt", ChangeKind::Modified),
            ("b.txt", ChangeKind::Conflicted),
            ("c.txt", ChangeKind::Modified)
        ]
    );
    assert!(read(dir, "b.txt").contains("<<<<<<<"));
}

/// Stopped while a model thinks about a file, after another was left: what was resolved stays,
/// both others stay in conflict, each saying why, the merge waits, and Undo is offered.
#[test]
fn a_resolution_stopped_keeps_what_it_resolved() {
    let _heavy = tempfile::heavy();
    let rt = rt();
    let (data, work) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let dir = work.path();
    if merge_stopped(dir).is_none() {
        return;
    }
    let (e, mut rx) = engine(&rt, data.path(), "b.txt", "c.txt");
    e.resolve_conflicts(dir.to_path_buf(), None);
    let (seen, done) = resolution(&rt, &mut rx, |r| {
        if matches!(r, Resolving::File { path, .. } if path == "c.txt") {
            e.stop_resolving(dir);
        }
    });

    assert!(!continuing(&seen), "{seen:?}");
    assert!(done.stopped);
    assert_eq!(done.files, ["a.txt"]);
    assert_eq!(
        done.left,
        [
            ("b.txt".to_string(), Left::Unresolved),
            ("c.txt".to_string(), Left::Stopped)
        ]
    );
    assert_eq!(done.continued, None);
    assert!(done.undo.is_some());
    let s = status(&rt, dir);
    assert_eq!(s.operation, Some(Operation::Merge));
    assert_eq!(s.conflicts(), 2);
}

/// A rebase stopped on its conflicts: resolved, then continued to its end, its branch moved;
/// Undo puts the rebase back where it stopped, its branch where it was.
#[test]
fn a_rebase_is_resolved_and_continued() {
    let _heavy = tempfile::heavy();
    let rt = rt();
    let (data, work) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let dir = work.path();
    if diverged(dir, &["a.txt"]).is_none() {
        return;
    }
    let before = git(dir, &["rev-parse", "main"]).unwrap();
    assert!(
        git(dir, &["rebase", "--quiet", "other"]).is_none(),
        "conflicts"
    );
    let (e, mut rx) = engine(&rt, data.path(), "none", "none");
    e.resolve_conflicts(dir.to_path_buf(), None);
    let (_, done) = resolution(&rt, &mut rx, |_| {});

    assert_eq!(done.continued, Some(Ok(())));
    let s = status(&rt, dir);
    assert_eq!(s.operation, None);
    assert_eq!(s.head, alpaa_git::Head::Branch("main".into()));
    // Replayed on theirs: their side first in the file, then ours.
    assert_eq!(read(dir, "a.txt"), "top\ntheirs\nours\nbottom\n");

    rt.block_on(alpaa_git::act(dir, &done.undo.expect("undo")))
        .expect("undo");
    let s = status(&rt, dir);
    assert_eq!(s.operation, Some(Operation::Rebase));
    assert_eq!(s.conflicts(), 1);
    assert_eq!(git(dir, &["rev-parse", "main"]).unwrap(), before);
}
