//! Git with no gesture through the engine, on throwaway repositories with a bare remote made by
//! the tests: a commit synced, its conflicts resolved by a fake model and a binary kept both ways;
//! a hook's no sent back to the agent of the conversation. Never a real model or remote.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use alpaa_core::{Ask, BoxFuture, CacheCaps, Caps, End, Event, Mode, Pick, Provider};
use alpaa_git::Op;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender};
use tokio_util::sync::CancellationToken;

use super::*;
use crate::config::Paths;
use crate::git::GitUpdate;
use crate::{Engine, EngineEvent, Options, demo};

#[path = "integrate_tests.rs"]
mod integrate;

/// An agent of code that keeps both sides of every conflict it is asked about, and answers
/// anything else in a word.
struct Agent;

impl Provider for Agent {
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
            images: alpaa_core::ImageCaps::ANY,
            pdf_bytes: 0,
        }
    }

    fn modes(&self, _model: &str) -> &'static [Mode] {
        &Mode::ALL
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
        let answer = match request.contains("File: ") {
            true => crate::resolve::both_sides(&request),
            false => "Fixed.".to_string(),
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

fn engine(rt: &tokio::runtime::Runtime, dir: &Path) -> (Engine, UnboundedReceiver<EngineEvent>) {
    engine_with(rt, dir, Arc::new(Agent))
}

/// The same, its every connector answered by `model`.
fn engine_with(
    rt: &tokio::runtime::Runtime,
    dir: &Path,
    model: Arc<dyn Provider>,
) -> (Engine, UnboundedReceiver<EngineEvent>) {
    let (e, rx) = Engine::start_on(
        rt.handle().clone(),
        Options {
            paths: Paths::in_dir(dir),
            factory: Arc::new(move |_, _| Some(Arc::clone(&model))),
            pricer: Arc::new(|_, _| 0),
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

/// Nothing of the machine's own configuration changes what git does in `dir`.
fn configure(dir: &Path) -> Option<()> {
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
          [pull]\n\trebase = false\n\
          [rerere]\n\tenabled = false\n\
          [maintenance]\n\tauto = false\n",
    )
    .ok()
}

/// A bare remote in `dir/remote.git`, `dir/work` on `main` following it with `a.txt` and
/// `logo.png` pushed, and someone else's change to both pushed since from `dir/other`: `work`
/// then changes them its own way (not committed yet). Made by git once per test binary, then
/// written as files for each test (`tempfile::Tree`); None without git.
fn apart(dir: &Path) -> Option<std::path::PathBuf> {
    static MADE: std::sync::OnceLock<Option<tempfile::Tree>> = std::sync::OnceLock::new();
    let tree = MADE
        .get_or_init(|| {
            let at = tempfile::tempdir().ok()?;
            make_apart(at.path())?;
            Some(tempfile::Tree::take(at.path(), at.path()))
        })
        .as_ref()?;
    tree.put(dir, dir);
    Some(dir.join("work"))
}

/// What `apart` starts from, made by git in `dir`.
fn make_apart(dir: &Path) -> Option<()> {
    let (remote, work, other) = (dir.join("remote.git"), dir.join("work"), dir.join("other"));
    git(
        dir,
        &[
            "init",
            "--quiet",
            "--bare",
            "--initial-branch=main",
            "remote.git",
        ],
    )?;
    // Git's own upkeep never runs after a push here, nor a `gc --auto` for each push it receives
    // (a process more each time).
    let mut bare = std::fs::OpenOptions::new()
        .append(true)
        .open(remote.join("config"))
        .ok()?;
    std::io::Write::write_all(
        &mut bare,
        b"[maintenance]\n\tauto = false\n[receive]\n\tautogc = false\n",
    )
    .ok()?;
    git(dir, &["init", "--quiet", "--initial-branch=main", "work"])?;
    configure(&work)?;
    git(
        &work,
        &["remote", "add", "origin", &remote.to_string_lossy()],
    )?;
    let write = |at: &Path, side: &str| {
        std::fs::write(at.join("a.txt"), format!("top\n{side}\nbottom\n")).ok();
        std::fs::write(at.join("logo.png"), format!("\0{side}")).ok();
    };
    write(&work, "base");
    git(&work, &["add", "--all"])?;
    git(&work, &["commit", "--quiet", "-m", "base"])?;
    git(&work, &["push", "--quiet", "-u", "origin", "main"])?;
    git(
        dir,
        // Line endings as written from its first checkout on, before `configure` says so.
        &[
            "clone",
            "--quiet",
            "--config",
            "core.autocrlf=false",
            &remote.to_string_lossy(),
            "other",
        ],
    )?;
    configure(&other)?;
    write(&other, "theirs");
    git(&other, &["commit", "--quiet", "-am", "theirs"])?;
    git(&other, &["push", "--quiet"])?;
    write(&work, "ours");
    Some(())
}

/// Waits (20 s at most) until what follows in the engine is done, its git there ended: the
/// folders of the test may go then.
fn settled(rt: &tokio::runtime::Runtime, e: &Engine, id: &str) {
    rt.block_on(async {
        let start = std::time::Instant::now();
        while !e.tests_settled(id) {
            assert!(start.elapsed() < Duration::from_secs(20), "its git ends");
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    });
}

/// The sync's end, and the line every interface was told (or 20 s).
fn ended(
    rt: &tokio::runtime::Runtime,
    rx: &mut UnboundedReceiver<EngineEvent>,
) -> (Arc<SyncEnd>, Option<(Vec<String>, SyncSaid)>) {
    rt.block_on(async {
        let mut end = None;
        let deadline = tokio::time::Instant::now() + Duration::from_secs(20);
        while let Ok(Some(ev)) = tokio::time::timeout_at(deadline, rx.recv()).await {
            match ev {
                EngineEvent::Git {
                    update: GitUpdate::Sync(Syncing::Done(done)),
                    ..
                } => end = Some(done),
                EngineEvent::Synced { ids, said } => {
                    if let Some(end) = end {
                        return (end, Some((ids, said)));
                    }
                }
                _ => {}
            }
        }
        (end.expect("a sync's end"), None)
    })
}

/// A commit made from the panel, with the remote gone ahead on the same lines and the same
/// binary: the merge's text conflict resolved by the model, the binary kept both ways, the merge
/// pushed; the conversations in the repository are told, and Undo is offered.
#[test]
fn a_commit_is_synced_its_conflicts_settled_and_pushed() {
    let _heavy = tempfile::heavy();
    let rt = rt();
    let (data, repos) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let Some(work) = apart(repos.path()) else {
        return;
    };
    let (e, mut rx) = engine(&rt, data.path());
    let chat = e.create_in(vec![work.clone()]);
    // The panel looks, then commits.
    e.git(work.clone(), None);
    rt.block_on(async {
        let deadline = tokio::time::Instant::now() + Duration::from_secs(20);
        while let Ok(Some(ev)) = tokio::time::timeout_at(deadline, rx.recv()).await {
            if matches!(
                ev,
                EngineEvent::Git {
                    update: GitUpdate::Probe(_),
                    ..
                }
            ) {
                break;
            }
        }
    });
    e.git_by(
        work.clone(),
        Some(Op::Commit("ours".into())),
        Some(chat.id.clone()),
    );
    let (end, told) = ended(&rt, &mut rx);

    assert_eq!(end.resolved, ["a.txt"]);
    // The resolved file opens against HEAD before the sync: the commit the merge was made on.
    assert_eq!(
        end.before.as_deref().map(str::trim),
        git(&work, &["rev-parse", "HEAD^1"])
            .as_deref()
            .map(str::trim)
    );
    assert!(end.before.is_some());
    assert_eq!(
        end.both,
        [("logo.png".to_string(), Some("logo.origin.png".to_string()))]
    );
    assert_eq!(
        end.said,
        SyncSaid::Synced {
            integrated: true,
            pushed: true,
            published: false,
            resolved: 1,
            both: vec!["logo.png".into()],
            kept: Vec::new(),
        }
    );
    assert!(end.undo.is_some());
    assert_eq!(
        std::fs::read_to_string(work.join("a.txt")).unwrap(),
        "top\nours\ntheirs\nbottom\n"
    );
    let remote = repos.path().join("remote.git");
    assert_eq!(
        git(&remote, &["rev-parse", "main"]),
        git(&work, &["rev-parse", "HEAD"])
    );
    let (ids, said) = told.expect("told to every interface");
    assert_eq!((ids, said), (vec![chat.id.clone()], end.said.clone()));
    settled(&rt, &e, &chat.id);
}

/// The remote's pre-push hook... the user's own, here: it says no. The sync takes nothing
/// halfway, and the conversation whose commit it followed hears it from a1pa, as the user's
/// message, for its agent to fix and commit again.
#[test]
fn a_hook_that_says_no_goes_back_to_the_agent() {
    let _heavy = tempfile::heavy();
    let rt = rt();
    let (data, repos) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let Some(work) = apart(repos.path()) else {
        return;
    };
    // Nothing to resolve: only our own file changes.
    git(&work, &["checkout", "--", "a.txt", "logo.png"]).unwrap();
    std::fs::write(work.join("b.txt"), "b\n").unwrap();
    let hooks = work.join(".git").join("no-hooks");
    std::fs::create_dir_all(&hooks).unwrap();
    std::fs::write(
        hooks.join("pre-push"),
        "#!/bin/sh\necho 'lint: two errors' >&2\nexit 1\n",
    )
    .unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(
            hooks.join("pre-push"),
            std::fs::Permissions::from_mode(0o755),
        )
        .unwrap();
    }
    let (e, mut rx) = engine(&rt, data.path());
    let chat = e.create_in(vec![work.clone()]);
    e.set_pick(
        &chat.id,
        Pick {
            connector: "demo".into(),
            model: demo::MODEL.into(),
            effort: None,
            speed: None,
        },
    );
    e.git(work.clone(), None);
    rt.block_on(async {
        let deadline = tokio::time::Instant::now() + Duration::from_secs(20);
        while let Ok(Some(ev)) = tokio::time::timeout_at(deadline, rx.recv()).await {
            if matches!(
                ev,
                EngineEvent::Git {
                    update: GitUpdate::Probe(_),
                    ..
                }
            ) {
                break;
            }
        }
    });
    e.git_by(
        work.clone(),
        Some(Op::Commit("b".into())),
        Some(chat.id.clone()),
    );
    // The sync's end and the message to the agent, in whichever order they come.
    let (end, heard) = rt.block_on(async {
        let (mut end, mut heard) = (None, false);
        let deadline = tokio::time::Instant::now() + Duration::from_secs(20);
        while end.is_none() || !heard {
            let Ok(Some(ev)) = tokio::time::timeout_at(deadline, rx.recv()).await else {
                break;
            };
            match ev {
                EngineEvent::Git {
                    update: GitUpdate::Sync(Syncing::Done(done)),
                    ..
                } => end = Some(done),
                EngineEvent::Logged { id, roots } if id == chat.id => {
                    heard |= roots.iter().any(|r| {
                        r.kind == alpaa_core::Kind::User && r.text.contains("lint: two errors")
                    });
                }
                _ => {}
            }
        }
        (end.expect("a sync's end"), heard)
    });
    assert_eq!(
        end.said,
        SyncSaid::Hook {
            hook: "pre-push".into(),
            sent: true
        }
    );
    assert!(
        end.words
            .as_deref()
            .is_some_and(|w| w.contains("lint: two errors"))
    );
    assert!(heard, "the agent was told what the hook said");
    settled(&rt, &e, &chat.id);
}

/// Writes the note of a sync cut short in `work`'s repository (top `root`) halfway through its
/// merge: the reference HEAD was kept under, and what the merge left (`alpaa_git::record`).
fn cut_short_at(rt: &tokio::runtime::Runtime, e: &Engine, work: &Path, root: &Path, kept: &str) {
    let record = rt
        .block_on(alpaa_git::record(work))
        .unwrap()
        .expect("a merge under way");
    let mut note = kept.as_bytes().to_vec();
    note.push(b'\n');
    note.extend(record.to_bytes());
    let at = e.inner.sync_note(root);
    std::fs::create_dir_all(at.parent().unwrap()).unwrap();
    std::fs::write(&at, note).unwrap();
}

/// A sync a1pa's closing cut short in the middle of its merge, conflicts and all: the next look
/// takes it up again. Nothing stays halfway and nothing is lost: the merge is taken back, a file
/// someone changed and staged meanwhile kept as it was (a plain abort would reset it), and the
/// sync then waits on that change. Cut short again with a conflict resolved by hand, the merge
/// stays as it is, said, with no Undo, and nothing tries again until the user gives it up.
#[test]
fn a_sync_cut_short_is_taken_up_again() {
    let _heavy = tempfile::heavy();
    let rt = rt();
    let (data, repos) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let Some(work) = apart(repos.path()) else {
        return;
    };
    std::fs::write(work.join("b.txt"), "b\n").unwrap();
    git(&work, &["add", "--all"]).unwrap();
    git(&work, &["commit", "--quiet", "-m", "ours"]).unwrap();
    let kept = alpaa_git::kept_ref(1);
    git(&work, &["update-ref", &kept, "HEAD"]).unwrap();
    git(&work, &["fetch", "--quiet"]).unwrap();
    assert!(
        git(&work, &["merge", "--quiet", "origin/main"]).is_none(),
        "conflicts"
    );
    let (e, mut rx) = engine(&rt, data.path());
    // A conversation in it hears how it ended.
    let chat = e.create_in(vec![work.clone()]);
    let root = std::path::PathBuf::from(
        git(&work, &["rev-parse", "--show-toplevel"])
            .unwrap()
            .trim(),
    );
    cut_short_at(&rt, &e, &work, &root, &kept);
    // Someone's editor writes to a file of the branch, staged, meanwhile.
    std::fs::write(work.join("b.txt"), "being written\n").unwrap();
    git(&work, &["add", "b.txt"]).unwrap();
    let note = e.inner.sync_note(&root);

    e.git(work.clone(), None);
    let (end, _) = ended(&rt, &mut rx);
    assert_eq!(end.said, SyncSaid::Changes);
    assert!(!note.exists(), "no longer under way");
    assert!(!work.join(".git").join("MERGE_HEAD").exists(), "taken back");
    assert_eq!(
        git(&work, &["rev-parse", "HEAD"]),
        git(&work, &["rev-parse", &kept])
    );
    assert_eq!(
        std::fs::read_to_string(work.join("b.txt")).unwrap(),
        "being written\n"
    );
    assert_eq!(
        git(&work, &["diff", "--cached", "--name-only"]).as_deref(),
        Some("b.txt\n")
    );

    // Again, a conflict resolved by hand meanwhile: the merge stays. (The staged change goes
    // first: a merge starts from a clean index. HEAD stays where the sync kept it, so nothing
    // new waits to go once the merge is given up.)
    git(&work, &["reset", "--quiet", "--hard"]).unwrap();
    assert!(git(&work, &["merge", "--quiet", "origin/main"]).is_none());
    cut_short_at(&rt, &e, &work, &root, &kept);
    std::fs::write(work.join("a.txt"), "top\nby hand\nbottom\n").unwrap();
    e.git(work.clone(), None);
    let (end, _) = ended(&rt, &mut rx);
    assert_eq!(end.said, SyncSaid::Halfway);
    assert!(end.undo.is_none(), "an Undo would find it under way");
    assert!(
        work.join(".git").join("MERGE_HEAD").exists(),
        "left as it is"
    );
    assert_eq!(
        std::fs::read_to_string(work.join("a.txt")).unwrap(),
        "top\nby hand\nbottom\n"
    );
    assert!(note.exists(), "still under way");
    settled(&rt, &e, &chat.id);
    // Given up by the user, who starts their own merge: the next look forgets the sync's, and
    // syncs nothing (the merge under way is theirs).
    git(&work, &["merge", "--abort"]).unwrap();
    assert!(git(&work, &["merge", "--quiet", "origin/main"]).is_none());
    e.git(work.clone(), None);
    rt.block_on(async {
        let start = std::time::Instant::now();
        while note.exists() {
            assert!(start.elapsed() < Duration::from_secs(20), "forgotten");
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    });
    assert!(
        work.join(".git").join("MERGE_HEAD").exists(),
        "theirs, untouched"
    );
    settled(&rt, &e, &chat.id);
}

/// The model of `Agent`, and someone (an agent's turn) who stages a file of their own in `work`
/// while it thinks.
struct Staging(std::path::PathBuf);

impl Provider for Staging {
    fn caps(&self, model: &str) -> Caps {
        Agent.caps(model)
    }

    fn modes(&self, model: &str) -> &'static [Mode] {
        Agent.modes(model)
    }

    fn call(
        &self,
        ask: Ask,
        events: UnboundedSender<Event>,
        inbox: UnboundedReceiver<alpaa_core::Input>,
        stop: CancellationToken,
    ) -> BoxFuture<'static, End> {
        std::fs::write(self.0.join("c.txt"), "theirs\n").unwrap();
        git(&self.0, &["add", "c.txt"]).unwrap();
        Agent.call(ask, events, inbox, stop)
    }
}

/// Someone stages a file of their own while the model resolves the merge's conflicts: the merge
/// never goes on with it (it would be committed and pushed in the merge); it is given up, their
/// file kept as it was, staged, and the sync waits for a clean tree, said.
#[test]
fn work_staged_while_a_model_resolves_is_never_committed_into_the_merge() {
    let _heavy = tempfile::heavy();
    let rt = rt();
    let (data, repos) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let Some(work) = apart(repos.path()) else {
        return;
    };
    git(&work, &["commit", "--quiet", "-am", "ours"]).unwrap();
    let ours = git(&work, &["rev-parse", "HEAD"]);
    let (e, mut rx) = engine_with(&rt, data.path(), Arc::new(Staging(work.clone())));
    let chat = e.create_in(vec![work.clone()]);
    e.inner.want_sync(&work, &work);
    let (end, _) = ended(&rt, &mut rx);
    assert_eq!(end.said, SyncSaid::Changes);
    assert!(!work.join(".git").join("MERGE_HEAD").exists(), "given up");
    assert_eq!(git(&work, &["rev-parse", "HEAD"]), ours);
    assert_eq!(
        std::fs::read_to_string(work.join("c.txt")).unwrap(),
        "theirs\n"
    );
    assert_eq!(
        git(&work, &["diff", "--cached", "--name-only"]).as_deref(),
        Some("c.txt\n"),
        "still staged"
    );
    settled(&rt, &e, &chat.id);
}
