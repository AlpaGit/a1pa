//! The conflicts a merge, a rebase, a cherry-pick, a revert or `git am` stopped on, read for a
//! model to resolve; a file resolved written back and added, only if it still holds what was read;
//! the operation continued once nothing is left. Nothing is written until a file holds no
//! conflict marker any more.

use std::ops::Range;
use std::path::{Path, PathBuf};

use crate::hooks::How;
use crate::live::{Live, Phase, Progress};
use crate::run::{GitError, git};
use crate::{ChangeKind, HOOKS, LOCAL, Operation, find};

/// The lines kept on each side of a block, for the model to see where it sits.
const CONTEXT: usize = 20;
/// The subjects read on each side.
const SUBJECTS: &str = "8";

/// A block git could not merge, as the file holds it between its markers.
#[derive(Debug, PartialEq, Eq)]
pub struct Block {
    /// Where the block is in the file, its markers included.
    pub span: Range<usize>,
    /// What each side wrote, and what they both came from (None when git's markers do not say
    /// and the index cannot tell either).
    pub ours: String,
    pub base: Option<String>,
    pub theirs: String,
    /// The lines around it.
    pub before: String,
    pub after: String,
}

/// Why a file in conflict is not one a model resolves here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Skip {
    /// Not text.
    Binary,
    /// Text, but not UTF-8: written back, it would not be the same text.
    Encoding,
    /// It could not be read (gone, held by another program).
    Unreadable,
    /// No block in it: a file deleted on one side, or already edited by hand.
    NoBlocks,
}

/// A file in conflict.
#[derive(Debug, PartialEq, Eq)]
pub struct ConflictFile {
    /// From the repository's top, with `/`.
    pub path: String,
    /// The file as it stands, git's markers in it (empty when skipped).
    pub text: String,
    pub blocks: Vec<Block>,
    pub skip: Option<Skip>,
}

/// What a repository in conflict holds, read for a model.
#[derive(Debug, PartialEq, Eq)]
pub struct Conflicts {
    pub root: PathBuf,
    pub operation: Option<Operation>,
    /// The latest subjects on each side since they parted, newest first: ours (HEAD), and
    /// theirs (the branch merged, the commit picked or reverted).
    pub ours: Vec<String>,
    pub theirs: Vec<String>,
    pub files: Vec<ConflictFile>,
}

/// Reads the conflicts of `folder`'s repository.
pub async fn conflicts(folder: &Path) -> Result<Conflicts, GitError> {
    let repo = find(folder).await?;
    let s = crate::quick::quick(&repo).await?;
    let root = repo.root.as_path();
    let operation = s.operation;
    // Each side's latest subjects, as the operation names the other one; a revert's other side
    // is the commit it takes back. Both read at once: a git process costs tens of milliseconds,
    // and a sync's conflicts are read in its chain of steps.
    let (ours, theirs) = match operation {
        Some(Operation::Revert) => tokio::join!(
            subjects(root, &["-n", SUBJECTS, "HEAD"]),
            subjects(root, &["-n", "1", "REVERT_HEAD"]),
        ),
        Some(op) => {
            let other = match op {
                Operation::Merge => "MERGE_HEAD",
                Operation::Rebase => "REBASE_HEAD",
                _ => "CHERRY_PICK_HEAD",
            };
            // Two ranges, made once per read.
            let (mine, theirs) = (format!("{other}..HEAD"), format!("HEAD..{other}"));
            let ours_args = ["-n", SUBJECTS, mine.as_str()];
            let theirs_args = ["-n", SUBJECTS, theirs.as_str()];
            tokio::join!(subjects(root, &ours_args), subjects(root, &theirs_args))
        }
        None => (Vec::new(), Vec::new()),
    };
    // One entry per file in conflict, read once.
    let mut files = Vec::new();
    for c in s
        .changes
        .iter()
        .filter(|c| c.kind == ChangeKind::Conflicted)
    {
        files.push(conflict_file(root, &c.path).await);
    }
    Ok(Conflicts {
        // Owned: the conflicts outlive the repository they were read from.
        root: root.to_path_buf(),
        operation,
        ours,
        theirs,
        files,
    })
}

/// The subjects `log args` lists, newest first (none when git cannot say: a side with no
/// commits).
async fn subjects(root: &Path, args: &[&str]) -> Vec<String> {
    // A few words, gathered once per read.
    let args = [&["log", "--format=%s"][..], args].concat();
    git(root, &args, LOCAL)
        .await
        .unwrap_or_default()
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        // Owned: the subjects outlive git's output.
        .map(str::to_string)
        .collect()
}

/// A file in conflict, its blocks read, each with what both sides came from: from the markers
/// when they say it (`merge.conflictStyle = diff3`), else from the same merge done again on the
/// index's three versions (`git merge-file --object-id`, git 2.43 and later).
async fn conflict_file(root: &Path, path: &str) -> ConflictFile {
    // Owned: the file outlives the read.
    let skipped = |skip| ConflictFile {
        path: path.to_string(),
        text: String::new(),
        blocks: Vec::new(),
        skip: Some(skip),
    };
    let Ok(bytes) = std::fs::read(root.join(path)) else {
        return skipped(Skip::Unreadable);
    };
    if bytes.contains(&0) {
        return skipped(Skip::Binary);
    }
    let Ok(text) = String::from_utf8(bytes) else {
        return skipped(Skip::Encoding);
    };
    let mut found = blocks(&text);
    if found.is_empty() {
        return skipped(Skip::NoBlocks);
    }
    if found.iter().any(|b| b.base.is_none()) {
        // Three revisions, named once per file.
        let (o, b, t) = (
            format!(":2:{path}"),
            format!(":1:{path}"),
            format!(":3:{path}"),
        );
        let args = [
            "merge-file",
            "-p",
            "--diff3",
            "--object-id",
            o.as_str(),
            b.as_str(),
            t.as_str(),
        ];
        // It answers how many blocks it left: any status up to 127 is an answer.
        if let Ok(again) = run_any(root, &args).await {
            let mut merged = blocks(&again);
            for block in found.iter_mut().filter(|b| b.base.is_none()) {
                // The same block, whatever the line ends (the file may have CRLF, the blobs LF);
                // its base taken, not copied.
                if let Some(m) = merged
                    .iter_mut()
                    .find(|m| same(&m.ours, &block.ours) && same(&m.theirs, &block.theirs))
                {
                    block.base = m.base.take();
                }
            }
        }
    }
    ConflictFile {
        path: path.to_string(),
        text,
        blocks: found,
        skip: None,
    }
}

/// Whether two texts are the same but for their line ends.
fn same(a: &str, b: &str) -> bool {
    a.split('\n')
        .map(|l| l.trim_end_matches('\r'))
        .eq(b.split('\n').map(|l| l.trim_end_matches('\r')))
}

/// Runs git and takes its output whatever its status below 128 (`merge-file` answers its count of
/// blocks in it).
async fn run_any(root: &Path, args: &[&str]) -> Result<String, GitError> {
    let out = crate::run::command(root, args, crate::run::Mode::Asked)
        .output()
        .await
        .map_err(|e| GitError::Failed(e.to_string()))?;
    match out.status.code() {
        Some(c) if (0..128).contains(&c) => Ok(String::from_utf8_lossy(&out.stdout).into_owned()),
        _ => Err(GitError::Failed(crate::run::clean(
            &String::from_utf8_lossy(&out.stderr),
        ))),
    }
}

/// Whether a line is one of git's markers of this kind (`<<<<<<<`, `|||||||`, `=======`,
/// `>>>>>>>`): seven of its character, then nothing or a space.
fn marker(line: &str, c: char) -> bool {
    let line = line.trim_end_matches(['\r', '\n']);
    let n = line.chars().take_while(|x| *x == c).count();
    n == 7 && line[n..].chars().next().is_none_or(|x| x == ' ')
}

/// Whether `text` still holds a conflict's opening, base or closing marker (a line of seven `=`
/// alone may be text: a heading's underline).
pub fn has_markers(text: &str) -> bool {
    text.split_inclusive('\n')
        .any(|l| marker(l, '<') || marker(l, '>') || marker(l, '|'))
}

/// The blocks of `text`, between git's markers, with their lines around.
pub fn blocks(text: &str) -> Vec<Block> {
    // Each line with where it starts, read once per text.
    let lines: Vec<(usize, &str)> = text
        .split_inclusive('\n')
        .scan(0, |at, l| {
            let start = *at;
            *at += l.len();
            Some((start, l))
        })
        .collect();
    let mut out = Vec::new();
    let mut k = 0;
    while k < lines.len() {
        if !marker(lines[k].1, '<') {
            k += 1;
            continue;
        }
        let open = k;
        // Ours until `|||||||` or `=======`, the base until `=======`, theirs until `>>>>>>>`.
        // Each side's text, built once per block.
        let (mut ours, mut base, mut theirs) = (String::new(), None::<String>, String::new());
        let mut part = 0;
        let mut end = None;
        for (j, (_, l)) in lines.iter().enumerate().skip(open + 1) {
            if part < 2 && marker(l, '|') {
                part = 1;
                base = Some(String::new());
            } else if part < 2 && marker(l, '=') {
                part = 2;
            } else if part == 2 && marker(l, '>') {
                end = Some(j);
                break;
            } else {
                match (part, &mut base) {
                    (0, _) => ours.push_str(l),
                    (1, Some(base)) => base.push_str(l),
                    _ => theirs.push_str(l),
                }
            }
        }
        let Some(close) = end else {
            break;
        };
        let start = lines[open].0;
        let stop = lines[close].0 + lines[close].1.len();
        let from = open.saturating_sub(CONTEXT);
        let to = (close + 1 + CONTEXT).min(lines.len());
        // Owned: the block outlives the text's lines (a few lines each).
        let join = |r: Range<usize>| lines[r].iter().map(|(_, l)| *l).collect::<String>();
        out.push(Block {
            span: start..stop,
            ours,
            base,
            theirs,
            before: join(from..open),
            after: join(close + 1..to),
        });
        k = close + 1;
    }
    out
}

/// `text` with each block replaced by its resolution, in order. A resolution takes the file's
/// line ends, and ends with a line end where its block did (a block that closed the file without
/// one ends without one).
pub fn resolved(text: &str, blocks: &[Block], resolutions: &[String]) -> String {
    let crlf = text.contains("\r\n");
    // Built once per file: the text with its blocks replaced.
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    for (b, r) in blocks.iter().zip(resolutions) {
        out.push_str(&text[at..b.span.start]);
        let ended = text[..b.span.end].ends_with('\n');
        let body = r.strip_suffix('\n').unwrap_or(r);
        let body = body.strip_suffix('\r').unwrap_or(body);
        for (n, line) in body.split('\n').enumerate() {
            if n > 0 {
                out.push_str(if crlf { "\r\n" } else { "\n" });
            }
            out.push_str(line.strip_suffix('\r').unwrap_or(line));
        }
        if !r.is_empty() && ended {
            out.push_str(if crlf { "\r\n" } else { "\n" });
        }
        at = b.span.end;
    }
    out.push_str(&text[at..]);
    out
}

/// How a resolved file went.
#[derive(Debug, PartialEq, Eq)]
pub enum Written {
    /// Written and added: no longer in conflict.
    Added,
    /// Left as it was: it changed since it was read (edited by hand, the operation given up).
    Changed,
    /// Written, but git did not add it, in its words: still in conflict.
    NotAdded(GitError),
}

/// Writes a file resolved whole (`text`, `before` being what it held when read) and adds it to
/// the index; refused while a marker is left. Written only if it still holds what was read and
/// is still in conflict.
pub async fn write_resolved(
    root: &Path,
    path: &str,
    before: &str,
    text: &str,
) -> Result<Written, GitError> {
    if has_markers(text) {
        return Err(GitError::Conflicts);
    }
    let full = root.join(path);
    let now = std::fs::read(&full).ok();
    // The path is a path, never a pattern (`app/[id]/page.tsx`).
    let unmerged = git(
        root,
        &["--literal-pathspecs", "ls-files", "-u", "--", path],
        LOCAL,
    )
    .await?;
    if now.as_deref() != Some(before.as_bytes()) || unmerged.trim().is_empty() {
        return Ok(Written::Changed);
    }
    std::fs::write(&full, text).map_err(|e| GitError::Failed(e.to_string()))?;
    let added = git(root, &["--literal-pathspecs", "add", "--", path], LOCAL).await;
    Ok(match added {
        Ok(_) => Written::Added,
        Err(e) => Written::NotAdded(e),
    })
}

/// Goes on with the operation the conflicts stopped, once none is left: the merge committed with
/// git's message (its list of conflicts left out), the rebase, the cherry-pick, the revert or
/// `git am` continued; no editor opens, the user's hooks run, and what they write is told as it
/// comes. Nothing to go on with: nothing done. Undo needs what it moves: it is reached through
/// `Snapshot::go_on`.
pub(crate) async fn continue_in(repo: &crate::Repo, live: Live<'_>) -> Result<(), GitError> {
    let root = repo.root.as_path();
    let am = repo.git_dir.join("rebase-apply").join("applying").exists();
    let args: &[&str] = match crate::operation(&repo.git_dir) {
        Some(Operation::Merge) => &["commit", "--no-edit", "--cleanup=strip"],
        Some(Operation::Rebase) if am => &["am", "--continue"],
        Some(Operation::Rebase) => &["rebase", "--continue"],
        Some(Operation::CherryPick) => &["cherry-pick", "--continue"],
        Some(Operation::Revert) => &["revert", "--continue"],
        None => return Ok(()),
    };
    live(Progress::Phase(Phase::Committing));
    // A hook of the user's that says no is named by git's trace, whatever the words' language.
    // Never ended halfway: a1pa closing leaves it to finish.
    let mode = crate::run::Mode::Asked;
    crate::hooks::traced(root, &repo.git_dir, args, HOOKS, mode, live, How::Settled)
        .await
        .map(drop)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A conflict's markers, each on its own line, made here so no line of this file starts with
    /// one.
    fn m(c: char, rest: &str) -> String {
        format!("{}{rest}\n", c.to_string().repeat(7))
    }

    /// Blocks are read between git's markers, with or without the base, CRLF or not; a line
    /// that only looks like a marker (eight of them) is text; a resolution takes the file's line
    /// ends, and a block closing the file without a line end gains none.
    #[test]
    fn blocks_are_read_between_the_markers() {
        let text = [
            "a\n".to_string(),
            m('<', " HEAD"),
            "ours\n".into(),
            m('|', " base"),
            "old\n".into(),
            m('=', ""),
            "theirs\n".into(),
            m('>', " other"),
            "b\n".into(),
            m('<', " HEAD"),
            "x\n========\n".into(),
            m('=', ""),
            "y\n".into(),
            m('>', " other"),
            "c\n".into(),
        ]
        .concat();
        let found = blocks(&text);
        assert_eq!(found.len(), 2);
        assert_eq!(
            (
                found[0].ours.as_str(),
                found[0].base.as_deref(),
                found[0].theirs.as_str()
            ),
            ("ours\n", Some("old\n"), "theirs\n")
        );
        assert_eq!(found[0].before, "a\n");
        assert_eq!(
            (
                found[1].ours.as_str(),
                found[1].base.as_deref(),
                found[1].theirs.as_str()
            ),
            ("x\n========\n", None, "y\n")
        );
        assert!(has_markers(&text));
        let fixed = resolved(&text, &found, &["both".into(), "x and y\n".into()]);
        assert_eq!(fixed, "a\nboth\nb\nx and y\nc\n");
        assert!(!has_markers(&fixed));

        let crlf = format!(
            "a\r\n{}ours\r\n{}theirs\r\n{}b\r\n",
            m('<', " H"),
            m('=', ""),
            m('>', " o")
        )
        .replace(" H\n", " H\r\n")
        .replace("=\n", "=\r\n")
        .replace(" o\n", " o\r\n");
        let found = blocks(&crlf);
        assert_eq!(found[0].ours, "ours\r\n");
        assert_eq!(
            resolved(&crlf, &found, &["one\ntwo".into()]),
            "a\r\none\r\ntwo\r\nb\r\n"
        );

        let last = format!("a\n{}x\n{}y\n{}", m('<', ""), m('=', ""), ">>>>>>> o");
        let found = blocks(&last);
        assert_eq!(resolved(&last, &found, &["xy\n".into()]), "a\nxy");
    }
}
