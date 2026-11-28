//! What holds a sync's push for the user's gesture, read before anything goes: a last commit
//! unusually large, conflict markers in what would go.

use std::path::Path;

use crate::LOCAL;
use crate::run::git;

/// Whether the last commit of the branch is unusually large (`unusual`) and no remote has it
/// yet: it waits for the user to have seen it. `head`: HEAD's commit as the sync read it, HEAD
/// on the branch (a commit weighed lately is taken again with no git process).
pub(super) async fn unusual(root: &Path, head: Option<&str>) -> bool {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64);
    let found = match head {
        Some(head) => crate::unusual::unusual_at(root, now, head).await,
        None => crate::unusual::unusual(root, now, None).await.0,
    };
    matches!(found, Some(u) if !u.pushed)
}

/// The lines of git's conflict markers that start and end a conflict, as `-G` reads them.
const MARKER_LINES: &str = "^(<<<<<<<|>>>>>>>)( |$)";

/// The bytes of the diff `markers` reads at most: only files that touch a marker line, only their
/// changed lines.
const MARKERS_READ: usize = 1024 * 1024;

/// Whether what would go adds git's conflict markers to a file (a line that opens a conflict and
/// one that closes it): an integration left under way that someone concluded as it was. Read
/// against what the remote has of it (the branch it follows, `upstream`; else what any remote's
/// branch holds; else nothing, the whole tree goes), never older history; markers taken away (a
/// conflict fixed) are none.
pub(super) async fn markers(root: &Path, upstream: Option<&str>) -> bool {
    // Allocated: the range, once a sync.
    let range = match upstream {
        // From where the two met: what the branch has that the remote's has not.
        Some(u) => format!("{u}...HEAD"),
        None => match sent_from(root).await {
            Some(base) => format!("{base}..HEAD"),
            None => return false,
        },
    };
    let args = [
        "diff",
        "-U0",
        "--no-color",
        "--no-ext-diff",
        "--no-textconv",
        "-G",
        MARKER_LINES,
        &range,
        "--",
    ];
    crate::run::head(root, &args, LOCAL, MARKERS_READ, &[])
        .await
        .is_ok_and(|(diff, _)| adds_markers(&diff))
}

/// Where a branch no remote follows starts to differ from what the remotes hold: the best common
/// commit with their branches (256 at most), else the empty tree (all of it goes). None: unread.
async fn sent_from(root: &Path) -> Option<String> {
    let args = [
        "for-each-ref",
        "--count=256",
        "--format=%(objectname)",
        "refs/remotes",
    ];
    let refs = git(root, &args, LOCAL).await.ok()?;
    if !refs.trim().is_empty() {
        // A few words, once: HEAD and the remotes' branches.
        let mut args = vec!["merge-base", "HEAD"];
        args.extend(refs.split_whitespace());
        if let Ok(base) = git(root, &args, LOCAL).await {
            // Owned: the range is made of it.
            return Some(base.trim().to_string());
        }
    }
    // Git's own empty tree, in the repository's hash.
    let empty = git(root, &["hash-object", "-t", "tree", "--stdin"], LOCAL).await;
    // Owned: as above.
    empty.ok().map(|t| t.trim().to_string())
}

/// Whether a diff (`-U0`) adds to one file both a line that opens a conflict and one that closes
/// it.
fn adds_markers(diff: &str) -> bool {
    let (mut opens, mut closes) = (false, false);
    for line in diff.lines() {
        if line.starts_with("diff --git ") {
            (opens, closes) = (false, false);
            continue;
        }
        // An added line (a file's header, `+++ b/…`, is none of the markers).
        let Some(added) = line.strip_prefix('+') else {
            continue;
        };
        let added = added.trim_end_matches('\r');
        let is = |mark: &str| {
            added
                .strip_prefix(mark)
                .is_some_and(|rest| rest.is_empty() || rest.starts_with(' '))
        };
        opens |= is("<<<<<<<");
        closes |= is(">>>>>>>");
        if opens && closes {
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Markers added to one file, a line that opens a conflict and one that closes it, hold the
    /// push; markers taken away (a conflict fixed), or only one of them, do not.
    #[test]
    fn only_markers_added_to_a_file_hold_a_push() {
        let added = "diff --git a/a.rs b/a.rs\n+++ b/a.rs\n@@ -1 +1,5 @@\n+<<<<<<< HEAD\n+ours\n\
                     +=======\n+theirs\n+>>>>>>> origin/main\r\n";
        assert!(adds_markers(added));
        let fixed = added.replace("\n+<", "\n-<").replace("\n+>", "\n->");
        assert!(!adds_markers(&fixed));
        let apart = "diff --git a/a b/a\n+<<<<<<< HEAD\ndiff --git a/b b/b\n+>>>>>>> x\n";
        assert!(!adds_markers(apart), "one in each file");
        assert!(
            !adds_markers("+<<<<<<<< long\n+>>>>>>>>\n"),
            "no marker of git's"
        );
    }
}
