//! A conflict no model settles (two binaries, a file deleted on one side, one a model left)
//! settled by the safest rule, for a sync nobody waits on: both versions kept, the local one at
//! its place and the remote's beside it, both added; nothing is lost, and the outcome says so.

use std::path::Path;

use crate::run::{GitError, git};
use crate::{LOCAL, Operation, find};

/// Keeps both versions of `path` (from the repository's top), in conflict in `folder`'s
/// repository: the local version at its place, the remote's (`remote` names it, `origin`) beside
/// it as `<name>.<remote>.<ext>` (a number after the remote's name when that is taken), both
/// added (even under an ignore rule: `.env.origin` under `.env*`). A file one side deleted keeps
/// the other side's version, at its place. A file someone wrote since git left it in conflict
/// (an editor, an agent) is never written over: `Moved`, and it stays in conflict. Answers the
/// path beside, when two versions were kept.
pub async fn keep_both(
    folder: &Path,
    path: &str,
    remote: &str,
) -> Result<Option<String>, GitError> {
    let repo = find(folder).await?;
    let root = repo.root.as_path();
    // The path is a path, never a pattern (`app/[id]/page.tsx`).
    let stages = git(
        root,
        &["--literal-pathspecs", "ls-files", "-u", "-z", "--", path],
        LOCAL,
    )
    .await?;
    // Each entry: `<mode> <object> <stage>\t<path>`.
    let has = |n: char| {
        stages
            .split('\0')
            .filter_map(|e| e.split_once('\t'))
            .any(|(head, _)| head.ends_with(n))
    };
    if !as_git_left(root, path, &stages).await {
        return Err(GitError::Moved);
    }
    // A rebase replays the local commits onto the remote's: its sides are the other way round.
    let rebase = crate::operation(&repo.git_dir) == Some(Operation::Rebase);
    let (local, theirs) = if rebase { ('3', '2') } else { ('2', '3') };
    let side = |n: char| if n == '2' { "--ours" } else { "--theirs" };
    let mut beside = None;
    if has(local) && has(theirs) {
        // The remote's version first, written by git (its filters and line ends), moved aside.
        git(
            root,
            &["--literal-pathspecs", "checkout", side(theirs), "--", path],
            LOCAL,
        )
        .await?;
        let aside = free_beside(root, path, remote);
        // Owned: the system's words, in the error.
        std::fs::rename(root.join(path), root.join(&aside))
            .map_err(|e| GitError::System(e.to_string()))?;
        beside = Some(aside);
    }
    let keep = if has(local) { local } else { theirs };
    git(
        root,
        &["--literal-pathspecs", "checkout", side(keep), "--", path],
        LOCAL,
    )
    .await?;
    // A few words, once.
    let mut add = vec!["--literal-pathspecs", "add", "--force", "--", path];
    add.extend(beside.as_deref());
    git(root, &add, LOCAL).await?;
    Ok(beside)
}

/// Whether `path` in conflict (its index entries among `stages`, as `ls-files -u -z` wrote them)
/// is as git left it: gone, its conflict's markers in it, or one side's version as it is.
pub(crate) async fn as_git_left(root: &Path, path: &str, stages: &str) -> bool {
    let Ok(bytes) = std::fs::read(root.join(path)) else {
        return true;
    };
    if bytes
        .split(|b| *b == b'\n')
        .any(|line| line.starts_with(b"<<<<<<< "))
    {
        return true;
    }
    // Hashed as git would add it (its filters, its line ends).
    let Ok(now) = git(
        root,
        &["--literal-pathspecs", "hash-object", "--", path],
        LOCAL,
    )
    .await
    else {
        return false;
    };
    let now = now.trim();
    stages
        .split('\0')
        .filter_map(|e| e.split_once('\t'))
        .any(|(head, at)| at == path && head.split(' ').nth(1) == Some(now))
}

/// The path beside `path` for the remote's version: `<name>.<remote>.<ext>`, or `<name>.<remote>`
/// without an extension (a leading dot is no extension), a number after the remote's name while
/// the place is taken.
pub(crate) fn free_beside(root: &Path, path: &str, remote: &str) -> String {
    let (dir, file) = path.rsplit_once('/').map_or(("", path), |(d, f)| (d, f));
    let (stem, ext) = match file.rfind('.') {
        Some(at) if at > 0 => (&file[..at], &file[at..]),
        _ => (file, ""),
    };
    let mut n = 1u32;
    loop {
        // Allocated: a name tried, a few at most.
        let mark = match n {
            1 => remote.to_string(),
            _ => format!("{remote}-{n}"),
        };
        let name = format!("{stem}.{mark}{ext}");
        let rel = match dir {
            "" => name,
            _ => format!("{dir}/{name}"),
        };
        if !root.join(&rel).exists() {
            return rel;
        }
        n += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_remotes_version_goes_beside_with_its_extension() {
        let dir = tempfile::tempdir().expect("tempdir");
        let root = dir.path();
        assert_eq!(
            free_beside(root, "img/logo.png", "origin"),
            "img/logo.origin.png"
        );
        assert_eq!(free_beside(root, "Makefile", "origin"), "Makefile.origin");
        assert_eq!(free_beside(root, ".env", "origin"), ".env.origin");
        std::fs::write(root.join("logo.origin.png"), b"x").expect("write");
        assert_eq!(free_beside(root, "logo.png", "origin"), "logo.origin-2.png");
    }
}
