//! The crate against a real repository in a temporary folder (no network), and its edges.
//!
//! Each git process costs tens of milliseconds: the repositories a test starts from are made by
//! git once per test binary and written again for each test (`Fixtures`), and a test looks at the
//! repository only where it asserts.
use super::*;

pub(super) fn rt() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("runtime")
}

/// Whether git is installed: the tests that need it are skipped without it.
pub(super) fn has_git() -> bool {
    static HAS: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *HAS.get_or_init(|| {
        std::process::Command::new("git")
            .arg("--version")
            .output()
            .is_ok()
    })
}

/// Adds `lines` to the configuration in `git_dir`.
pub(super) fn configure(git_dir: &Path, lines: &str) {
    use std::io::Write;
    let mut f = std::fs::OpenOptions::new()
        .append(true)
        .open(git_dir.join("config"))
        .expect("the config");
    f.write_all(lines.as_bytes()).expect("config written");
}

/// An identity for this repository only, so the tests do not depend on the machine, and no
/// maintenance started after each commit or push.
fn own_config(git_dir: &Path, name: &str) {
    configure(
        git_dir,
        &format!(
            "[user]\n\tname = {name}\n\temail = {}@example.com\n[maintenance]\n\tauto = false\n",
            name.to_lowercase()
        ),
    );
}

/// A real repository in a temporary folder (skipped where git is missing). No network.
#[test]
fn a_local_repository_end_to_end() {
    let rt = rt();
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path();
    rt.block_on(async {
        // The folder may sit inside another repository (a home folder under git): only the
        // repository made here is looked at below.
        if !has_git() {
            return;
        }
        act(path, &Op::Init).await.expect("init");
        own_config(&path.join(".git"), "Test");
        std::fs::write(path.join("a.txt"), "one\ntwo\n").expect("write");
        let Probe::Repo(s) = probe(path).await else {
            panic!("a repository")
        };
        assert!(matches!(s.head, Head::Unborn(_)));
        assert_eq!(s.changes.len(), 1);
        assert_eq!(s.changes[0].kind, ChangeKind::Untracked);
        // A new file is all added, counted from the disk.
        assert_eq!(
            (s.changes[0].added, s.changes[0].removed),
            (Some(2), Some(0))
        );
        assert!(!s.remote);

        act(path, &Op::Commit("first".into()))
            .await
            .expect("commit");
        std::fs::write(path.join("a.txt"), "one\nthree\nfour\n").expect("write");
        let Probe::Repo(s) = probe(path).await else {
            panic!("a repository")
        };
        assert!(matches!(s.head, Head::Branch(_)));
        assert_eq!(s.changes[0].kind, ChangeKind::Modified);
        assert_eq!(
            (s.changes[0].added, s.changes[0].removed),
            (Some(2), Some(1))
        );
        assert_eq!(s.branches.iter().filter(|b| b.current).count(), 1);

        // No remote: pushing says so instead of failing obscurely.
        assert!(matches!(
            act(path, &Op::Push).await,
            Err(GitError::NoRemote)
        ));
        // Fetching without a remote does nothing.
        act(path, &Op::Fetch).await.expect("fetch");
    });
}

#[test]
fn a_missing_folder() {
    let rt = rt();
    let dir = tempfile::tempdir().expect("tempdir");
    let gone = dir.path().join("gone");
    assert_eq!(rt.block_on(probe(&gone)), Probe::Missing);
}

/// A repository with one commit, an identity of its own, on branch `main` (false without git:
/// the test is skipped).
pub(super) async fn repo(path: &Path) -> bool {
    let Some(f) = fixtures() else { return false };
    f.repo.put(path, path);
    true
}

/// A repository with no commit yet, on branch `main` (false without git).
pub(super) async fn empty_repo(path: &Path) -> bool {
    let Some(f) = fixtures() else { return false };
    f.empty.put(path, path);
    true
}

/// A folder's directories and files, read once: a fixture git made once per test binary, written
/// again for each test that starts from it (a git process costs tens of milliseconds, a file a
/// fraction of one). Where the folder it was made in shows in a git config, it is marked, and
/// written back as the new folder.
struct Snapshot(Vec<(PathBuf, Option<Vec<u8>>)>);

/// The forms a folder takes in a git config: escaped as git writes a Windows path, with forward
/// slashes as the tests write it, and as it is.
fn forms(base: &Path) -> [(String, &'static str); 3] {
    let raw = base.to_string_lossy();
    [
        (raw.replace('\\', "\\\\"), "{base-escaped}"),
        (raw.replace('\\', "/"), "{base-slashed}"),
        (raw.into_owned(), "{base}"),
    ]
}

impl Snapshot {
    /// What `root` holds, its git configs marked where `base` shows. Git's sample hooks are left
    /// out: they never run.
    fn take(root: &Path, base: &Path) -> Snapshot {
        let mut out = Vec::new();
        let mut todo = vec![root.to_path_buf()];
        while let Some(dir) = todo.pop() {
            for entry in std::fs::read_dir(&dir).expect("read_dir") {
                let path = entry.expect("entry").path();
                let rel = path.strip_prefix(root).expect("inside").to_path_buf();
                if path.is_dir() {
                    out.push((rel, None));
                    todo.push(path);
                } else if path.extension().is_none_or(|e| e != "sample") {
                    let mut bytes = std::fs::read(&path).expect("read");
                    if path.file_name().is_some_and(|n| n == "config") {
                        let mut text = String::from_utf8(bytes).expect("a config is text");
                        for (form, mark) in forms(base) {
                            text = text.replace(&form, mark);
                        }
                        bytes = text.into_bytes();
                    }
                    out.push((rel, Some(bytes)));
                }
            }
        }
        // Parents before what they hold.
        out.sort_by(|a, b| a.0.cmp(&b.0));
        Snapshot(out)
    }

    /// Writes it into `root`, `base` where its configs name the folder they were made in.
    fn put(&self, root: &Path, base: &Path) {
        std::fs::create_dir_all(root).expect("dir");
        for (rel, bytes) in &self.0 {
            let path = root.join(rel);
            let Some(bytes) = bytes else {
                std::fs::create_dir_all(&path).expect("dir");
                continue;
            };
            if path.file_name().is_some_and(|n| n == "config") {
                let mut text = String::from_utf8_lossy(bytes).into_owned();
                for (form, mark) in forms(base) {
                    text = text.replace(mark, &form);
                }
                std::fs::write(&path, text).expect("write");
            } else {
                std::fs::write(&path, bytes).expect("write");
            }
        }
    }
}

/// Git run to its end, outside any runtime (the fixtures are made once, by whichever test needs
/// them first).
fn git_now(dir: &Path, args: &[&str]) {
    let out = crate::run::command(dir, args, crate::run::Mode::Asked)
        .as_std_mut()
        .output()
        .expect("git");
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

/// The repositories the tests start from, made by git once per test binary.
struct Fixtures {
    /// A repository with no commit yet, on branch `main`.
    empty: Snapshot,
    /// One commit, an identity of its own, on branch `main`.
    repo: Snapshot,
    /// `work`, that repository, with a bare `remote.git` as its `origin`, nothing pushed yet.
    remote: Snapshot,
    /// The same once `main` went to the remote, and follows it.
    published: Snapshot,
    /// Another clone of the published remote, with an identity of its own.
    other: Snapshot,
}

fn fixtures() -> Option<&'static Fixtures> {
    static MADE: std::sync::OnceLock<Option<Fixtures>> = std::sync::OnceLock::new();
    MADE.get_or_init(|| has_git().then(make)).as_ref()
}

fn make() -> Fixtures {
    let dir = tempfile::tempdir().expect("tempdir");
    let at = |name: &str| {
        let path = dir.path().join(name);
        std::fs::create_dir_all(&path).expect("dir");
        path
    };
    let empty = at("empty");
    git_now(&empty, &["init", "--quiet", "--initial-branch=main"]);
    let empty = Snapshot::take(&empty, &empty);

    let repo = at("repo");
    empty.put(&repo, &repo);
    own_config(&repo.join(".git"), "Test");
    std::fs::write(repo.join("a.txt"), "base\n").expect("write");
    git_now(&repo, &["add", "--all"]);
    git_now(&repo, &["commit", "--quiet", "--message", "base"]);
    let repo = Snapshot::take(&repo, &repo);

    let base = at("remote");
    repo.put(&base.join("work"), &base.join("work"));
    let bare = base.join("remote.git");
    let bare_s = bare.to_string_lossy().to_string();
    git_now(
        &base,
        &[
            "init",
            "--quiet",
            "--bare",
            "--initial-branch=main",
            &bare_s,
        ],
    );
    configure(&bare, "[maintenance]\n\tauto = false\n");
    // What `git remote add origin` writes (forward slashes: a backslash escapes in a config).
    configure(
        &base.join("work").join(".git"),
        &format!(
            "[remote \"origin\"]\n\turl = \"{}\"\n\tfetch = +refs/heads/*:refs/remotes/origin/*\n",
            bare_s.replace('\\', "/")
        ),
    );
    let remote = Snapshot::take(&base, &base);

    let base = at("published");
    remote.put(&base, &base);
    let work = base.join("work");
    git_now(
        &work,
        &["push", "--quiet", "--set-upstream", "origin", "main"],
    );
    let published = Snapshot::take(&base, &base);
    let other = base.join("other");
    git_now(
        &base,
        &[
            "clone",
            "--quiet",
            &base.join("remote.git").to_string_lossy(),
            &other.to_string_lossy(),
        ],
    );
    own_config(&other.join(".git"), "Other");
    Fixtures {
        empty,
        repo,
        remote,
        published,
        other: Snapshot::take(&other, &base),
    }
}

#[test]
fn conflicts_are_never_committed_and_a_merge_can_be_abandoned() {
    let rt = rt();
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path();
    rt.block_on(async {
        if !repo(path).await {
            return;
        }
        act(path, &Op::Create("other".into()))
            .await
            .expect("branch");
        std::fs::write(path.join("a.txt"), "theirs\n").expect("write");
        act(path, &Op::Commit("theirs".into()))
            .await
            .expect("commit");
        act(path, &Op::Switch("main".into())).await.expect("switch");
        std::fs::write(path.join("a.txt"), "ours\n").expect("write");
        act(path, &Op::Commit("ours".into())).await.expect("commit");
        assert!(
            git(path, &["merge", "--quiet", "other"], LOCAL)
                .await
                .is_err()
        );

        let Probe::Repo(s) = probe(path).await else {
            panic!("a repository")
        };
        assert_eq!(s.operation, Some(Operation::Merge));
        assert_eq!(s.conflicts(), 1);
        assert_eq!(
            act(path, &Op::Commit("oops".into())).await,
            Err(GitError::Conflicts)
        );
        // Commit and push stops before both.
        assert_eq!(
            act(path, &Op::CommitPush("oops".into())).await,
            Err(GitError::Conflicts)
        );

        act(path, &Op::Abort).await.expect("abort");
        let Probe::Repo(s) = probe(path).await else {
            panic!("a repository")
        };
        assert_eq!(s.operation, None);
        assert!(s.changes.is_empty());
    });
}

#[test]
fn what_is_staged_is_what_is_committed() {
    let rt = rt();
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path();
    rt.block_on(async {
        if !repo(path).await {
            return;
        }
        std::fs::write(path.join("a.txt"), "changed\n").expect("write");
        std::fs::write(path.join("b.txt"), "new\n").expect("write");
        git(path, &["add", "a.txt"], LOCAL).await.expect("add");
        act(path, &Op::Commit("only a".into()))
            .await
            .expect("commit");
        let Probe::Repo(s) = probe(path).await else {
            panic!("a repository")
        };
        assert_eq!(s.changes.len(), 1);
        assert_eq!(s.changes[0].path, "b.txt");
    });
}

/// A status as the table below needs it: on `main`, following `origin/main`, clean.
fn state() -> Status {
    Status {
        root: PathBuf::from("."),
        head: Head::Branch("main".into()),
        oid: None,
        upstream: Some("origin/main".into()),
        ahead: 0,
        behind: 0,
        changes: Box::default(),
        branches: Box::default(),
        remote: true,
        operation: None,
        integrable: 0,
    }
}

fn changed(kind: ChangeKind) -> Box<[Change]> {
    Box::new([Change {
        path: "a.txt".into(),
        kind,
        staged: false,
        added: None,
        removed: None,
        from: None,
    }])
}

/// The main action, state by state, and what stays at hand beside it.
#[test]
fn the_main_action_follows_the_repository() {
    use Next::*;
    let with = |f: &dyn Fn(&mut Status)| {
        let mut s = state();
        f(&mut s);
        (s.next(), s.actions())
    };
    // Up to date: nothing to propose, a pull stays at hand.
    assert_eq!(with(&|_| {}), (None, vec![Pull]));
    // Changes on a followed branch: commit and push in one go.
    assert_eq!(
        with(&|s| s.changes = changed(ChangeKind::Modified)),
        (Some(CommitPush), vec![CommitPush, Commit, Pull])
    );
    // Changes and commits to push: the same, the push carries both.
    assert_eq!(
        with(&|s| {
            s.changes = changed(ChangeKind::Untracked);
            s.ahead = 2;
        }),
        (Some(CommitPush), vec![CommitPush, Commit, Pull, Push])
    );
    // Changes while behind: the commit first (a push would be refused), the pull follows it.
    assert_eq!(
        with(&|s| {
            s.changes = changed(ChangeKind::Modified);
            s.behind = 1;
        }),
        (Some(Commit), vec![Commit, Pull])
    );
    // Changes without a remote: a commit, and nothing to sync.
    assert_eq!(
        with(&|s| {
            s.changes = changed(ChangeKind::Modified);
            s.remote = false;
            s.upstream = None;
        }),
        (Some(Commit), vec![Commit])
    );
    // Changes on a branch the remote does not have yet: the commit, then publishing.
    assert_eq!(
        with(&|s| {
            s.changes = changed(ChangeKind::Modified);
            s.upstream = None;
        }),
        (Some(Commit), vec![Commit, Pull, Publish])
    );
    // Clean and ahead: push.
    assert_eq!(with(&|s| s.ahead = 3), (Some(Push), vec![Pull, Push]));
    // Clean and behind, or diverged: pull (it merges); the push waits for it.
    assert_eq!(with(&|s| s.behind = 2), (Some(Pull), vec![Pull]));
    assert_eq!(
        with(&|s| {
            s.ahead = 1;
            s.behind = 1;
        }),
        (Some(Pull), vec![Pull])
    );
    // A branch the remote does not have: publish it.
    assert_eq!(
        with(&|s| s.upstream = None),
        (Some(Publish), vec![Pull, Publish])
    );
    // No remote at all, clean: nothing.
    assert_eq!(
        with(&|s| {
            s.remote = false;
            s.upstream = None;
        }),
        (None, vec![])
    );
    // A working copy's committed work: integrated, publishing beside it; with changes, the
    // commit first.
    assert_eq!(
        with(&|s| {
            s.upstream = None;
            s.integrable = 2;
        }),
        (Some(Integrate), vec![Pull, Publish, Integrate])
    );
    assert_eq!(
        with(&|s| {
            s.remote = false;
            s.upstream = None;
            s.changes = changed(ChangeKind::Modified);
            s.integrable = 2;
        }),
        (Some(Commit), vec![Commit])
    );

    // A detached HEAD commits, but has no branch to push or pull.
    assert_eq!(
        with(&|s| {
            s.head = Head::Detached("abc1234".into());
            s.upstream = None;
            s.changes = changed(ChangeKind::Modified);
        }),
        (Some(Commit), vec![Commit])
    );
    assert_eq!(
        with(&|s| {
            s.head = Head::Detached("abc1234".into());
            s.upstream = None;
        }),
        (None, vec![])
    );
    // A new repository: its first commit, and nothing to publish before it.
    assert_eq!(
        with(&|s| {
            s.head = Head::Unborn("main".into());
            s.upstream = None;
            s.changes = changed(ChangeKind::Untracked);
        }),
        (Some(Commit), vec![Commit])
    );
    assert_eq!(
        with(&|s| {
            s.head = Head::Unborn("main".into());
            s.upstream = None;
        }),
        (None, vec![])
    );
    // A merge left halfway: nothing while conflicts remain, then a commit finishes it, and
    // nothing else runs meanwhile.
    assert_eq!(
        with(&|s| {
            s.operation = Some(Operation::Merge);
            s.changes = changed(ChangeKind::Conflicted);
        }),
        (None, vec![])
    );
    assert_eq!(
        with(&|s| {
            s.operation = Some(Operation::Merge);
            s.changes = changed(ChangeKind::Modified);
            s.ahead = 1;
        }),
        (Some(Commit), vec![Commit])
    );
}

/// A repository in `dir/work` with a bare `dir/remote.git` as its `origin`, nothing pushed yet.
pub(super) async fn with_remote(dir: &Path) -> Option<(PathBuf, PathBuf)> {
    let f = fixtures()?;
    f.remote.put(dir, dir);
    Some((dir.join("work"), dir.join("remote.git")))
}

/// The same once `main` went to the remote and follows it: the setup of a test about what comes
/// after (a first push of our own is what `tests_push` looks at).
pub(super) async fn published(dir: &Path) -> Option<(PathBuf, PathBuf)> {
    let f = fixtures()?;
    f.published.put(dir, dir);
    Some((dir.join("work"), dir.join("remote.git")))
}

/// Another clone of the remote as `published` left it, with an identity of its own.
pub(super) async fn clone(dir: &Path, name: &str) -> PathBuf {
    let other = dir.join(name);
    // INVARIANT: only tests that started from `published`, which made the fixtures, clone.
    fixtures().expect("fixtures").other.put(&other, dir);
    other
}

/// Someone else's commit of `file`, pushed from their clone with plain git.
pub(super) async fn push_from(other: &Path, file: &str) {
    std::fs::write(other.join(file), "theirs\n").expect("write");
    for args in [
        &["add", "--all"][..],
        &["commit", "--quiet", "--message", file],
        &["push", "--quiet"],
    ] {
        git(other, args, LOCAL).await.expect("their push");
    }
}

pub(super) async fn look(path: &Path) -> Status {
    match probe(path).await {
        Probe::Repo(s) => s,
        other => panic!("a repository, not {other:?}"),
    }
}

pub(super) async fn rev(path: &Path, name: &str) -> String {
    git(path, &["rev-parse", name], LOCAL)
        .await
        .expect("rev-parse")
        .trim()
        .to_string()
}

/// Changes on a followed branch: the main action commits and pushes them, and leaves nothing to
/// do. (Which action each state proposes: the table above; a first push: `tests_push`; a push of
/// commits made apart: the pull walk below.)
#[test]
fn commit_and_push_leaves_the_branch_even_with_its_remote() {
    let rt = rt();
    let dir = tempfile::tempdir().expect("tempdir");
    rt.block_on(async {
        let Some((work, remote)) = published(dir.path()).await else {
            return;
        };
        std::fs::write(work.join("a.txt"), "changed\n").expect("write");
        let s = look(&work).await;
        assert_eq!(s.upstream.as_deref(), Some("origin/main"));
        assert_eq!(s.next(), Some(Next::CommitPush));
        act(&work, &Next::CommitPush.op("change a".into()))
            .await
            .expect("commit and push");
        let s = look(&work).await;
        assert!(s.changes.is_empty());
        assert_eq!((s.ahead, s.next()), (0, None));
        assert_eq!(rev(&work, "HEAD").await, rev(&remote, "main").await);
    });
}

/// Someone else pushed: the fetch the user asks for shows it, the pull takes it, and work in
/// progress is committed first, then merged.
#[test]
fn behind_the_remote_a_pull_merges_after_the_commit() {
    let rt = rt();
    let dir = tempfile::tempdir().expect("tempdir");
    rt.block_on(async {
        let Some((work, remote)) = published(dir.path()).await else {
            return;
        };
        let other = clone(dir.path(), "other").await;
        push_from(&other, "c.txt").await;
        act(&work, &Op::Refresh).await.expect("refresh");
        let s = look(&work).await;
        assert_eq!((s.behind, s.next()), (1, Some(Next::Pull)));

        // Behind, with work in progress: the commit comes first (the table above), and then
        // the branches have diverged.
        std::fs::write(work.join("d.txt"), "d\n").expect("write");
        act(&work, &Op::Commit("d".into())).await.expect("commit");
        // Diverged: the pull merges, then the push goes through.
        assert_eq!(look(&work).await.next(), Some(Next::Pull));
        act(&work, &Op::Pull).await.expect("pull");
        let s = look(&work).await;
        assert_eq!((s.behind, s.next()), (0, Some(Next::Push)));
        act(&work, &Op::Push).await.expect("push");
        assert!(work.join("c.txt").exists());
        assert_eq!(rev(&work, "HEAD").await, rev(&remote, "main").await);
    });
}

/// Commit and push never pushes what was not committed, and a refused push keeps the commit.
#[test]
fn commit_and_push_pushes_only_a_commit_that_went_through() {
    let rt = rt();
    let dir = tempfile::tempdir().expect("tempdir");
    rt.block_on(async {
        let Some((work, remote)) = published(dir.path()).await else {
            return;
        };
        let published = rev(&remote, "main").await;

        // Nothing to commit: git says so, and nothing is pushed.
        assert!(matches!(
            act(&work, &Op::CommitPush("empty".into())).await,
            Err(GitError::Failed(_))
        ));
        assert_eq!(rev(&remote, "main").await, published);

        // Someone pushed meanwhile, not fetched yet: the commit is made, the push is refused,
        // and the error says the commit is kept.
        let other = clone(dir.path(), "other").await;
        push_from(&other, "theirs.txt").await;
        let theirs = rev(&remote, "main").await;
        std::fs::write(work.join("a.txt"), "mine\n").expect("write");
        let result = act(&work, &Op::CommitPush("mine".into())).await;
        assert!(
            matches!(&result, Err(GitError::NotPushed(why)) if matches!(**why, GitError::Failed(_))),
            "{result:?}"
        );
        let s = look(&work).await;
        assert!(s.changes.is_empty(), "the commit is kept");
        assert_eq!(s.ahead, 1);
        assert_eq!(rev(&remote, "main").await, theirs);
    });
}
