//! Existing copies for integration tests: worktree creation is covered separately. Two git
//! trees are built once, then their files and a conversation's public metadata are written.

use super::*;
use crate::copies::WorkCopy;

struct Prepared {
    tree: tempfile::Tree,
    at: String,
}

pub(super) fn copy_in(
    data: &Path,
    repos: &Path,
    remote_base: bool,
) -> Option<(std::path::PathBuf, String, WorkCopy)> {
    static LOCAL: std::sync::OnceLock<Option<Prepared>> = std::sync::OnceLock::new();
    static REMOTE: std::sync::OnceLock<Option<Prepared>> = std::sync::OnceLock::new();
    let cache = if remote_base { &REMOTE } else { &LOCAL };
    let prepared = cache.get_or_init(|| prepare(remote_base)).as_ref()?;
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
        base: if remote_base { "origin/main" } else { "main" }.into(),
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

fn prepare(remote_base: bool) -> Option<Prepared> {
    let dir = tempfile::tempdir().expect("the cached integration fixture's folder");
    let work = apart(dir.path())?;
    git(&work, &["commit", "--quiet", "-am", "ours"]).expect("the fixture's main commit");
    let base = if remote_base {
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
    let at = git(&work, &["rev-parse", base])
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
            base,
        ],
    )
    .expect("the fixture's linked worktree");
    std::fs::write(path.join("a.txt"), "top\ncopy\nbottom\n").expect("the fixture's copied text");
    std::fs::write(path.join("logo.png"), b"\0copy").expect("the fixture's copied binary");
    git(&path, &["commit", "--quiet", "-am", "copy"]).expect("the fixture's copied commit");
    Some(Prepared {
        tree: tempfile::Tree::take(dir.path(), dir.path()),
        at,
    })
}
