//! The references an operation moves as it goes on, read just before and just after, so Undo
//! puts back each one it moved: the branch it works on (HEAD's, a rebase's `head-name`), the
//! branches a rebase's `--update-refs` (or `rebase.updateRefs`) moves with it, the labels of
//! `--rebase-merges` (`refs/rewritten/`, made as it goes and deleted at its end), and the notes
//! git copies to rewritten commits when `notes.rewriteRef` asks it to. No other branch is read:
//! one moved meanwhile by someone else (a commit in another worktree) is never taken back. A
//! reference moved since refuses the Undo before anything changes.

use std::collections::BTreeMap;
use std::path::Path;

use crate::LOCAL;
use crate::run::{GitError, Mode, clean, command, git};

/// The references read, each name with its commit, by name.
pub(super) type Refs = Vec<(String, String)>;

/// A reference the operation moved: where it was before it went on, and where it left it (None:
/// absent).
#[derive(Debug)]
pub(super) struct Moved {
    pub name: String,
    pub before: Option<String>,
    pub after: Option<String>,
}

/// What an operation may move: references by name, and families by their prefix.
pub(super) struct Tracked {
    names: Vec<String>,
    prefixes: Vec<&'static str>,
}

/// The references the operation in `git_dir` may move as it goes on; `head` is the branch HEAD
/// is on, if any.
pub(super) async fn tracked(root: &Path, git_dir: &Path, head: Option<&str>) -> Tracked {
    // A handful of names, gathered once per operation gone on.
    let mut names: Vec<String> = head.into_iter().map(str::to_string).collect();
    for d in ["rebase-merge", "rebase-apply"] {
        if let Ok(name) = std::fs::read_to_string(git_dir.join(d).join("head-name")) {
            // Owned: the name outlives the file read.
            names.push(name.trim().to_string());
        }
    }
    if let Ok(file) = std::fs::read_to_string(git_dir.join("rebase-merge").join("update-refs")) {
        names.extend(update_refs(&file));
    }
    names.retain(|n| n.starts_with("refs/"));
    names.sort_unstable();
    names.dedup();
    // A few prefixes, once.
    let mut prefixes = vec!["refs/rewritten/"];
    // Notes follow rewritten commits only where the user's configuration says which.
    let notes = git(root, &["config", "--get-all", "notes.rewriteRef"], LOCAL).await;
    if notes.is_ok_and(|n| !n.trim().is_empty()) {
        prefixes.push("refs/notes/");
    }
    Tracked { names, prefixes }
}

/// The branches `rebase-merge/update-refs` names (each with its value before and after, a line
/// each).
fn update_refs(file: &str) -> impl Iterator<Item = String> + '_ {
    file.lines()
        .step_by(3)
        .map(str::trim)
        .filter(|l| !l.is_empty())
        // Owned: the names outlive the file read.
        .map(str::to_string)
}

impl Tracked {
    /// Where each reference is now; a symbolic one (a branch that names another) counts as the
    /// one it names.
    pub(super) async fn read(&self, root: &Path) -> Result<Refs, GitError> {
        let names = self.names.iter().map(String::as_str);
        read_refs(root, names.chain(self.prefixes.iter().copied())).await
    }
}

/// Where the references matching `patterns` are now (no pattern: none), symbolic ones as the
/// ones they name, each once.
async fn read_refs<'a>(
    root: &Path,
    patterns: impl Iterator<Item = &'a str>,
) -> Result<Refs, GitError> {
    // A handful of words, gathered once per read.
    let args: Vec<&str> = [
        "for-each-ref",
        "--format=%(objectname) %(refname) %(symref)",
    ]
    .into_iter()
    .chain(patterns)
    .collect();
    if args.len() == 2 {
        return Ok(Vec::new());
    }
    let out = git(root, &args, LOCAL).await?;
    // Built once per read: a name and its commit for each reference.
    let mut refs: Refs = Vec::new();
    for line in out.lines() {
        let mut words = line.split(' ');
        let (Some(sha), Some(name)) = (words.next(), words.next()) else {
            continue;
        };
        let name = words.next().filter(|s| !s.is_empty()).unwrap_or(name);
        if !refs.iter().any(|(n, _)| n == name) {
            // Owned: the names outlive git's output, kept in the snapshot.
            refs.push((name.to_string(), sha.to_string()));
        }
    }
    Ok(refs)
}

/// The references that differ between `before` and `after`.
pub(super) fn moved(before: &Refs, after: &Refs) -> Vec<Moved> {
    // Both sides by name, borrowed: built once per operation gone on.
    let mut all: BTreeMap<&str, (Option<&str>, Option<&str>)> = BTreeMap::new();
    for (name, sha) in before {
        all.entry(name).or_default().0 = Some(sha);
    }
    for (name, sha) in after {
        all.entry(name).or_default().1 = Some(sha);
    }
    all.into_iter()
        .filter(|(_, (b, a))| b != a)
        // Owned: kept in the snapshot until Undo (a few names and commits).
        .map(|(name, (b, a))| Moved {
            name: name.to_string(),
            before: b.map(str::to_string),
            after: a.map(str::to_string),
        })
        .collect()
}

/// The references still to put back: each must be where the operation left it, or already back
/// where it was (an Undo that stopped halfway, tried again). Anything else refuses: a branch
/// moved since is named, anything else says the repository changed.
pub(super) async fn still_moved<'m>(
    root: &Path,
    moved: &'m [Moved],
) -> Result<Vec<&'m Moved>, GitError> {
    let now = read_refs(root, moved.iter().map(|m| m.name.as_str())).await?;
    // Borrowed from the snapshot: the few references to put back.
    let mut out = Vec::new();
    for m in moved {
        let at = now
            .iter()
            .find(|(n, _)| *n == m.name)
            .map(|(_, s)| s.as_str());
        if at == m.after.as_deref() {
            out.push(m);
        } else if at != m.before.as_deref() {
            return Err(match m.name.strip_prefix("refs/heads/") {
                // Owned: the error outlives the snapshot's borrow (a branch's name).
                Some(branch) => GitError::BranchMoved(branch.to_string()),
                None => GitError::Moved,
            });
        }
    }
    Ok(out)
}

/// Puts each reference back where it was, each only from where the operation left it (a move
/// made between the check and now fails rather than being dropped), all in one transaction: if
/// one cannot be put back, none is.
pub(super) async fn put_back(root: &Path, moved: &[&Moved]) -> Result<(), GitError> {
    use std::fmt::Write as _;
    use tokio::io::AsyncWriteExt;
    // Git's transaction, a line per reference, written once.
    let mut lines = String::new();
    for m in moved {
        let name = &m.name;
        // Writing to a String cannot fail.
        let _ = match (m.before.as_deref(), m.after.as_deref()) {
            (Some(before), Some(after)) => writeln!(lines, "update {name} {before} {after}"),
            // Made by the operation: it goes.
            (None, Some(after)) => writeln!(lines, "delete {name} {after}"),
            // Deleted by the operation (a label at a rebase's end): made again, only if absent.
            (Some(before), None) => writeln!(lines, "create {name} {before}"),
            (None, None) => Ok(()),
        };
    }
    if lines.is_empty() {
        return Ok(());
    }
    // The system's words, as git's would be.
    let failed = |e: std::io::Error| GitError::Failed(e.to_string());
    let mut child = command(root, &["update-ref", "--stdin"], Mode::Asked)
        .stdin(std::process::Stdio::piped())
        .spawn()
        .map_err(failed)?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin.write_all(lines.as_bytes()).await.map_err(failed)?;
    }
    let out = tokio::time::timeout(LOCAL, child.wait_with_output())
        .await
        .map_err(|_| GitError::Timeout)?
        .map_err(failed)?;
    if out.status.success() {
        Ok(())
    } else {
        Err(GitError::Failed(clean(&String::from_utf8_lossy(
            &out.stderr,
        ))))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each branch `update-refs` names, its two values left out.
    #[test]
    fn update_refs_names_its_branches() {
        let (one, zero) = ("1".repeat(40), "0".repeat(40));
        let file = format!("refs/heads/a\n{one}\n{zero}\nrefs/heads/b\n{zero}\n{zero}\n");
        let names: Vec<String> = update_refs(&file).collect();
        assert_eq!(names, ["refs/heads/a", "refs/heads/b"]);
    }
}
