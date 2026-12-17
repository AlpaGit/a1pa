//! A conversation's git working copy (`alpaa_engine::copies`), against a real repository in a
//! temporary folder (no network: its remote is a folder): made in the data folder on a branch of
//! its own, with the untracked files `.worktreeinclude` names and the setup its repository
//! commits (a step that fails says why), then integrated into its base and tidied; made on a
//! branch only the remote has, kept when its conversation goes to the trash with work in it, gone
//! without, made again by Undo, and made again at the start when its folder went. Two tests that
//! run side by side, each on the same repositories, made by git once per test binary and written
//! as files for each (`tempfile::Tree`).

use crate::common;
use std::path::{Path, PathBuf};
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

/// `dir/shop` on `main`, with a setup (a step that fails among them) and the files it includes
/// committed, `.env` left untracked, following `dir/remote.git`, whose `topic` holds only the
/// first commit; and `dir/data`, empty. None without git.
fn shop(dir: &Path) -> Option<(PathBuf, PathBuf)> {
    static MADE: std::sync::OnceLock<Option<tempfile::Tree>> = std::sync::OnceLock::new();
    let tree = MADE
        .get_or_init(|| {
            let at = tempfile::tempdir().ok()?;
            make_shop(at.path())?;
            Some(tempfile::Tree::take(at.path(), at.path()))
        })
        .as_ref()?;
    tree.put(dir, dir);
    let data = dir.join("data");
    std::fs::create_dir_all(&data).ok()?;
    Some((dir.join("shop"), data))
}

/// What `shop` starts from, made by git in `dir`.
fn make_shop(dir: &Path) -> Option<()> {
    let (repo, remote) = (dir.join("shop"), dir.join("remote.git"));
    std::fs::create_dir_all(&repo).ok()?;
    std::fs::write(repo.join("a.txt"), "a\n").ok()?;
    std::fs::write(repo.join(".gitignore"), ".env\nprepared.txt\n").ok()?;
    let remote_s = remote.to_string_lossy();
    // The remote's `topic` holds no setup: copies on it run none (each step starts a shell).
    let ok = git(dir, &["init", "-q", "--bare", "remote.git"])
        && git(&repo, &["init", "-q", "-b", "main"])
        && tempfile::keep_line_endings(&repo).is_ok()
        && git(&repo, &["add", "-A"])
        && git(&repo, &["commit", "-q", "-m", "init"])
        && git(&repo, &["remote", "add", "origin", &remote_s])
        && git(&repo, &["push", "-q", "origin", "main:topic"]);
    if !ok {
        return None;
    }
    std::fs::create_dir_all(repo.join(".a1pa")).ok()?;
    std::fs::write(
        repo.join(".a1pa/worktree.toml"),
        "setup = [\"echo ready > prepared.txt\", \"git cat-file -t nope\"]\n",
    )
    .ok()?;
    std::fs::write(repo.join(".worktreeinclude"), ".env\n").ok()?;
    if !(git(&repo, &["add", "-A"]) && git(&repo, &["commit", "-q", "-m", "setup"])) {
        return None;
    }
    std::fs::write(repo.join(".env"), "KEY=1\n").ok()
}

fn fakes() -> Vec<(&'static str, ConnectorKind, std::sync::Arc<Fake>)> {
    vec![(
        "a",
        ConnectorKind::AnthropicApi,
        Fake::new(|_: Call| reply_ok()),
    )]
}

/// An engine on `data` whose project `repo` never syncs: these scenarios check a copy's local
/// life and tidying; remote synchronization has its own integration tests, and fetching and
/// publishing here would repeat that separate work.
fn engine_on(
    data: &Path,
    repo: &Path,
) -> (
    alpaa_engine::Engine,
    tokio::sync::mpsc::UnboundedReceiver<alpaa_engine::EngineEvent>,
) {
    let (e, rx) = engine(data, fakes());
    e.set_project(
        repo,
        alpaa_engine::projects::ProjectState {
            sync_off: true,
            ..Default::default()
        },
    );
    (e, rx)
}

fn meta(e: &alpaa_engine::Engine, id: &str) -> alpaa_engine::conversations::Meta {
    e.conversations().into_iter().find(|m| m.id == id).unwrap()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_new_copy_is_made_with_its_setup_then_integrated_and_tidied() {
    let dir = tempfile::tempdir().unwrap();
    let Some((repo, data)) = shop(dir.path()) else {
        return;
    };
    let (e, _rx) = engine_on(&data, &repo);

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

    // Its work, committed: integrated into main, then tidied.
    e.apply_setting(alpaa_engine::setting_list::Change::TidyCopies(true));
    std::fs::write(copy.path.join("b.txt"), "b\n").unwrap();
    assert!(git(&copy.path, &["add", "b.txt"]) && git(&copy.path, &["commit", "-q", "-m", "b"]));
    e.git(copy.path.clone(), Some(alpaa_engine::git::Op::Integrate));
    until_true("integrated", || meta(&e, &a.id).copy.is_none()).await;
    let back = meta(&e, &a.id);
    assert_eq!((back.folders, back.settled), (vec![repo.clone()], true));
    assert!(repo.join("b.txt").exists(), "integrated into main");
    until_true("tidied", || !copy.path.exists()).await;
    e.shutdown();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_remote_branchs_copy_is_kept_given_back_and_made_again() {
    let dir = tempfile::tempdir().unwrap();
    let Some((repo, data)) = shop(dir.path()) else {
        return;
    };
    let (e, _rx) = engine_on(&data, &repo);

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
    until_true("kept", || e.left_copies().contains(&topic.path)).await;
    e.restore(&b.id);
    assert!(topic.path.join("draft.txt").exists());
    assert!(e.left_copies().is_empty());
    // Without: the copy goes, its branch stays; Undo makes it again.
    std::fs::remove_file(topic.path.join("draft.txt")).unwrap();
    e.trash(&b.id);
    until_true("gone", || !topic.path.exists()).await;
    e.restore(&b.id);
    // Made again whole, prepared too: its work ends before the engine does (the copies' lock
    // would otherwise still be held when the next engine starts).
    until_true("made again", || {
        topic.path.join("a.txt").exists() && meta(&e, &b.id).copy.is_some_and(|c| !c.unprepared)
    })
    .await;

    // Its folder deleted by hand: made again at the next start.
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
    until_true("made again at the start", || {
        topic.path.join(".env").exists() && meta(&e, &b.id).copy.is_some_and(|c| !c.unprepared)
    })
    .await;
    e.shutdown();
}

/// A reply that always comes, for a conversation that never needs one here.
fn reply_ok() -> alpaa_core::BoxFuture<'static, alpaa_core::End> {
    Box::pin(async { alpaa_core::End::ok("ok") })
}

/// Waits until `done`, 20 s at most, then fails naming the step.
async fn until_true(step: &str, done: impl Fn() -> bool) {
    let end = Instant::now() + Duration::from_secs(20);
    while !done() {
        assert!(Instant::now() < end, "{step} in time");
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
}
