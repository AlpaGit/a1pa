//! A conversation's git working copy (`alpaa_engine::copies`), against a real repository in a
//! temporary folder (no network: its remote is a folder): made in the data folder on a branch of
//! its own, with the untracked files `.worktreeinclude` names and the setup its repository
//! commits (a step that fails says why); made on a branch only the remote has; kept when its
//! conversation goes to the trash with work in it, gone without, made again by Undo; integrated
//! into its base and tidied; made again at the start when its folder went. One test: each
//! engine start and git process costs, and the steps share them.

use crate::common;
use std::path::Path;
use std::time::{Duration, Instant};

use alpaa_engine::config::ConnectorKind;
use alpaa_engine::copies::{CopyFrom, StepFailed, StepWhy};
use common::*;

/// `git args` in `dir`; false when git is not there (the test is skipped).
fn git(dir: &Path, args: &[&str]) -> bool {
    alpaa_git::blocking_command()
        .args(["-c", "user.name=t", "-c", "user.email=t@example.invalid"])
        .args(args)
        .current_dir(dir)
        .output()
        .is_ok_and(|o| o.status.success())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn copies_are_made_kept_integrated_and_made_again() {
    let dir = tempfile::tempdir().unwrap();
    let (repo, remote) = (dir.path().join("shop"), dir.path().join("remote.git"));
    std::fs::create_dir_all(&repo).unwrap();
    std::fs::write(repo.join("a.txt"), "a\n").unwrap();
    std::fs::write(repo.join(".gitignore"), ".env\nprepared.txt\n").unwrap();
    let remote_s = remote.to_string_lossy().to_string();
    // The remote's `topic` holds no setup: copies on it run none (each step starts a shell).
    let ok = git(dir.path(), &["init", "-q", "--bare", "remote.git"])
        && git(&repo, &["init", "-q", "-b", "main"])
        && git(&repo, &["add", "-A"])
        && git(&repo, &["commit", "-q", "-m", "init"])
        && git(&repo, &["remote", "add", "origin", &remote_s])
        && git(&repo, &["push", "-q", "origin", "main:topic"]);
    if !ok {
        return;
    }
    std::fs::create_dir_all(repo.join(".a1pa")).unwrap();
    std::fs::write(
        repo.join(".a1pa/worktree.toml"),
        "setup = [\"echo ready > prepared.txt\", \"git cat-file -t nope\"]\n",
    )
    .unwrap();
    std::fs::write(repo.join(".worktreeinclude"), ".env\n").unwrap();
    assert!(git(&repo, &["add", "-A"]) && git(&repo, &["commit", "-q", "-m", "setup"]));
    std::fs::write(repo.join(".env"), "KEY=1\n").unwrap();
    let data = dir.path().join("data");
    std::fs::create_dir_all(&data).unwrap();
    let fakes = || {
        vec![(
            "a",
            ConnectorKind::AnthropicApi,
            Fake::new(|_: Call| reply_ok()),
        )]
    };
    let (e, _rx) = engine(&data, fakes());
    // This scenario checks local copy lifecycle and tidying. Remote synchronization has its
    // own integration tests; fetching and publishing here would repeat that separate work.
    e.set_project(
        &repo,
        alpaa_engine::projects::ProjectState {
            sync_off: true,
            ..Default::default()
        },
    );
    let meta = |e: &alpaa_engine::Engine, id: &str| {
        e.conversations().into_iter().find(|m| m.id == id).unwrap()
    };

    // A new branch: its included files, its setup, the step that failed said with its code and
    // the last line it wrote.
    let a = e.create_in(vec![repo.clone()]);
    let made = e.work_in_copy(&a.id, CopyFrom::New).await.expect("made");
    assert_eq!(
        made.failed,
        vec![StepFailed {
            line: "git cat-file -t nope".into(),
            why: StepWhy::Exit(Some(128)),
            said: Some("fatal: Not a valid object name nope".into()),
        }]
    );
    let copy = made.copy;
    assert!(copy.path.starts_with(&data), "in the data folder: {copy:?}");
    assert_eq!(meta(&e, &a.id).folders, std::slice::from_ref(&copy.path));
    assert!(copy.branch.starts_with("a1pa/") && copy.base == "main");
    assert_eq!(
        std::fs::read_to_string(copy.path.join(".env")).unwrap(),
        "KEY=1\n"
    );
    assert!(copy.path.join("prepared.txt").exists(), "its setup ran");
    let again = e.work_in_copy(&a.id, CopyFrom::New).await;
    assert_eq!(again.map(|m| m.copy), Ok(copy.clone()), "asked again");
    // A new conversation started from it works in the repository.
    assert_eq!(
        e.create_in(vec![copy.path.clone()]).folders,
        std::slice::from_ref(&repo)
    );

    // A branch only the remote has: fetched, and followed by a local one of its name.
    let b = e.create_in(vec![repo.clone()]);
    let topic = e
        .work_in_copy(&b.id, CopyFrom::Branch("topic".into()))
        .await
        .expect("topic")
        .copy;
    assert_eq!((topic.branch.as_str(), topic.given), ("topic", true));
    assert!(git(
        &topic.path,
        &["rev-parse", "--abbrev-ref", "topic@{upstream}"]
    ));
    // To the trash with work its branch does not keep: the copy stays, the user's, named in the
    // palette until it is given back.
    std::fs::write(topic.path.join("draft.txt"), "wip").unwrap();
    e.trash(&b.id);
    until_true(1, || e.left_copies().contains(&topic.path)).await;
    e.restore(&b.id);
    assert!(topic.path.join("draft.txt").exists());
    assert!(e.left_copies().is_empty());
    // Without: the copy goes, its branch stays; Undo makes it again.
    std::fs::remove_file(topic.path.join("draft.txt")).unwrap();
    e.trash(&b.id);
    until_true(2, || !topic.path.exists()).await;
    e.restore(&b.id);
    until_true(3, || topic.path.join("a.txt").exists()).await;

    // The new branch's work, committed: integrated into main, then tidied.
    e.apply_setting(alpaa_engine::setting_list::Change::TidyCopies(true));
    std::fs::write(copy.path.join("b.txt"), "b\n").unwrap();
    assert!(git(&copy.path, &["add", "b.txt"]) && git(&copy.path, &["commit", "-q", "-m", "b"]));
    e.git(copy.path.clone(), Some(alpaa_engine::git::Op::Integrate));
    until_true(4, || meta(&e, &a.id).copy.is_none()).await;
    let back = meta(&e, &a.id);
    assert_eq!((back.folders, back.settled), (vec![repo.clone()], true));
    assert!(repo.join("b.txt").exists(), "integrated into main");
    until_true(5, || !copy.path.exists()).await;

    // A copy's folder deleted by hand: made again at the next start.
    e.shutdown();
    drop(e);
    assert!(git(
        &repo,
        &[
            "worktree",
            "remove",
            "--force",
            &topic.path.to_string_lossy()
        ]
    ));
    let (e, _rx) = engine(&data, fakes());
    // Made again and prepared (its included files, then its setup): the test never ends while git
    // or a step still works in the folder (which the folder's removal would not get past).
    until_true(6, || {
        topic.path.join(".env").exists() && meta(&e, &b.id).copy.is_some_and(|c| !c.unprepared)
    })
    .await;
    e.shutdown();
}

/// A reply that always comes, for a conversation that never needs one here.
fn reply_ok() -> alpaa_core::BoxFuture<'static, alpaa_core::End> {
    Box::pin(async { alpaa_core::End::ok("ok") })
}

async fn until_true(step: u32, done: impl Fn() -> bool) {
    let end = Instant::now() + Duration::from_secs(20);
    while !done() {
        assert!(Instant::now() < end, "step {step} in time");
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
}
