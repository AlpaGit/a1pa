//! Existing copies for integration tests: worktree creation is covered separately. Each git tree
//! is built once, then its files and a conversation's public metadata are written.

use super::*;
use crate::copies::WorkCopy;

struct Prepared {
    tree: tempfile::Tree,
    at: String,
}

/// Where a copy starts, the remote gone ahead of `main` on `a.txt` and `logo.png` in each case.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Base {
    /// `main` with a commit of its own to the same files: integrating means resolving.
    Local,
    /// `origin/main` as fetched, `main` with that commit of its own.
    Remote,
    /// `main` as pushed, the copy's commit to a file of its own: nothing to resolve anywhere,
    /// and a rebase onto the remote replays it cleanly.
    Clean,
}

pub(super) fn copy_in(
    data: &Path,
    repos: &Path,
    base: Base,
) -> Option<(std::path::PathBuf, String, WorkCopy)> {
    static LOCAL: std::sync::OnceLock<Option<Prepared>> = std::sync::OnceLock::new();
    static REMOTE: std::sync::OnceLock<Option<Prepared>> = std::sync::OnceLock::new();
    static CLEAN: std::sync::OnceLock<Option<Prepared>> = std::sync::OnceLock::new();
    let cache = match base {
        Base::Local => &LOCAL,
        Base::Remote => &REMOTE,
        Base::Clean => &CLEAN,
    };
    let prepared = cache.get_or_init(|| prepare(base)).as_ref()?;
    prepared.tree.put(repos, repos);
    let work = repos.join("work");
    let path = repos.join("copy");
    let git_dir = work.join(".git/worktrees/copy");
    // Tree remaps configs; linked-worktree pointers are plain files, restored here directly.
    std::fs::write(
        path.join(".git"),
        format!("gitdir: {}\n", git_dir.display()),
    )
    .unwrap();
    std::fs::write(
        git_dir.join("gitdir"),
        format!("{}\n", path.join(".git").display()),
    )
    .unwrap();
    // Match the spelling git uses for repository roots, including on Windows.
    let git_path =
        |path: &Path| std::path::PathBuf::from(path.to_string_lossy().replace('\\', "/"));
    let copy = WorkCopy {
        repo: git_path(&work),
        path: git_path(&path),
        branch: "a1pa/integration-test".into(),
        base: if base == Base::Remote {
            "origin/main"
        } else {
            "main"
        }
        .into(),
        at: prepared.at.clone(),
        ..WorkCopy::default()
    };
    let mut meta = crate::conversations::fresh(
        crate::conversations::new_id(),
        Some(Pick {
            connector: "demo".into(),
            model: demo::MODEL.into(),
            effort: None,
            speed: None,
        }),
        None,
        String::new(),
        vec![copy.path.clone()],
    );
    meta.copy = Some(copy.clone());
    let dir = Paths::in_dir(data).conversations().join(&meta.id);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("meta.json"), serde_json::to_vec(&meta).unwrap()).unwrap();
    Some((work, meta.id, copy))
}

fn prepare(base: Base) -> Option<Prepared> {
    let dir = tempfile::tempdir().expect("the cached integration fixture's folder");
    let work = apart(dir.path())?;
    match base {
        Base::Clean => git(&work, &["checkout", "--", "a.txt", "logo.png"])
            .expect("the fixture's main as pushed"),
        Base::Local | Base::Remote => {
            git(&work, &["commit", "--quiet", "-am", "ours"]).expect("the fixture's main commit")
        }
    };
    let from = if base == Base::Remote {
        git(
            &work,
            &[
                "symbolic-ref",
                "refs/remotes/origin/HEAD",
                "refs/remotes/origin/main",
            ],
        )
        .expect("the fixture's remote default branch");
        git(&work, &["fetch", "--quiet", "origin", "main"])
            .expect("the fixture's remote base fetched");
        "origin/main"
    } else {
        "main"
    };
    let at = git(&work, &["rev-parse", from])
        .expect("the fixture's base commit")
        .trim()
        .to_owned();
    let path = dir.path().join("copy");
    git(
        &work,
        &[
            "worktree",
            "add",
            "--quiet",
            "-b",
            "a1pa/integration-test",
            &path.to_string_lossy(),
            from,
        ],
    )
    .expect("the fixture's linked worktree");
    if base == Base::Clean {
        std::fs::write(path.join("c.txt"), "copy\n").expect("the fixture's copied text");
        git(&path, &["add", "c.txt"]).expect("the fixture's copied file added");
    } else {
        std::fs::write(path.join("a.txt"), "top\ncopy\nbottom\n")
            .expect("the fixture's copied text");
        std::fs::write(path.join("logo.png"), b"\0copy").expect("the fixture's copied binary");
    }
    git(&path, &["commit", "--quiet", "-am", "copy"]).expect("the fixture's copied commit");
    Some(Prepared {
        tree: tempfile::Tree::take(dir.path(), dir.path()),
        at,
    })
}
