//! Taking back a branch just created, against real repositories in temporary folders (no
//! network), and how the fetch the user asks for runs.
use super::tests::{empty_repo, glance, repo, rev, rt};
use super::*;
use crate::act::fetch_mode;
use crate::run::{BACKGROUND_ENV, Mode, command};

/// Whether the local branch exists.
async fn has_branch(path: &Path, name: &str) -> bool {
    let branch = format!("refs/heads/{name}");
    git(path, &["rev-parse", "--verify", "--quiet", &branch], LOCAL)
        .await
        .is_ok()
}

/// The undo of a branch just created: HEAD goes back where it was and the branch goes, the work
/// in progress untouched.
#[test]
fn a_branch_just_created_is_taken_back() {
    let rt = rt();
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path();
    rt.block_on(async {
        if !repo(path).await {
            return;
        }
        std::fs::write(path.join("a.txt"), "in progress\n").expect("write");
        let back = glance(path).await.head;
        assert_eq!(back, Head::Branch("main".into()));
        act(path, &Op::Create("feat".into())).await.expect("create");
        assert_eq!(glance(path).await.head, Head::Branch("feat".into()));

        let undo = Op::UndoCreate {
            name: "feat".into(),
            back,
        };
        act(path, &undo).await.expect("undo");
        let s = glance(path).await;
        assert_eq!(s.head, Head::Branch("main".into()));
        assert!(!has_branch(path, "feat").await);
        assert_eq!(s.changes.len(), 1, "the work in progress stays");
        assert_eq!(
            std::fs::read_to_string(path.join("a.txt")).expect("read"),
            "in progress\n"
        );

        // Taken back twice (the branch is already gone): nothing more happens.
        act(path, &undo).await.expect("undo again");
        assert_eq!(glance(path).await.head, Head::Branch("main".into()));
    });
}

/// Work committed on the new branch since is never lost: HEAD goes back, the branch stays.
#[test]
fn a_branch_with_commits_of_its_own_stays() {
    let rt = rt();
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path();
    rt.block_on(async {
        if !repo(path).await {
            return;
        }
        act(path, &Op::Create("feat".into())).await.expect("create");
        std::fs::write(path.join("b.txt"), "b\n").expect("write");
        act(path, &Op::Commit("b".into())).await.expect("commit");
        let made = rev(path, "feat").await;

        act(
            path,
            &Op::UndoCreate {
                name: "feat".into(),
                back: Head::Branch("main".into()),
            },
        )
        .await
        .expect("undo");
        assert_eq!(glance(path).await.head, Head::Branch("main".into()));
        assert_eq!(rev(path, "feat").await, made);
    });
}

/// Made from a detached HEAD: back to exactly that.
#[test]
fn a_branch_made_off_a_detached_head_goes_back_there() {
    let rt = rt();
    let dir = tempfile::tempdir().expect("tempdir");
    rt.block_on(async {
        let detached = dir.path();
        if !repo(detached).await {
            return;
        }
        git(detached, &["switch", "--quiet", "--detach"], LOCAL)
            .await
            .expect("detach");
        let back = glance(detached).await.head;
        assert!(matches!(back, Head::Detached(_)), "{back:?}");
        act(detached, &Op::Create("feat".into()))
            .await
            .expect("create");
        act(
            detached,
            &Op::UndoCreate {
                name: "feat".into(),
                back: back.clone(),
            },
        )
        .await
        .expect("undo");
        assert_eq!(glance(detached).await.head, back);
        assert!(!has_branch(detached, "feat").await);
    });
}

/// Made in a repository without commits: back to its unborn branch.
#[test]
fn a_branch_made_in_an_empty_repository_goes_back_there() {
    let rt = rt();
    let dir = tempfile::tempdir().expect("tempdir");
    rt.block_on(async {
        let empty = dir.path();
        if !empty_repo(empty).await {
            return;
        }
        act(empty, &Op::Create("feat".into()))
            .await
            .expect("create");
        assert_eq!(glance(empty).await.head, Head::Unborn("feat".into()));
        act(
            empty,
            &Op::UndoCreate {
                name: "feat".into(),
                back: Head::Unborn("main".into()),
            },
        )
        .await
        .expect("undo");
        assert_eq!(glance(empty).await.head, Head::Unborn("main".into()));
    });
}

/// The Refresh the user asks for runs as their pull does (their credential setup may ask); only
/// the fetch nobody asked for is kept from showing anything.
#[test]
fn a_refresh_the_user_asks_for_uses_their_credentials() {
    assert_eq!(fetch_mode(true, false), Mode::Asked);
    assert_eq!(fetch_mode(true, true), Mode::Asked);
    assert_eq!(
        fetch_mode(false, false),
        Mode::Background { batch_ssh: true }
    );
    assert_eq!(
        fetch_mode(false, true),
        Mode::Background { batch_ssh: false }
    );
    let asked = command(Path::new("."), &["fetch"], fetch_mode(true, false));
    for (key, _) in BACKGROUND_ENV {
        assert!(
            !asked
                .as_std()
                .get_envs()
                .any(|(k, _)| k.to_string_lossy() == *key),
            "{key}"
        );
    }
    assert!(Op::Refresh.is_network());
    // That it does fetch: `behind_the_remote_a_pull_merges_after_the_commit`.
}
