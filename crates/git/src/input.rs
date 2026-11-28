//! What a commit message is written from: the changes a commit would take now (the staged ones,
//! or everything when nothing is staged, as `act` commits), the files it would add that git
//! does not follow yet, and the latest subjects for the repository's style. Read only: the index
//! and the files are left as they are.

use std::path::{Path, PathBuf};

use crate::quick::quick_followed;
use crate::run::{GitError, bounded, git};
use crate::{LOCAL, find};

/// How many recent subjects are read, and how many new files at most, each read up to
/// `NEW_FILE_BYTES` (text only: a binary file is named, not read).
const SUBJECTS: usize = 20;
const NEW_FILES: usize = 20;
const NEW_FILE_BYTES: usize = 2048;

/// The repository's changes as a commit would take them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CommitInput {
    /// The repository's root.
    pub root: PathBuf,
    /// The diff of what a commit takes now: whole, or its head and its tail with the bytes
    /// between them never read into memory (`diff_dropped`).
    pub diff: String,
    pub diff_dropped: usize,
    /// Files a commit would add that git does not follow yet: their path and their beginning
    /// (empty for a binary file).
    pub new_files: Vec<(String, String)>,
    /// The latest commit subjects, newest first.
    pub subjects: Vec<String>,
}

/// Reads what a commit of `folder`'s repository would take now; of the diff, `keep` bytes at
/// most at each end.
pub async fn commit_input(folder: &Path, keep: usize) -> Result<CommitInput, GitError> {
    let repo = find(folder).await?;
    // What is staged, the operation under way and whether HEAD has a commit yet: one git
    // process, which leaves the files git does not follow to `ls-files` below.
    let s = quick_followed(&repo).await?;
    let root = repo.root;
    let born = s.oid.is_some();
    // What the user staged is what a commit takes; with nothing staged (or a merge to end),
    // everything goes, files git does not follow yet too.
    let everything = s.staged() == 0 || s.operation.is_some();
    // The index kept as it is (`run::KEEP_INDEX`): a message is written while a sync may work.
    let diff_args: &[&str] = match (everything, born) {
        (true, true) => &[
            "-c",
            crate::run::KEEP_INDEX,
            "diff",
            "--no-ext-diff",
            "HEAD",
        ],
        _ => &["diff", "--no-ext-diff", "--cached"],
    };
    // Head and tail, joined: the reader cuts between them, where the dropped bytes were.
    let (head, tail, diff_dropped) = bounded(&root, diff_args, LOCAL, keep).await?;
    let diff = head + &tail;
    let mut new_files = Vec::new();
    if everything {
        let out = git(
            &root,
            &["ls-files", "--others", "--exclude-standard", "-z"],
            LOCAL,
        )
        .await
        .unwrap_or_default();
        for path in out.split('\0').filter(|p| !p.is_empty()).take(NEW_FILES) {
            new_files.push((path.to_string(), beginning(&root.join(path))));
        }
    }
    let subjects = if born {
        git(
            &root,
            &["log", "-n", &SUBJECTS.to_string(), "--format=%s"],
            LOCAL,
        )
        .await
        .unwrap_or_default()
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(str::to_string)
        .collect()
    } else {
        Vec::new()
    };
    Ok(CommitInput {
        root,
        diff,
        diff_dropped,
        new_files,
        subjects,
    })
}

/// How many of a branch's commits a pull request is written from, at most.
const PR_COMMITS: usize = 50;

/// What a pull request is written from: the branch's commits since the default branch, and
/// what they change.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PrInput {
    pub root: PathBuf,
    /// The branch it goes to (`origin/main`).
    pub base: String,
    /// Each commit's message (its subject, then its body), oldest first.
    pub commits: Vec<String>,
    /// The diff from where the branch left the base: its head and its tail, the bytes between
    /// them never read into memory (`diff_dropped`).
    pub diff: String,
    pub diff_dropped: usize,
}

/// Reads what a pull request of `folder`'s branch would hold, against `base` (None: the
/// remote's default branch, else `origin/main` or `origin/master`); of the diff, `keep` bytes
/// at most at each end.
pub async fn pr_input(folder: &Path, base: Option<&str>, keep: usize) -> Result<PrInput, GitError> {
    let repo = find(folder).await?;
    let root = repo.root;
    // Owned: the base's names, tried in turn.
    let mut tries: Vec<String> = Vec::new();
    if let Some(b) = base {
        tries.push(b.to_string());
    }
    if let Some(b) = crate::default_branch(&root).await {
        tries.push(format!("origin/{b}"));
    }
    tries.extend(["origin/main".to_string(), "origin/master".to_string()]);
    let mut found = None;
    for b in tries {
        let known = git(&root, &["rev-parse", "--verify", "--quiet", &b], LOCAL)
            .await
            .is_ok();
        if known {
            found = Some(b);
            break;
        }
    }
    let base = found.ok_or_else(|| GitError::Failed("no base branch to compare with".into()))?;
    // Allocated: the range, once.
    let range = format!("{base}..HEAD");
    let log = git(
        &root,
        &[
            "log",
            "--reverse",
            "-n",
            &PR_COMMITS.to_string(),
            "--format=%B%x00",
            &range,
        ],
        LOCAL,
    )
    .await?;
    let commits = log
        .split('\0')
        .map(str::trim)
        .filter(|c| !c.is_empty())
        // Owned: each message past git's output.
        .map(str::to_string)
        .collect();
    // From where the branch left the base: what its pull request changes.
    let diff_range = format!("{base}...HEAD");
    let (head, tail, diff_dropped) =
        bounded(&root, &["diff", "--no-ext-diff", &diff_range], LOCAL, keep).await?;
    Ok(PrInput {
        root,
        base,
        commits,
        diff: head + &tail,
        diff_dropped,
    })
}

/// A new file's beginning, if it is text; empty otherwise.
fn beginning(path: &Path) -> String {
    use std::io::Read;
    let mut head = vec![0u8; NEW_FILE_BYTES];
    let n = std::fs::File::open(path)
        .and_then(|mut f| f.read(&mut head))
        .unwrap_or(0);
    head.truncate(n);
    if head.contains(&0) {
        return String::new();
    }
    // A cut in the middle of a character loses only that character.
    match String::from_utf8(head) {
        Ok(text) => text,
        Err(e) => {
            let ok = e.utf8_error().valid_up_to();
            String::from_utf8_lossy(&e.into_bytes()[..ok]).into_owned()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::{repo, rt};
    use crate::{Op, act};

    /// Nothing staged: the whole change and the new files; something staged: that alone. The
    /// subjects come newest first.
    #[test]
    fn a_commit_message_reads_what_the_commit_takes() {
        let rt = rt();
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path();
        rt.block_on(async {
            if !repo(path).await {
                return;
            }
            std::fs::write(path.join("b.txt"), "second\n").expect("write");
            act(path, &Op::Commit("add b".into()))
                .await
                .expect("commit");
            std::fs::write(path.join("a.txt"), "base\nchanged\n").expect("write");
            std::fs::write(path.join("new.rs"), "fn main() {}\n").expect("write");
            std::fs::write(path.join("blob.bin"), [0u8, 1, 2]).expect("write");

            let all = commit_input(path, 1 << 20).await.expect("input");
            assert!(all.diff.contains("+changed"), "{}", all.diff);
            assert!(
                all.new_files
                    .contains(&("new.rs".into(), "fn main() {}\n".into()))
            );
            assert!(all.new_files.contains(&("blob.bin".into(), String::new())));
            assert_eq!(all.subjects, ["add b", "base"]);

            // A large change is read within bounds: its head and its tail, the rest counted.
            let big: String = (0..5000).map(|k| format!("line {k}\n")).collect();
            std::fs::write(path.join("a.txt"), &big).expect("write");
            let bounded = commit_input(path, 4096).await.expect("input");
            assert!(bounded.diff.len() <= 2 * 4096, "{}", bounded.diff.len());
            assert!(bounded.diff_dropped > 40_000, "{}", bounded.diff_dropped);
            assert!(bounded.diff.starts_with("diff --git"));
            assert!(bounded.diff.trim_end().ends_with("+line 4999"));
            std::fs::write(path.join("a.txt"), "base\nchanged\n").expect("write");

            git(path, &["add", "new.rs"], LOCAL).await.expect("add");
            let staged = commit_input(path, 1 << 20).await.expect("input");
            assert!(staged.diff.contains("fn main()"), "{}", staged.diff);
            assert!(!staged.diff.contains("+changed"), "only what is staged");
            assert!(staged.new_files.is_empty());
        });
    }

    /// A repository with no commit yet: what it holds is new, and there is no subject.
    #[test]
    fn a_first_commit_reads_its_new_files() {
        let rt = rt();
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path();
        rt.block_on(async {
            if !crate::tests::empty_repo(path).await {
                return;
            }
            std::fs::write(path.join("readme.md"), "# Hello\n").expect("write");
            let input = commit_input(path, 1 << 20).await.expect("input");
            assert_eq!(input.new_files, [("readme.md".into(), "# Hello\n".into())]);
            assert!(input.subjects.is_empty());
        });
    }
}
