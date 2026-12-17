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
        crate::run::blocking_command()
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
    empty: tempfile::Tree,
    /// One commit, an identity of its own, on branch `main`.
    repo: tempfile::Tree,
    /// `work`, that repository, with a bare `remote.git` as its `origin`, nothing pushed yet.
    remote: tempfile::Tree,
    /// The same once `main` went to the remote, and follows it.
    published: tempfile::Tree,
    /// Another clone of the published remote, with an identity of its own.
    other: tempfile::Tree,
    /// `published` once that clone, in `other`, pushed its commit of `theirs.txt`: the remote
    /// gone ahead, not fetched yet.
    theirs: tempfile::Tree,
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
    // Line endings as the tests write them: every repository below starts from this one, but
    // the clone `other`, which says so as it is made.
    tempfile::keep_line_endings(&empty).expect("its line endings kept");
    let empty = tempfile::Tree::take(&empty, &empty);

    let repo = at("repo");
    empty.put(&repo, &repo);
    own_config(&repo.join(".git"), "Test");
    std::fs::write(repo.join("a.txt"), "base\n").expect("write");
    git_now(&repo, &["add", "--all"]);
    git_now(&repo, &["commit", "--quiet", "--message", "base"]);
    let repo = tempfile::Tree::take(&repo, &repo);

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
    // No `gc --auto` after each push it receives: a git process more per push.
    configure(
        &bare,
        "[maintenance]\n\tauto = false\n[receive]\n\tautogc = false\n",
    );
    // What `git remote add origin` writes (forward slashes: a backslash escapes in a config).
    configure(
        &base.join("work").join(".git"),
        &format!(
            "[remote \"origin\"]\n\turl = \"{}\"\n\tfetch = +refs/heads/*:refs/remotes/origin/*\n",
            bare_s.replace('\\', "/")
        ),
    );
    let remote = tempfile::Tree::take(&base, &base);

    let base = at("published");
    remote.put(&base, &base);
    let work = base.join("work");
    git_now(
        &work,
        &["push", "--quiet", "--set-upstream", "origin", "main"],
    );
    let published = tempfile::Tree::take(&base, &base);
    let other = base.join("other");
    git_now(
        &base,
        &[
            "clone",
            "--quiet",
            // Line endings as written from its first checkout on, whatever the machine's git
            // says (`tempfile::keep_line_endings`): kept in its configuration too.
            "--config",
            "core.autocrlf=false",
            &base.join("remote.git").to_string_lossy(),
            &other.to_string_lossy(),
        ],
    );
    own_config(&other.join(".git"), "Other");
    let other_tree = tempfile::Tree::take(&other, &base);

    let base = at("theirs");
    published.put(&base, &base);
    let other = base.join("other");
    other_tree.put(&other, &base);
    std::fs::write(other.join("theirs.txt"), "theirs\n").expect("write");
    git_now(&other, &["add", "--all"]);
    git_now(&other, &["commit", "--quiet", "--message", "theirs.txt"]);
    git_now(&other, &["push", "--quiet"]);
    Fixtures {
        empty,
        repo,
        remote,
        published,
        other: other_tree,
        theirs: tempfile::Tree::take(&base, &base),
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

/// `published` with someone else's commit of `theirs.txt` on the remote, pushed from their clone
/// in `dir/other` and not fetched yet: (`work`, `remote.git`, `other`).
pub(super) async fn theirs_pushed(dir: &Path) -> Option<(PathBuf, PathBuf, PathBuf)> {
    let f = fixtures()?;
    f.theirs.put(dir, dir);
    Some((dir.join("work"), dir.join("remote.git"), dir.join("other")))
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

/// The panel's look (four git processes): for what only it reads, the branches, the remotes and
/// the main action; `glance` reads the rest in one.
pub(super) async fn look(path: &Path) -> Status {
    match probe(path).await {
        Probe::Repo(s) => s,
        other => panic!("a repository, not {other:?}"),
    }
}

/// The branch, what it follows and where it stands, what changed and the operation under way, as
/// an action reads them: one git process (`quick`).
pub(super) async fn glance(path: &Path) -> crate::quick::Quick {
    let repo = find(path).await.expect("a repository");
    crate::quick::quick(&repo).await.expect("its state")
}

pub(super) async fn rev(path: &Path, name: &str) -> String {
    git(path, &["rev-parse", name], LOCAL)
        .await
        .expect("rev-parse")
        .trim()
        .to_string()
}

/// Several revisions of one repository, by one git process.
pub(super) async fn revs<const N: usize>(path: &Path, names: [&str; N]) -> [String; N] {
    let args: Vec<&str> = std::iter::once("rev-parse").chain(names).collect();
    let out = git(path, &args, LOCAL).await.expect("rev-parse");
    let mut lines = out.lines().map(|l| l.trim().to_string());
    std::array::from_fn(|_| lines.next().expect("one line per revision"))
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
        let Some((work, remote, _)) = theirs_pushed(dir.path()).await else {
            return;
        };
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
        assert!(work.join("theirs.txt").exists());
        assert_eq!(rev(&work, "HEAD").await, rev(&remote, "main").await);
    });
}

/// Commit and push never pushes what was not committed, and a refused push keeps the commit.
#[test]
fn commit_and_push_pushes_only_a_commit_that_went_through() {
    let rt = rt();
    let dir = tempfile::tempdir().expect("tempdir");
    rt.block_on(async {
        // Someone pushed meanwhile, not fetched yet.
        let Some((work, remote, _)) = theirs_pushed(dir.path()).await else {
            return;
        };
        let theirs = rev(&remote, "main").await;

        // Nothing to commit: git says so, and nothing is pushed.
        assert!(matches!(
            act(&work, &Op::CommitPush("empty".into())).await,
            Err(GitError::Failed(_))
        ));
        assert_eq!(rev(&remote, "main").await, theirs);

        // The commit is made, the push is refused, and the error says the commit is kept.
        std::fs::write(work.join("a.txt"), "mine\n").expect("write");
        let result = act(&work, &Op::CommitPush("mine".into())).await;
        assert!(
            matches!(&result, Err(GitError::NotPushed(why)) if matches!(**why, GitError::Failed(_))),
            "{result:?}"
        );
        let s = glance(&work).await;
        assert!(s.changes.is_empty(), "the commit is kept");
        assert_eq!(s.ahead, 1);
        assert_eq!(rev(&remote, "main").await, theirs);
    });
}
