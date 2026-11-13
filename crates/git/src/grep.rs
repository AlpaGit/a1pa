//! The files of a folder that hold some text, as git finds them: tracked ones, and untracked ones
//! git does not ignore, binary files left out. One look of git's, fast on a large repository,
//! nothing written.

use std::path::Path;
use std::time::Duration;

use crate::run::{Mode, command};

/// How long a look waits for git: a repository of any size answers well within it.
const LIMIT: Duration = Duration::from_secs(30);

/// The files under `folder` whose text holds `needle` (as written, case included), as paths from
/// `folder` with `/` between parts; empty when none does. None: `folder` is in no repository, its
/// repository ignores it, git is not there, or it could not say (the caller looks another way).
pub async fn files_holding(folder: &Path, needle: &str) -> Option<Vec<String>> {
    // `-z`: names as they are, whatever they hold; `--untracked`: the files not yet added too,
    // those `.gitignore` leaves out still out; `-I`: no binary file. A background look: nothing
    // may show (no credential prompt can come of it anyway).
    // `--no-color` and `--no-full-name` over the user's own `color.grep` and `grep.fullName`:
    // bare names, from `folder`.
    let args = [
        "grep",
        "-l",
        "-z",
        "-I",
        "--no-color",
        "--no-full-name",
        "--untracked",
        "-F",
        "-e",
        needle,
        "--",
        ".",
    ];
    let out = run(folder, &args).await?;
    // 1 with nothing on its error stream: nothing holds it, unless the folder is one its
    // repository ignores (git looks at nothing there: the caller walks it). Anything else that
    // is not 0: not a repository, or git broke.
    match out.status.code() {
        Some(0) => {}
        Some(1) if out.stderr.is_empty() => {
            let ignored = run(folder, &["check-ignore", "-q", "--", "."]).await?;
            return match ignored.status.code() {
                Some(1) => Some(Vec::new()),
                _ => None,
            };
        }
        _ => return None,
    }
    Some(
        out.stdout
            .split(|b| *b == 0)
            .filter(|p| !p.is_empty())
            // Owned: the caller keeps the paths; `\` from a Windows git spelled as `/`.
            .map(|p| String::from_utf8_lossy(p).replace('\\', "/"))
            .collect(),
    )
}

/// Git run in `folder` in the background, within `LIMIT`; None when it does not start or answer.
async fn run(folder: &Path, args: &[&str]) -> Option<std::process::Output> {
    let child = command(folder, args, Mode::Background { batch_ssh: false })
        .spawn()
        .ok()?;
    tokio::time::timeout(LIMIT, child.wait_with_output())
        .await
        .ok()?
        .ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::{has_git, repo, rt};

    /// Tracked and untracked files that hold it, never one `.gitignore` leaves out nor a binary
    /// one; looked at from a folder inside the repository, paths come from that folder.
    #[test]
    fn the_files_that_hold_a_text_come_from_git() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path();
        // The marker put together, so the repository's own sweep does not list this test.
        let marker = concat!("TE", "MP:");
        rt().block_on(async {
            if !has_git() || !repo(path).await {
                return;
            }
            let src = path.join("src");
            std::fs::create_dir_all(&src).expect("src");
            std::fs::write(src.join("a.rs"), format!("x(); {marker} x\n")).expect("a");
            std::fs::write(src.join("b.rs"), "fn main() {}\n").expect("b");
            std::fs::write(path.join("notes.md"), marker).expect("notes");
            std::fs::write(path.join(".gitignore"), "out/\n").expect("ignore");
            std::fs::create_dir_all(path.join("out")).expect("out");
            std::fs::write(path.join("out").join("c.rs"), marker).expect("c");
            std::fs::write(path.join("d.bin"), format!("\0{marker}\0")).expect("d");
            let mut found = files_holding(path, marker).await.expect("a repository");
            found.sort();
            assert_eq!(found, ["notes.md", "src/a.rs"]);
            assert_eq!(
                files_holding(&src, marker).await.as_deref(),
                Some(&["a.rs".to_string()][..])
            );
            assert_eq!(
                files_holding(&src, "absent text").await.as_deref(),
                Some(&[][..])
            );
            assert_eq!(
                files_holding(&path.join("out"), marker).await,
                None,
                "a folder its repository ignores: the caller walks it"
            );
        });
    }
}
