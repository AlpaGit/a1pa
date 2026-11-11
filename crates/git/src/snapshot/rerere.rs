//! What rerere ("reuse recorded resolution", when the user has it on) keeps of the conflicts at
//! hand: the folder of each conflict `MERGE_RR` names, in `rr-cache`. `MERGE_RR` names only
//! conflicts with no resolution yet (one rerere replays, or the user records, leaves it), and
//! going on with the operation records the model's resolutions for those: git would replay them
//! by itself the next time the same conflicts come.
//!
//! Undo has git forget them (`git rerere forget`, for the files `MERGE_RR` named only: forgetting
//! a file it did not name would drop a resolution the user recorded before), then puts each
//! folder back byte for byte, so nothing of the resolution is left even where git cannot forget
//! (its own leftovers, a failed run), and removes the folders a rebase that stopped again made
//! for its next conflicts, as long as they hold no resolution.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use super::{Folder, keep, put, read_dir};
use crate::LOCAL;
use crate::run::{GitError, git};

/// The folders of the conflicts at hand, as they were.
pub(super) struct Rerere {
    /// Where rerere keeps its folders.
    cache: PathBuf,
    dirs: Vec<(PathBuf, Folder)>,
    /// The files `MERGE_RR` named, from the top.
    paths: Vec<String>,
}

/// Keeps rerere's folders of the conflicts `merge_rr` (that file's bytes) names; None when it
/// names none (rerere is off, or tracks no conflict here).
pub(super) async fn kept(root: &Path, merge_rr: &[u8]) -> Option<Rerere> {
    let named = named(merge_rr);
    if named.is_empty() {
        return None;
    }
    // Where git keeps it: the main git folder's, for a linked worktree too.
    let cache = git(root, &["rev-parse", "--git-path", "rr-cache"], LOCAL)
        .await
        .ok()?;
    let cache = root.join(cache.trim());
    // Built once: a folder per conflict, each read whole (its preimage and resolutions, a few
    // copies of the file in conflict), and the files named.
    let mut dirs: Vec<(PathBuf, Folder)> = Vec::new();
    let mut paths = Vec::new();
    for (id, path) in named {
        let dir = cache.join(id);
        if !dirs.iter().any(|(d, _)| *d == dir) {
            let folder = read_dir(&dir);
            dirs.push((dir, folder));
        }
        // Owned: kept with the snapshot, past the file read.
        paths.push(path.to_string());
    }
    Some(Rerere { cache, dirs, paths })
}

/// The conflicts `MERGE_RR` names (`<id>[.<variant>]\t<path>\0` each): each id and its file.
fn named(merge_rr: &[u8]) -> Vec<(&str, &str)> {
    // Borrowed from the bytes: a few ids and paths.
    let mut out = Vec::new();
    for entry in merge_rr.split(|b| *b == 0) {
        let Some(tab) = entry.iter().position(|b| *b == b'\t') else {
            continue;
        };
        let Some(id) = entry[..tab].split(|b| *b == b'.').next() else {
            continue;
        };
        // A conflict's id is a hash in hex: anything else names no folder of rr-cache.
        if id.is_empty() || !id.iter().all(u8::is_ascii_hexdigit) {
            continue;
        }
        let (Ok(id), Ok(path)) = (
            std::str::from_utf8(id),
            std::str::from_utf8(&entry[tab + 1..]),
        ) else {
            continue;
        };
        out.push((id, path));
    }
    out
}

impl Rerere {
    /// The folders in rr-cache now, by name; None when they cannot all be read (nothing is then
    /// taken for new).
    pub(super) fn folders(&self) -> Option<Vec<OsString>> {
        // Built once before the operation goes on, and once after: a name per conflict recorded.
        std::fs::read_dir(&self.cache)
            .ok()?
            .map(|e| e.map(|e| e.file_name()))
            .collect::<Result<_, _>>()
            .ok()
    }

    /// The folders made since `before` was read.
    pub(super) fn made_since(&self, before: &[OsString]) -> Vec<PathBuf> {
        let Some(now) = self.folders() else {
            return Vec::new();
        };
        now.into_iter()
            .filter(|name| !before.contains(name))
            // Owned: kept with the snapshot until Undo (a few paths).
            .map(|name| self.cache.join(name))
            .collect()
    }

    /// Once the conflicted state is back: git forgets the resolutions it recorded for the files
    /// `written` that `MERGE_RR` named, each folder goes back as it was, those in `made` that
    /// hold no resolution go, and `MERGE_RR` (at `merge_rr`) is as it was kept. The first
    /// failure is kept in `first`; the others still run.
    pub(super) async fn put_back(
        &self,
        root: &Path,
        written: &[&str],
        made: &[PathBuf],
        merge_rr: (&Path, &[u8]),
        first: &mut Option<GitError>,
    ) {
        // The system's words, as git's would be.
        let failed = |e: std::io::Error| GitError::Failed(e.to_string());
        // Borrowed: the paths, for git's command line.
        let paths: Vec<&str> = written
            .iter()
            .copied()
            .filter(|p| self.paths.iter().any(|named| named == p))
            .collect();
        if !paths.is_empty() {
            // A path is a path, never a pattern; a handful of words, once.
            let args = [
                &["--literal-pathspecs", "rerere", "forget", "--"][..],
                &paths,
            ]
            .concat();
            let forgot = git(root, &args, LOCAL).await.map(drop);
            // Git's failure matters only where a folder cannot be put back below.
            if self.dirs.iter().any(|(_, was)| *was == Folder::Unread) {
                keep(first, forgot);
            }
        }
        for (dir, was) in &self.dirs {
            if *was == Folder::Unread || read_dir(dir) == *was {
                continue;
            }
            if dir.is_dir() {
                keep(first, std::fs::remove_dir_all(dir).map_err(failed));
            }
            if let Folder::Files(files) = was {
                for (rel, bytes) in files {
                    // Each file's path, once.
                    keep(first, put(&dir.join(rel), Some(bytes)).map_err(failed));
                }
            }
        }
        for dir in made {
            let resolved = std::fs::read_dir(dir).is_ok_and(|mut entries| {
                entries.any(|e| {
                    e.is_ok_and(|e| e.file_name().to_string_lossy().starts_with("postimage"))
                })
            });
            if dir.is_dir() && !resolved {
                keep(first, std::fs::remove_dir_all(dir).map_err(failed));
            }
        }
        keep(first, put(merge_rr.0, Some(merge_rr.1)).map_err(failed));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each conflict with its file, its variant dropped; an entry that names no hash is no
    /// folder.
    #[test]
    fn merge_rr_names_its_conflicts() {
        let file = b"ab12\ta.txt\0ab12.2\tb.txt\0../x\tc.txt\0cd34\tsrc/d e.rs\0";
        assert_eq!(
            named(file),
            [("ab12", "a.txt"), ("ab12", "b.txt"), ("cd34", "src/d e.rs")]
        );
        assert!(named(b"").is_empty());
    }
}
