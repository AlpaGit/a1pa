//! The names of a copy and its branch, and the steps a repository gives its copies.

use std::path::{Path, PathBuf};

use super::naming::{branch_of, slug};

/// A folder within a repository, as git writes the repository's path (forward slashes on
/// Windows, any case there): the home folder itself is told apart from a project in it.
#[test]
fn a_folder_is_found_within_its_repository_however_its_path_is_written() {
    let (repo, sub) = if cfg!(windows) {
        ("C:/Users/Me/shop", r"c:\users\me\shop\web")
    } else {
        ("/home/me/shop", "/home/me/shop/web")
    };
    assert_eq!(
        super::within(Path::new(sub), Path::new(repo)),
        Some(PathBuf::from("web"))
    );
    assert_eq!(
        super::within(Path::new(repo), Path::new(repo)),
        Some(PathBuf::new())
    );
    assert_eq!(super::within(Path::new(repo), Path::new(sub)), None);
    // The same folder (the home folder, as git and the system write it), and not its subfolder.
    let home = if cfg!(windows) {
        r"c:\Users\me\SHOP"
    } else {
        "/home/me/shop"
    };
    assert!(super::same_place(Path::new(repo), Path::new(home)));
    assert!(!super::same_place(Path::new(sub), Path::new(home)));
}
use super::setup::{Steps, steps_of};

#[test]
fn a_branch_name_is_a_short_slug_of_what_the_model_said() {
    assert_eq!(
        branch_of("<branch>fix-parser-crash</branch>"),
        "fix-parser-crash"
    );
    assert_eq!(branch_of("Fix the Parser crash!"), "fix-the-parser-crash");
    assert_eq!(branch_of("<branch>Été 2026</branch>"), "ete-2026");
    assert_eq!(branch_of("<branch></branch>"), "");
    assert_eq!(slug("one two three", 7), "one-two", "cut at a word");
}

#[test]
fn the_steps_read_from_the_file_and_a_broken_one_says_why() {
    let steps = steps_of("setup = [\"npm install\"]\nteardown = [\"docker compose down\"]\n")
        .expect("read");
    assert_eq!(steps.setup, ["npm install"]);
    assert_eq!(steps.teardown, ["docker compose down"]);
    assert_eq!(steps_of("").expect("empty"), Steps::default());
    let why = steps_of("setup = \"npm install\"").unwrap_err();
    assert!(!why.is_empty() && !why.contains('\n'), "{why}");
}

/// A step that failed says why in each language, with the last line it wrote.
#[test]
fn a_failed_step_says_why_and_what_it_wrote() {
    use super::{StepFailed, StepWhy, said::step};
    let exit = StepFailed {
        line: "npm install".into(),
        why: StepWhy::Exit(Some(1)),
        said: Some("npm ERR! missing script".into()),
    };
    // Whatever the language the other tests set: the line, the code and the words are there.
    let said = step(&exit);
    assert!(
        said.starts_with("npm install") && said.contains(" 1 "),
        "{said}"
    );
    assert!(said.ends_with("(npm ERR! missing script)"), "{said}");
    let unreadable = StepFailed {
        line: ".a1pa/worktree.toml".into(),
        why: StepWhy::Unreadable("invalid type".into()),
        said: None,
    };
    let said = step(&unreadable);
    assert!(said.starts_with(".a1pa/worktree.toml ") && said.ends_with("(invalid type)"));
}

#[test]
fn both_languages_say_the_same_things() {
    let holes = |s: &str| {
        s.split('{')
            .skip(1)
            .filter_map(|r| r.split_once('}').map(|(h, _)| h.to_string()))
            .collect::<Vec<_>>()
    };
    for (name, fr, en) in super::said::WORDS {
        assert_eq!(holes(fr), holes(en), "{name}");
    }
}

#[test]
fn the_copy_commands_words_name_what_to_copy() {
    use super::CopyFrom;
    use super::said::from_words;
    assert_eq!(from_words("  "), Some(CopyFrom::New));
    assert_eq!(from_words("#12"), Some(CopyFrom::Pr(12)));
    assert_eq!(from_words("12"), Some(CopyFrom::Branch("12".into())));
    assert_eq!(
        from_words("feature/x"),
        Some(CopyFrom::Branch("feature/x".into()))
    );
    assert_eq!(from_words("two words"), None);
}

/// A folder within a copy is the same place in its repository, for a new conversation and among
/// the recent folders; others stay; a copy made on a branch that existed integrates nowhere.
#[test]
fn a_copys_folders_are_its_repositorys_elsewhere() {
    let copy = super::WorkCopy {
        repo: PathBuf::from("/work/shop"),
        path: PathBuf::from("/data/copies/shop-1/calm-heron"),
        base: "origin/main".into(),
        ..super::WorkCopy::default()
    };
    let folders = [
        copy.path.clone(),
        copy.path.join("web"),
        PathBuf::from("/work/lib"),
    ];
    assert_eq!(
        super::outside(&folders, Some(&copy)),
        [
            PathBuf::from("/work/shop"),
            PathBuf::from("/work/shop/web"),
            PathBuf::from("/work/lib")
        ]
    );
    let mut m: crate::conversations::Meta =
        serde_json::from_value(serde_json::json!({ "id": "a", "created": 1, "updated": 1 }))
            .expect("a meta");
    m.folders = folders.to_vec();
    m.copy = Some(copy.clone());
    assert_eq!(m.in_copy(), Some(&copy));
    let recent = crate::plus::folders::recent(std::slice::from_ref(&m), &[], &[]);
    assert_eq!(recent[0], PathBuf::from("/work/shop"));
    // Set to work elsewhere by hand: its record says nothing more.
    m.folders = vec![PathBuf::from("/work/lib")];
    assert_eq!(m.in_copy(), None);
    assert!(!m.works_in(&copy.path));
    assert_eq!(copy.target_branch(), Some("main"));
    let given = super::WorkCopy {
        given: true,
        ..copy
    };
    assert_eq!(given.target_branch(), None);
}

/// A copy left behind is named by its repository and its own name.
#[test]
fn a_left_copy_names_its_repository() {
    let path = Path::new("/data/copies/shop-1a2b3c4d/calm-heron");
    let line = super::said::left_line(path);
    assert!(line.ends_with("shop (calm-heron)"), "{line}");
}

/// `git args` in `dir`, quietly; false when it did not go through (the test is skipped without
/// git).
fn git(dir: &Path, args: &[&str]) -> bool {
    alpaa_git::blocking_command()
        .args(["-c", "user.name=t", "-c", "user.email=t@example.invalid"])
        .args(args)
        .current_dir(dir)
        .output()
        .is_ok_and(|o| o.status.success())
}

/// Polls `done` until it holds, 20 s at most for each wait: a loaded machine runs git and the
/// setup's shell slowly, and each step waits on its own.
async fn until(what: &str, done: impl Fn() -> bool) {
    let end = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while !done() {
        assert!(std::time::Instant::now() < end, "{what} in time");
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    }
}

/// A pull request from a fork: fetched by the ref its forge publishes, its setup held until the
/// user says so, then run. A removal cut short (its link to the repository gone, a file left):
/// Undo clears what is left and makes the copy again.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_forks_setup_waits_for_the_user_and_a_cut_removal_is_made_whole() {
    let _heavy = tempfile::heavy();
    let dir = tempfile::tempdir().unwrap();
    let (repo, remote) = (dir.path().join("shop"), dir.path().join("remote.git"));
    std::fs::create_dir_all(repo.join(".a1pa")).unwrap();
    std::fs::write(
        repo.join(".a1pa/worktree.toml"),
        "setup = [\"echo ready > prepared.txt\"]\n",
    )
    .unwrap();
    std::fs::write(repo.join(".gitignore"), "prepared.txt\n").unwrap();
    let remote_s = remote.to_string_lossy().to_string();
    let ok = git(dir.path(), &["init", "-q", "--bare", "remote.git"])
        && git(&repo, &["init", "-q", "-b", "main"])
        && tempfile::keep_line_endings(&repo).is_ok()
        && git(&repo, &["add", "-A"])
        && git(&repo, &["commit", "-q", "-m", "init"])
        && git(&repo, &["remote", "add", "origin", &remote_s])
        && git(&repo, &["push", "-q", "origin", "main:refs/pull/7/head"]);
    if !ok {
        return;
    }
    let data = dir.path().join("data");
    let e = crate::plans::tests::engine(&data);
    let meta = e.create_in(vec![repo.clone()]);
    let (path, _) = super::naming::place(&e.inner, &repo).await;
    let head = crate::forge::PrHead {
        branch: "feature".into(),
        fork: true,
        open: true,
    };
    let copy = super::ways::on_head(&repo, path, 7, crate::forge::ForgeKind::Github, head)
        .await
        .expect("made");
    assert!(copy.held && copy.given && copy.branch == "pr-7" && copy.pr == Some(7));
    e.inner.convs.lock().update(&meta.id, |m| {
        m.folders = vec![copy.path.clone()];
        m.copy = Some(copy.clone());
    });
    assert!(!copy.path.join("prepared.txt").exists(), "held");
    assert_eq!(e.prepare_copy(&meta.id).await, Ok(Vec::new()));
    assert!(copy.path.join("prepared.txt").exists(), "run on the word");
    let now = e.conversations().into_iter().find(|m| m.id == meta.id);
    assert!(now.and_then(|m| m.copy).is_some_and(|c| !c.held));

    // Trashed, it goes; its removal is then made to look cut short, and Undo makes it whole.
    e.trash(&meta.id);
    until("removed", || !copy.path.exists()).await;
    let cut_short = |e: &crate::Engine| {
        std::fs::create_dir_all(&copy.path).unwrap();
        std::fs::write(copy.path.join("left.txt"), "held open").unwrap();
        e.inner.on_copy(&copy.path, |c| c.cut = true);
    };
    cut_short(&e);
    e.restore(&meta.id);
    let record = |e: &crate::Engine| {
        e.inner
            .convs
            .lock()
            .get(&meta.id)
            .and_then(|m| m.copy.clone())
            .unwrap()
    };
    // Its setup ended too (its file comes before its end is marked): the end of a setup still
    // running would mark the copy prepared after the test marks its setup cut short below.
    until("made whole", || {
        copy.path.join(".gitignore").exists()
            && copy.path.join("prepared.txt").exists()
            && !record(&e).unprepared
    })
    .await;
    assert!(
        !copy.path.join("left.txt").exists(),
        "what was left is cleared"
    );
    assert!(!record(&e).cut, "whole again: no longer marked");

    // A setup a1pa's closing cut short runs again at the next start.
    std::fs::remove_file(copy.path.join("prepared.txt")).unwrap();
    e.inner.on_copy(&copy.path, |c| c.unprepared = true);
    let e = restart(e, &data).await;
    until("prepared again", || {
        copy.path.join("prepared.txt").exists() && !record(&e).unprepared
    })
    .await;

    // A removal cut short, then a restart: the start finishes it.
    e.trash(&meta.id);
    until("removed", || !copy.path.exists()).await;
    cut_short(&e);
    let e = restart(e, &data).await;
    until("finished", || !copy.path.exists() && !record(&e).cut).await;
    tokio::task::spawn_blocking(move || e.shutdown())
        .await
        .unwrap();
}

/// The engine on `data` shut down and started again, as a1pa closed and opened.
async fn restart(e: crate::Engine, data: &Path) -> crate::Engine {
    tokio::task::spawn_blocking(move || e.shutdown())
        .await
        .unwrap();
    crate::plans::tests::engine(data)
}

/// Preparing folders for a conversation in a missing git working copy waits for the copy lock
/// instead of creating an empty non-git directory at `copy.path` before restoration finishes.
#[tokio::test]
async fn prepare_folders_waits_for_worktree_copy_restoration() {
    use std::sync::Arc;
    use tokio_util::sync::CancellationToken;

    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    let e = crate::plans::tests::engine(&data);
    let repo = dir.path().join("repo");
    let copy_path = data.join("copies/repo-1/calm-heron");
    let copy = super::WorkCopy {
        repo,
        path: copy_path.clone(),
        base: "main".into(),
        ..super::WorkCopy::default()
    };
    let meta = e.create_in(vec![copy_path.clone()]);
    e.inner
        .convs
        .lock()
        .update(&meta.id, |m| m.copy = Some(copy));

    // Hold BUSY as `copies_at_start` does while recreating a missing worktree.
    let guard = super::BUSY.lock().await;
    let halt = CancellationToken::new();
    let inner = Arc::clone(&e.inner);
    let id = meta.id.clone();
    let task = tokio::spawn(async move { inner.prepare_folders(&id, &halt).await });
    for _ in 0..8 {
        tokio::task::yield_now().await;
    }
    assert!(
        !task.is_finished(),
        "prepare_folders must wait on BUSY while copy.path is missing"
    );
    assert!(
        !copy_path.exists(),
        "prepare_folders must not create an empty folder over a missing worktree copy"
    );

    // Cancelling while waiting on BUSY stops cleanly without touching disk.
    let cancel = CancellationToken::new();
    let inner_cancel = Arc::clone(&e.inner);
    let id_cancel = meta.id.clone();
    let cancel_child = cancel.clone();
    let cancelled = tokio::spawn(async move {
        inner_cancel
            .prepare_folders(&id_cancel, &cancel_child)
            .await
    });
    for _ in 0..8 {
        tokio::task::yield_now().await;
    }
    cancel.cancel();
    assert!(cancelled.await.unwrap().is_none());
    assert!(!copy_path.exists());

    // Simulate worktree restoration completing and releasing BUSY.
    std::fs::create_dir_all(&copy_path).unwrap();
    std::fs::write(copy_path.join(".git"), "gitdir: fake").unwrap();
    drop(guard);

    let prepared = task
        .await
        .unwrap()
        .expect("prepare_folders completes once BUSY is released");
    assert_eq!(prepared.ready, vec![copy_path.clone()]);
    assert!(prepared.unavailable.is_empty());
    assert!(copy_path.join(".git").is_file());

    tokio::task::spawn_blocking(move || e.shutdown())
        .await
        .unwrap();
}
