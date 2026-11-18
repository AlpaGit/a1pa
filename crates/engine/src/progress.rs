//! A bounded, read-only gallery of project screenshots. No images are copied or persisted.

use std::{
    cmp::Reverse,
    collections::{BinaryHeap, HashSet, VecDeque},
    path::{Path, PathBuf},
    sync::Arc,
};

use crate::Engine;

const KEPT: usize = 200;
const ENTRIES: usize = 50_000;

/// Owned paths and dates cross from the blocking directory scan to the window. Ordering keeps
/// the oldest at the heap's top so newer screenshots replace it without retaining every path.
#[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Shot {
    pub modified: u64,
    pub path: PathBuf,
}

#[derive(Default)]
pub struct Gallery {
    pub shots: Vec<Shot>,
    pub partial: bool,
    pub unreadable: bool,
}

fn capture_name(name: &str) -> bool {
    [
        "screenshot",
        "capture",
        "screen-shot",
        "screen_shot",
        "evidence",
        "proof",
        "artifact",
        "progress",
        "avancement",
    ]
    .iter()
    .any(|word| name.contains(word))
}

fn scan(folders: Vec<PathBuf>) -> Gallery {
    // Only directory paths waiting for a scan and the latest KEPT files are retained. A queue
    // avoids recursion and a visited set prevents overlapping project roots scanning twice.
    let mut queue = VecDeque::new();
    for folder in folders {
        // The agreed screenshot folder is examined before any broad legacy discovery.
        queue.push_front((folder.join(".a1pa/screenshots"), true, false));
        queue.push_back((folder, false, true));
    }
    let mut visited = HashSet::new();
    let mut latest = BinaryHeap::new();
    let mut result = Gallery::default();
    let mut seen = 0;
    while let Some((folder, capture, root)) = queue.pop_front() {
        if !visited.insert(folder.clone()) {
            continue;
        }
        let read = match std::fs::read_dir(&folder) {
            Ok(read) => read,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(_) => {
                result.unreadable = true;
                continue;
            }
        };
        for entry in read {
            seen += 1;
            if seen > ENTRIES {
                result.partial = true;
                break;
            }
            let Ok(entry) = entry else {
                result.unreadable = true;
                continue;
            };
            let Ok(kind) = entry.file_type() else {
                result.unreadable = true;
                continue;
            };
            if kind.is_symlink() {
                continue;
            }
            // One lowercase name per directory entry, needed for case-insensitive captures.
            let name = entry.file_name().to_string_lossy().to_lowercase();
            let named = capture || capture_name(&name);
            if kind.is_dir() {
                if !capture
                    && matches!(
                        name.as_str(),
                        ".git"
                            | "node_modules"
                            | ".venv"
                            | "venv"
                            | "vendor"
                            | "assets"
                            | "textures"
                    )
                {
                    continue;
                }
                if matches!(name.as_str(), "target" | "build" | "dist") && !capture {
                    for child in ["screenshots", "captures", "artifacts", "evidence"] {
                        // These conventional output folders are cheap to try; dependency trees
                        // under target/build would otherwise consume the entire scan.
                        queue.push_front((entry.path().join(child), true, false));
                    }
                } else if named {
                    queue.push_front((entry.path(), true, false));
                } else {
                    queue.push_back((entry.path(), false, false));
                }
            } else if kind.is_file() && (named || root) && image_path(Path::new(&name)) {
                let Ok(meta) = entry.metadata() else {
                    result.unreadable = true;
                    continue;
                };
                let Ok(time) = meta.modified() else {
                    result.unreadable = true;
                    continue;
                };
                let Ok(time) = time.duration_since(std::time::UNIX_EPOCH) else {
                    continue;
                };
                let shot = Shot {
                    path: entry.path(),
                    modified: time.as_millis().min(u64::MAX as u128) as u64,
                };
                if latest.len() < KEPT {
                    latest.push(Reverse(shot));
                } else if latest
                    .peek()
                    .is_some_and(|old: &Reverse<Shot>| shot > old.0)
                {
                    latest.pop();
                    latest.push(Reverse(shot));
                }
            }
        }
        if result.partial {
            break;
        }
    }
    // One bounded vector crosses to the UI, newest first; the heap itself holds no pixels.
    result.shots = latest.into_sorted_vec().into_iter().map(|s| s.0).collect();
    result
}

fn image_path(path: &Path) -> bool {
    path.extension()
        .is_some_and(|e| matches!(e.to_str(), Some("png" | "jpg" | "jpeg" | "webp")))
}

impl Engine {
    pub fn progress_gallery(&self, id: &str) -> impl Future<Output = Gallery> + Send + 'static {
        let (tx, rx) = tokio::sync::oneshot::channel();
        // Shared runtime and owned id outlive the window callback. Folder traversal never
        // runs on either the UI thread or a runtime worker.
        let (inner, id) = (Arc::clone(&self.inner), id.to_owned());
        self.inner.rt.spawn(async move {
            let folders = inner.folders_of(&id);
            let result = tokio::task::spawn_blocking(move || scan(folders))
                .await
                .unwrap_or_else(|_| Gallery {
                    unreadable: true,
                    ..Gallery::default()
                });
            let _ = tx.send(result);
        });
        async move {
            rx.await.unwrap_or_else(|_| Gallery {
                unreadable: true,
                ..Gallery::default()
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn screenshots_are_discovered_in_build_outputs_without_collecting_game_assets() {
        let dir = tempfile::tempdir().unwrap();
        for folder in [
            "target/screenshots",
            "assets",
            "nested/captures",
            ".a1pa/screenshots/assets",
        ] {
            std::fs::create_dir_all(dir.path().join(folder)).unwrap();
        }
        for (file, date) in [
            ("target/screenshots/new.png", 3),
            ("nested/captures/old.webp", 1),
            ("assets/capture.png", 4),
            (".a1pa/screenshots/assets/proof.png", 2),
            ("notes.txt", 5),
            ("gpu-repos.png", 6),
        ] {
            let f = std::fs::File::create(dir.path().join(file)).unwrap();
            f.set_times(
                std::fs::FileTimes::new()
                    .set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(date)),
            )
            .unwrap();
        }
        let found = scan(vec![dir.path().to_owned()]);
        assert_eq!(found.shots.len(), 4);
        assert!(found.shots[0].path.ends_with("gpu-repos.png"));
        assert!(found.shots[1].path.ends_with("new.png"));
        assert!(found.shots[2].path.ends_with("proof.png"));
        assert!(found.shots[3].path.ends_with("old.webp"));
    }
}
