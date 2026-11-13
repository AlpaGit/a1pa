//! Where each folder's repository was found, kept: a look or an action asks git again only when
//! the answer may have changed (a git process costs tens of milliseconds under Windows, and a
//! sync takes some twenty of these answers). The answer holds while the git folder found is still
//! there and no `.git` came between the folder and the top found (a repository made inside it);
//! anything else, or a path that does not read as under that top, asks git again. a1pa never sets
//! `GIT_DIR` or `GIT_WORK_TREE`, which would make git look elsewhere.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use crate::Repo;

/// Each folder asked about, and the top and git folder git found for it.
static FOUND: Mutex<Option<HashMap<PathBuf, (PathBuf, PathBuf)>>> = Mutex::new(None);

/// The repository found for `folder` before, when it still holds.
pub(crate) fn known(folder: &Path) -> Option<Repo> {
    let (root, git_dir) = {
        let found = FOUND.lock().unwrap_or_else(|e| e.into_inner());
        // Cloned: the answer leaves the lock, two short paths.
        found.as_ref()?.get(folder).cloned()?
    };
    let holds = git_dir.is_dir()
        && points_at(&root, &git_dir)
        && match folder.ancestors().position(|a| a == root) {
            // Every folder below the top: none made a repository of its own since.
            Some(below) => folder
                .ancestors()
                .take(below)
                .all(|a| !a.join(".git").exists()),
            None => false,
        };
    holds.then_some(Repo { root, git_dir })
}

/// Whether `root`'s `.git` still leads to `git_dir`: the folder itself, or, for a linked
/// working copy or a submodule, a file whose `gitdir:` line names it (a copy made again at the
/// same place gets a git folder of another name), even relative to it (a submodule's always
/// is).
fn points_at(root: &Path, git_dir: &Path) -> bool {
    let dot = root.join(".git");
    if dot.is_dir() {
        return same(&dot, git_dir);
    }
    // Read whole: a line or two.
    std::fs::read_to_string(&dot).is_ok_and(|text| {
        text.lines()
            .find_map(|l| l.strip_prefix("gitdir:"))
            .is_some_and(|named| same(&root.join(named.trim()), git_dir))
    })
}

/// Whether `a` and `b` are the same folder: as written, else once each is resolved (`..`, a
/// link, the other way of writing a drive), with no git run.
fn same(a: &Path, b: &Path) -> bool {
    a == b
        || matches!(
            (std::fs::canonicalize(a), std::fs::canonicalize(b)),
            (Ok(a), Ok(b)) if a == b
        )
}

/// How many answers are kept at most: a1pa's working copies come and go, and past this the
/// answers start again from none (each costs one git process to find again).
const KEPT_MAX: usize = 512;

/// Keeps what git found for `folder`.
pub(crate) fn keep(folder: &Path, repo: &Repo) {
    let mut found = FOUND.lock().unwrap_or_else(|e| e.into_inner());
    // Owned: the map keeps the folder and the answer past the call, a few short paths each.
    let map = found.get_or_insert_with(HashMap::new);
    if map.len() >= KEPT_MAX {
        map.clear();
    }
    map.insert(
        folder.to_path_buf(),
        (repo.root.clone(), repo.git_dir.clone()),
    );
}

#[cfg(test)]
mod tests {
    use crate::tests::{empty_repo, rt};

    /// The answer is kept, never past a repository made inside the folder since, nor past one
    /// gone: each is found at the next look.
    #[test]
    fn a_repository_made_or_gone_inside_a_folder_is_found_at_once() {
        let rt = rt();
        let dir = tempfile::tempdir().expect("tempdir");
        rt.block_on(async {
            let outer = dir.path().join("outer");
            if !empty_repo(&outer).await {
                return;
            }
            let inner = outer.join("inner");
            std::fs::create_dir_all(&inner).expect("dir");
            let top = |at: &std::path::Path| {
                // Owned: the folder's name past the answer.
                let at = at.to_path_buf();
                async move {
                    let repo = crate::find(&at).await.expect("a repository");
                    repo.root
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                }
            };
            assert_eq!(top(&inner).await.as_deref(), Some("outer"));
            assert_eq!(top(&inner).await.as_deref(), Some("outer"), "kept");
            assert!(empty_repo(&inner).await);
            assert_eq!(top(&inner).await.as_deref(), Some("inner"), "made inside");
            std::fs::remove_dir_all(inner.join(".git")).expect("gone");
            assert_eq!(top(&inner).await.as_deref(), Some("outer"), "gone");

            // A folder whose `.git` names its git folder relative to it, as a submodule's does:
            // the answer is kept all the same.
            let beside = dir.path().join("beside");
            std::fs::create_dir_all(&beside).expect("dir");
            std::fs::write(
                beside.join(".git"),
                "gitdir: ../outer/.git
",
            )
            .expect("gitfile");
            crate::find(&beside).await.expect("a repository");
            assert!(super::known(&beside).is_some(), "kept");
        });
    }
}
