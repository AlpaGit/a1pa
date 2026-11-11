//! Conflicts read, written back and gone on with, in a real repository in a temporary folder (no
//! network).

use super::*;
use crate::run::git;
use crate::tests::{repo, rt};

/// Git in `path`, to its end.
async fn run(path: &Path, args: &[&str]) {
    git(path, args, LOCAL).await.expect("git");
}

/// A merge stopped on a file with Windows line ends and one that is not UTF-8: the first's base
/// is found though git's blobs have Unix line ends, the second is left to the user; a file
/// written back is added, and written only if it still holds what was read; the merge is
/// committed without git's list of conflicts in its message.
#[test]
fn conflicts_are_read_written_and_gone_on_with() {
    let rt = rt();
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path();
    rt.block_on(async {
        if !repo(path).await {
            return;
        }
        run(path, &["config", "core.autocrlf", "true"]).await;
        run(path, &["config", "merge.conflictStyle", "merge"]).await;
        let write = |side: &str| {
            std::fs::write(path.join("t.txt"), format!("top\n{side}\nbottom\n")).expect("write");
            // Latin-1: a byte that is no UTF-8.
            std::fs::write(
                path.join("l.txt"),
                [b"caf\xe9\n", side.as_bytes(), b"\n"].concat(),
            )
            .expect("write");
        };
        write("base");
        run(path, &["add", "--all"]).await;
        run(path, &["commit", "--quiet", "-m", "base"]).await;
        run(path, &["switch", "--quiet", "-c", "other"]).await;
        write("theirs");
        run(path, &["commit", "--quiet", "-am", "theirs"]).await;
        run(path, &["switch", "--quiet", "main"]).await;
        write("ours");
        run(path, &["commit", "--quiet", "-am", "ours"]).await;
        assert!(
            git(path, &["merge", "--quiet", "other"], LOCAL)
                .await
                .is_err()
        );

        let c = conflicts(path).await.expect("conflicts");
        assert_eq!(c.operation, Some(Operation::Merge));
        assert_eq!(
            (c.ours.as_slice(), c.theirs.as_slice()),
            (&["ours".to_string()][..], &["theirs".to_string()][..])
        );
        let skips: Vec<(&str, Option<Skip>)> =
            c.files.iter().map(|f| (f.path.as_str(), f.skip)).collect();
        assert_eq!(skips, [("l.txt", Some(Skip::Encoding)), ("t.txt", None)]);
        let t = &c.files[1];
        assert!(
            t.text.contains("\r\n"),
            "checked out with Windows line ends"
        );
        assert_eq!(t.blocks.len(), 1);
        assert_eq!(t.blocks[0].base.as_deref().map(str::trim_end), Some("base"));

        assert_eq!(
            write_resolved(path, "t.txt", &t.text, &t.text).await,
            Err(GitError::Conflicts)
        );
        let fixed = resolved(&t.text, &t.blocks, &["ours\ntheirs\n".to_string()]);
        assert_eq!(fixed, "top\r\nours\r\ntheirs\r\nbottom\r\n");
        assert_eq!(
            write_resolved(path, "t.txt", &t.text, &fixed).await,
            Ok(Written::Added)
        );
        assert_eq!(
            write_resolved(path, "t.txt", &t.text, &fixed).await,
            Ok(Written::Changed)
        );

        std::fs::write(path.join("l.txt"), b"caf\xe9\nboth\n").expect("write");
        run(path, &["add", "l.txt"]).await;
        // What it tells as it goes, gathered for the test.
        let told = std::sync::Mutex::new(Vec::new());
        let live = |p: Progress| told.lock().expect("told").push(p);
        let repo = find(path).await.expect("repo");
        crate::conflicts::continue_in(&repo, &live)
            .await
            .expect("committed");
        assert_eq!(
            told.lock().expect("told").first(),
            Some(&Progress::Phase(Phase::Committing))
        );
        let status = status(&find(path).await.expect("repo"))
            .await
            .expect("status");
        assert_eq!((status.operation, status.changes.len()), (None, 0));
        let message = git(path, &["log", "-1", "--format=%B"], LOCAL)
            .await
            .expect("log");
        assert!(message.starts_with("Merge branch 'other'"), "{message}");
        assert!(!message.contains("Conflicts"), "{message}");
    });
}
