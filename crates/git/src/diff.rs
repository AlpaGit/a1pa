//! The lines a changed file adds and removes, as `git diff` shows them, numbered in the file
//! before and after the change. Read only: the index and the files are left as they are.
//!
//! What is read is what the file's row counts: what is staged, then what is not (each said
//! apart when the file has both); a file git does not follow yet whole, as added lines (a folder
//! it does not follow, file by file); a conflict against HEAD, its markers as they stand in the
//! file. A binary file is said in a row of its own.

use std::path::Path;

use crate::run::{GitError, head};
use crate::{Change, ChangeKind, LOCAL};

/// What is read of a file's diff at most, all parts together: its first bytes, cut at a line's
/// end; the lines past them are counted, never kept (a generated file's change can weigh
/// megabytes, and what is read is drawn).
pub(crate) const DIFF_BYTES: usize = 256 * 1024;
/// The files of a new folder read at most (a git process each); the others are counted, as the
/// listing past its first bytes.
const FOLDER_FILES: usize = 16;
const FOLDER_LISTING: usize = 64 * 1024;

/// How every read starts: the index kept as it is (`run::KEEP_INDEX`: the panel reads while a
/// sync works), paths are paths, never patterns (a route file `app/[id]/page.tsx` is not
/// `app/i/page.tsx`), and the output is plain whatever the user's config says (no colors, no
/// external diff tool, a submodule as its commits).
const DIFF: [&str; 7] = [
    "-c",
    crate::run::KEEP_INDEX,
    "--literal-pathspecs",
    "diff",
    "--no-color",
    "--no-ext-diff",
    "--submodule=short",
];

/// What a line of a diff is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DiffMark {
    Added,
    Removed,
    /// Around the change, as it was.
    Kept,
}

/// A line of a diff.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiffLine {
    pub mark: DiffMark,
    /// Its number in the file before the change, and after it (none where it is not).
    pub old: Option<u32>,
    pub new: Option<u32>,
    /// Its text, without its end.
    pub text: String,
}

/// A row of a diff, in the order git writes them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DiffRow {
    /// What follows is staged (true), or not: said only when the file has both.
    Part(bool),
    /// A file of a folder git does not follow yet, from the root: its lines follow.
    File(String),
    /// A hunk's header as git writes it: where it starts in both files, then the line git
    /// names for it (a function's signature), when there is one.
    Hunk(String),
    Line(DiffLine),
    /// The line before ends its file without a line end.
    NoNewline,
    /// Git says only that the file differs: a binary file, with no lines to show.
    Binary,
    /// Git could not read the file of the row before (a folder of a new folder that is a
    /// repository of its own, a file gone meanwhile).
    Unread,
}

/// A file's diff, as read.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Diff {
    pub rows: Vec<DiffRow>,
    /// The lines of the diff left out past what is read (`DIFF_BYTES`).
    pub more_lines: usize,
    /// Files of a new folder left out past those read.
    pub more_files: usize,
}

/// The diff of `change`, a file of the repository whose top is `root` (`Status::root`).
pub async fn file_diff(root: &Path, change: &Change) -> Result<Diff, GitError> {
    let mut diff = Diff::default();
    let mut left = DIFF_BYTES;
    let path = change.path.as_str();
    match change.kind {
        ChangeKind::Untracked if path.ends_with('/') => {
            // The listing's first bytes: a folder git does not follow may hold a world (a
            // dependency not ignored), and only its first files are read.
            let args = [
                "--literal-pathspecs",
                "ls-files",
                "--others",
                "--exclude-standard",
                "--",
                path,
            ];
            let (listed, past) = head(root, &args, LOCAL, FOLDER_LISTING, &[]).await?;
            diff.more_files += past;
            for (n, file) in listed.lines().filter(|f| !f.is_empty()).enumerate() {
                // A name git quotes (a quote, a line end in it) is counted, not guessed at.
                if n >= FOLDER_FILES || left == 0 || file.starts_with('"') {
                    diff.more_files += 1;
                    continue;
                }
                // Owned: the row outlives the listing it is cut from.
                diff.rows.push(DiffRow::File(file.to_string()));
                // A file that cannot be read says so in its place: the others still read.
                if file.ends_with('/') || new_file(root, file, &mut left, &mut diff).await.is_err()
                {
                    diff.rows.push(DiffRow::Unread);
                }
            }
        }
        ChangeKind::Untracked => new_file(root, path, &mut left, &mut diff).await?,
        // Against HEAD: what both sides left in the file, git's markers included, as added lines.
        ChangeKind::Conflicted => {
            // A few words, gathered once per read.
            let args = [&DIFF[..], &["HEAD", "--", path]].concat();
            read(root, &args, &[], &mut left, &mut diff).await?;
        }
        _ => {
            // Built once per read: a rename names its old path too, for git to pair them.
            let mut staged = Diff::default();
            if change.staged {
                let mut args = [&DIFF[..], &["--cached", "-M", "--"]].concat();
                args.extend(change.from.as_deref());
                args.push(path);
                read(root, &args, &[], &mut left, &mut staged).await?;
            }
            let mut loose = Diff::default();
            // A few words, gathered once per read.
            let args = [&DIFF[..], &["--", path]].concat();
            read(root, &args, &[], &mut left, &mut loose).await?;
            let both = !staged.rows.is_empty() && !loose.rows.is_empty();
            if both {
                diff.rows.push(DiffRow::Part(true));
            }
            diff.rows.append(&mut staged.rows);
            if both {
                diff.rows.push(DiffRow::Part(false));
            }
            diff.rows.append(&mut loose.rows);
            diff.more_lines = staged.more_lines + loose.more_lines;
        }
    }
    Ok(diff)
}

/// The diff of `path` as it stands against the commit `rev` (a file resolved, against the side
/// it was resolved from), within the same bounds.
pub async fn diff_against(root: &Path, rev: &str, path: &str) -> Result<Diff, GitError> {
    let mut diff = Diff::default();
    let mut left = DIFF_BYTES;
    // A few words, gathered once per read.
    let args = [&DIFF[..], &[rev, "--", path]].concat();
    read(root, &args, &[], &mut left, &mut diff).await?;
    Ok(diff)
}

/// A file git does not follow yet, against nothing: all its lines added.
async fn new_file(
    root: &Path,
    path: &str,
    left: &mut usize,
    diff: &mut Diff,
) -> Result<(), GitError> {
    // A few words, gathered once per read.
    let args = [&DIFF[..], &["--no-index", "--", "/dev/null", path]].concat();
    // Compared outside the repository, git answers 1 when the files differ, as they do here.
    read(root, &args, &[1], left, diff).await
}

/// Reads `git args` within what is `left` to read, and adds its rows to `diff`. Once something
/// is left out, nothing more is read: what follows is only counted.
async fn read(
    root: &Path,
    args: &[&str],
    fine: &[i32],
    left: &mut usize,
    diff: &mut Diff,
) -> Result<(), GitError> {
    let (text, more) = head(root, args, LOCAL, *left, fine).await?;
    *left = if more > 0 {
        0
    } else {
        left.saturating_sub(text.len())
    };
    diff.more_lines += more;
    parse(&text, &mut diff.rows);
    Ok(())
}

/// The rows of `out`, git's unified diff (of one file or more), added to `rows`. Each hunk is
/// read for the lines its header counts: a removed line that reads `--- x` stays a line, and
/// what follows a hunk is a header again.
pub(crate) fn parse(out: &str, rows: &mut Vec<DiffRow>) {
    // The lines still to come in the hunk being read, before and after the change, and the
    // number of the next line on each side.
    let (mut old_left, mut new_left) = (0u32, 0u32);
    let (mut old, mut new) = (0u32, 0u32);
    for line in out.lines() {
        if old_left > 0 || new_left > 0 {
            let (mark, text) = match line.split_at_checked(1) {
                Some(("+", text)) => (DiffMark::Added, text),
                Some(("-", text)) => (DiffMark::Removed, text),
                Some((" ", text)) => (DiffMark::Kept, text),
                Some(("\\", _)) => {
                    rows.push(DiffRow::NoNewline);
                    continue;
                }
                // An empty context line, its space taken off by some tool on the way.
                None => (DiffMark::Kept, ""),
                // Nothing a hunk holds: the hunk ended early (an output cut short).
                _ => {
                    (old_left, new_left) = (0, 0);
                    header(line, rows, &mut old_left, &mut new_left, &mut old, &mut new);
                    continue;
                }
            };
            let (at_old, at_new) = match mark {
                DiffMark::Added => (None, Some(new)),
                DiffMark::Removed => (Some(old), None),
                DiffMark::Kept => (Some(old), Some(new)),
            };
            if at_old.is_some() {
                old += 1;
                old_left = old_left.saturating_sub(1);
            }
            if at_new.is_some() {
                new += 1;
                new_left = new_left.saturating_sub(1);
            }
            rows.push(DiffRow::Line(DiffLine {
                mark,
                old: at_old,
                new: at_new,
                // Owned: the row outlives git's output.
                text: text.to_string(),
            }));
            continue;
        }
        // Right after a hunk, the line it ended on may say it had no line end.
        if line.starts_with('\\') {
            rows.push(DiffRow::NoNewline);
            continue;
        }
        header(line, rows, &mut old_left, &mut new_left, &mut old, &mut new);
    }
}

/// A line between hunks: a hunk's header starts one (its counts and first numbers read), git's
/// word on a binary file is a row; the file's other headers say nothing the row does not.
fn header(
    line: &str,
    rows: &mut Vec<DiffRow>,
    old_left: &mut u32,
    new_left: &mut u32,
    old: &mut u32,
    new: &mut u32,
) {
    if line.starts_with("Binary files ") && line.ends_with(" differ") {
        rows.push(DiffRow::Binary);
    } else if let Some(((o, ol), (n, nl))) = hunk(line) {
        (*old, *old_left, *new, *new_left) = (o, ol, n, nl);
        // Owned: the row outlives git's output.
        rows.push(DiffRow::Hunk(line.to_string()));
    }
}

/// A hunk's header (`@@ -12,7 +12,8 @@ fn main()`): where it starts and how many lines it
/// holds, before the change and after it. A count left out is 1; a count of 0 starts after
/// the line named.
fn hunk(line: &str) -> Option<((u32, u32), (u32, u32))> {
    let rest = line.strip_prefix("@@ -")?;
    let (ranges, _) = rest.split_once(" @@")?;
    let (old, new) = ranges.split_once(" +")?;
    let range = |r: &str| -> Option<(u32, u32)> {
        let (start, count) = match r.split_once(',') {
            Some((s, c)) => (s.parse().ok()?, c.parse().ok()?),
            None => (r.parse().ok()?, 1),
        };
        // An empty side names the line before it: the first line comes after.
        Some((if count == 0 { start + 1 } else { start }, count))
    };
    Some((range(old)?, range(new)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(mark: DiffMark, old: Option<u32>, new: Option<u32>, text: &str) -> DiffRow {
        DiffRow::Line(DiffLine {
            mark,
            old,
            new,
            text: text.into(),
        })
    }

    /// Numbers on each side from the hunks' headers; a removed line that looks like a header
    /// stays a line, an empty context line is kept, and git's note on a missing line end
    /// follows the line it is about.
    #[test]
    fn hunks_number_their_lines_and_only_their_lines() {
        let out = "diff --git a/a.sql b/a.sql\nindex 1..2 100644\n--- a/a.sql\n+++ b/a.sql\n\
@@ -3,4 +3,4 @@ select\n keep\n--- note\n+++x\n\n-end\n\\ No newline at end of file\n+end\n";
        let mut rows = Vec::new();
        parse(out, &mut rows);
        use DiffMark::*;
        assert_eq!(
            rows,
            vec![
                DiffRow::Hunk("@@ -3,4 +3,4 @@ select".into()),
                line(Kept, Some(3), Some(3), "keep"),
                line(Removed, Some(4), None, "-- note"),
                line(Added, None, Some(4), "++x"),
                line(Kept, Some(5), Some(5), ""),
                line(Removed, Some(6), None, "end"),
                DiffRow::NoNewline,
                line(Added, None, Some(6), "end"),
            ]
        );
        // A side with no line, and counts left out (one line each).
        let mut rows = Vec::new();
        parse("@@ -0,0 +1,2 @@\n+a\n+b\n@@ -5 +5 @@\n-x\n+y\n", &mut rows);
        let numbers: Vec<(Option<u32>, Option<u32>)> = rows
            .iter()
            .filter_map(|r| match r {
                DiffRow::Line(l) => Some((l.old, l.new)),
                _ => None,
            })
            .collect();
        assert_eq!(
            numbers,
            [
                (None, Some(1)),
                (None, Some(2)),
                (Some(5), None),
                (None, Some(5))
            ]
        );
    }
}

/// The first line file `path` (from the repository's root `root`) changes, as its copy on disk
/// has it, against `HEAD`: where an editor opens it. None: no change git can place (a new or
/// untracked file opens at its top).
pub async fn first_changed_line(root: &Path, path: &Path) -> Option<u32> {
    let rel = path.strip_prefix(root).unwrap_or(path);
    let rel = rel.to_string_lossy();
    // Allocated: the few arguments, once per opening. Paths as paths (`DIFF`), and only the
    // diff's first bytes, where its first hunk is.
    let mut args: Vec<&str> = DIFF.to_vec();
    args.extend(["-U0", "HEAD", "--", &rel]);
    let (out, _) = head(root, &args, LOCAL, 4096, &[]).await.ok()?;
    first_hunk_line(&out)
}

/// The new side's first line in a diff's first hunk (`@@ -a,b +c,d @@`); a hunk that only takes
/// lines away (`+c,0`) places the change at line `c`, the first line 1.
fn first_hunk_line(diff: &str) -> Option<u32> {
    let hunk = diff.lines().find(|l| l.starts_with("@@ "))?;
    let new = hunk.split_whitespace().find(|w| w.starts_with('+'))?;
    let start = new[1..].split(',').next()?;
    start.parse::<u32>().ok().map(|n| n.max(1))
}

#[cfg(test)]
mod first_line_tests {
    /// The first hunk places the line an editor opens a changed file at.
    #[test]
    fn the_first_hunk_says_where_a_file_changed() {
        let diff = "diff --git a/x b/x\n@@ -3,2 +4,5 @@ fn main\n+a\n@@ -9 +12 @@\n";
        assert_eq!(super::first_hunk_line(diff), Some(4));
        assert_eq!(super::first_hunk_line("@@ -5,2 +4,0 @@\n"), Some(4));
        assert_eq!(super::first_hunk_line("@@ -0,0 +1 @@\n"), Some(1));
        assert_eq!(super::first_hunk_line(""), None);
    }
}
