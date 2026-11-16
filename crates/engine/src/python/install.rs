//! Python from the machine first, otherwise a private, pinned CPython distribution. Nothing
//! changes the user's PATH or registry. Archives keep their licenses alongside the runtime.

use std::collections::HashMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use sha2::{Digest, Sha256};

mod packages;

use crate::agents::install::Stage;

pub(crate) const VERSION: &str = "3.13.18+20261110";
// Shared across runtime threads: one installation at a time. Valid private interpreters are
// remembered per data folder, so a later probe never replaces files used by a running kernel.
static INSTALLING: LazyLock<tokio::sync::Mutex<HashMap<PathBuf, PathBuf>>> =
    LazyLock::new(Default::default);
static NEXT: AtomicU64 = AtomicU64::new(0);

const PROBE: &str = "import sys,json,asyncio,socket,threading,traceback,base64,subprocess,ssl; print(json.dumps([sys.version_info[0],sys.version_info[1],sys.executable]))";

/// Transient installation work, for the existing turn's status rather than another page.
/// Copy: a phase or two counters, passed by value to its progress observer.
#[derive(Clone, Copy)]
pub(crate) enum Progress {
    Fetching { got: u64, of: u64 },
    Unpacking,
}

pub(crate) async fn resolve_with_progress(
    data: &Path,
    mut progress: impl FnMut(Progress),
) -> Result<PathBuf, String> {
    if let Some(found) = machine().await {
        return Ok(found);
    }
    let mut installing = INSTALLING.lock().await;
    let package = packages::here().ok_or_else(|| {
        // Owned: a real unsupported target, retained by the caller's error state.
        super::said::unsupported().to_string()
    })?;
    // Allocated once per resolution: these live in the machine-local data directory, or the
    // supplied throwaway data directory in a demo. No global interpreter installation.
    let parent = crate::own_git::place(data).join("python");
    if let Some(program) = installing.get(&parent) {
        // Owned: the kernel caller keeps its path after the installation guard is released.
        return Ok(program.clone());
    }
    // Owned by maintenance: an earlier process's unfinished package is not retained forever.
    let cleanup_parent = parent.clone();
    tokio::task::spawn_blocking(move || Stage::sweep(&cleanup_parent))
        .await
        .map_err(words)?;
    let place = parent.join(VERSION);
    let program = place.join(package.program);
    if let Some(found) = probe(&program).await {
        // Owned once per engine data folder: retained until shutdown to protect live kernels.
        installing.insert(parent, found.clone());
        return Ok(found);
    }
    // Unique per attempt: cancellation while extraction runs does not let a retry reuse the
    // same directory. Owned by its cleanup guard, then by the blocking extraction task.
    let stage = parent.join(format!(
        "get-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let stage_guard = Stage::new(stage.clone()).map_err(words)?;
    let archive = stage.join("archive.tar.gz");
    let mut file = std::io::BufWriter::new(std::fs::File::create(&archive).map_err(words)?);
    let mut hash = Sha256::new();
    let mut got = 0u64;
    let mut last_progress = 0u64;
    // Allocated once: the exact asset's immutable address, size and digest are pinned together.
    let url = format!(
        "https://github.com/astral-sh/python-build-standalone/releases/download/20261110/cpython-{VERSION}-{}-install_only_stripped.tar.gz",
        package.target
    );
    alpaa_connectors::fetch_each(&url, |chunk, _| {
        got += chunk.len() as u64;
        if got > package.size {
            // Owned: the caller retains this failed download's explanation.
            return Err(super::said::package_size().to_string());
        }
        file.write_all(chunk).map_err(words)?;
        hash.update(chunk);
        if got == package.size || got.saturating_sub(last_progress) >= 256 * 1024 {
            progress(Progress::Fetching {
                got,
                of: package.size,
            });
            last_progress = got;
        }
        Ok(())
    })
    .await?;
    file.flush().map_err(words)?;
    drop(file);
    if got != package.size || !crate::own_git::same_digest(&hash.finalize(), package.sha256) {
        // Owned: the turn keeps the explanation until its automatic retry.
        return Err(super::said::package_digest().to_string());
    }
    progress(Progress::Unpacking);
    let unpacked = stage.join("unpacked");
    // Owned by the blocking extraction: one path each, not the potentially large archive.
    let (from, into) = (archive, unpacked);
    let name = Path::new(package.program);
    let (mut stage_guard, unpacked) = tokio::task::spawn_blocking(move || {
        // The task owns cleanup until extraction ends, even if the caller stops waiting.
        crate::agents::install::unpack(&from, &into, name)?;
        Ok::<_, std::io::Error>((stage_guard, into))
    })
    .await
    .map_err(words)?
    .map_err(words)?;
    let staged_program = unpacked.join(package.program);
    if probe(&staged_program).await.is_none() {
        // Owned: the turn keeps the explanation until its automatic retry.
        return Err(super::said::package_unusable().to_string());
    }
    if place.exists() {
        // INVARIANT: this folder has not resolved in this process (INSTALLING has no entry),
        // so no kernel could have received its interpreter path from this resolver yet.
        std::fs::remove_dir_all(&place).map_err(words)?;
    }
    std::fs::rename(&unpacked, &place).map_err(words)?;
    stage_guard.clean();
    // Owned: retained for other conversations sharing this runtime; caller owns its path too.
    installing.insert(parent, program.clone());
    Ok(program)
}

/// Uses installed interpreters, without invoking the Windows Store's executable aliases.
async fn machine() -> Option<PathBuf> {
    // PATH inspection may touch a network drive: it stays off the runtime's worker threads.
    let candidates = tokio::task::spawn_blocking(|| {
        // Owned: a handful of executable paths survive the environment lookup.
        let mut found = Vec::new();
        let path = alpaa_connectors::env_var("PATH")?;
        let names: &[&str] = if cfg!(windows) {
            &["python3.exe", "python.exe"]
        } else {
            &["python3", "python"]
        };
        for dir in std::env::split_paths(&path) {
            if cfg!(windows)
                && dir.components().any(|c| {
                    c.as_os_str()
                        .to_str()
                        .is_some_and(|c| c.eq_ignore_ascii_case("WindowsApps"))
                })
            {
                continue;
            }
            for name in names {
                let executable = dir.join(name);
                if executable.is_file() && !found.contains(&executable) {
                    found.push(executable);
                }
            }
        }
        #[cfg(windows)]
        for base in [
            std::env::var_os("LOCALAPPDATA").map(|p| PathBuf::from(p).join("Programs/Python")),
            std::env::var_os("ProgramFiles").map(PathBuf::from),
        ]
        .into_iter()
        .flatten()
        {
            if let Ok(entries) = std::fs::read_dir(base) {
                for entry in entries.flatten() {
                    if entry.file_name().to_string_lossy().starts_with("Python") {
                        let executable = entry.path().join("python.exe");
                        if executable.is_file() && !found.contains(&executable) {
                            found.push(executable);
                        }
                    }
                }
            }
        }
        Some(found)
    })
    .await
    .ok()??;
    for executable in candidates {
        if let Some(found) = probe(&executable).await {
            return Some(found);
        }
    }
    None
}

async fn probe(program: &Path) -> Option<PathBuf> {
    let mut command = tokio::process::Command::new(program);
    command
        .args(["-I", "-S", "-X", "utf8", "-c", PROBE])
        .envs(alpaa_connectors::login_env().iter().map(|(k, v)| (k, v)))
        .kill_on_drop(true);
    #[cfg(windows)]
    command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW: discovery never opens a console.
    let output = tokio::time::timeout(Duration::from_secs(5), command.output())
        .await
        .ok()?
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let (major, minor, executable): (u32, u32, PathBuf) =
        serde_json::from_slice(&output.stdout).ok()?;
    (major == 3 && minor >= 10 && executable.is_absolute()).then_some(executable)
}

/// Owned: the system's words survive the operation and are displayed by the turn's error path.
fn words(error: impl std::fmt::Display) -> String {
    error.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Measures the shipped extractor and interpreter against a previously downloaded asset,
    /// without a provider, network access or modifying the machine's Python installation.
    #[tokio::test]
    #[ignore = "a local package measure, run by hand with A1PA_PYTHON_PACKAGE"]
    async fn private_python_package_measure() {
        let archive =
            PathBuf::from(std::env::var_os("A1PA_PYTHON_PACKAGE").expect("local archive"));
        let package = packages::here().expect("supported platform");
        let bytes = std::fs::read(&archive).expect("archive bytes");
        assert_eq!(bytes.len() as u64, package.size);
        assert!(crate::own_git::same_digest(
            &Sha256::digest(&bytes),
            package.sha256
        ));
        drop(bytes);
        let root = tempfile::tempdir().expect("owned extraction folder");
        let at = std::time::Instant::now();
        crate::agents::install::unpack(&archive, root.path(), Path::new(package.program))
            .expect("the production extractor");
        let program = root.path().join(package.program);
        assert!(
            probe(&program).await.is_some(),
            "stdlib and executable survive extraction"
        );
        fn size(at: &Path) -> u64 {
            std::fs::read_dir(at)
                .expect("entries")
                .map(|e| {
                    let e = e.expect("entry");
                    if e.file_type().expect("kind").is_dir() {
                        size(&e.path())
                    } else {
                        e.metadata().expect("metadata").len()
                    }
                })
                .sum()
        }
        println!(
            "Private Python: archive {} bytes, installed {} bytes after probe, extraction and probe {:?}",
            package.size,
            size(root.path()),
            at.elapsed()
        );
    }

    #[test]
    fn unfinished_installs_are_cleaned_only_after_their_owner_ends() {
        let root = tempfile::tempdir().expect("folder");
        let live = root.path().join("get-live");
        let mut stage = Stage::new(live.clone()).expect("owned stage");
        std::fs::write(live.join("archive"), b"still extracting").expect("live data");
        let abandoned = root.path().join("get-abandoned");
        std::fs::create_dir(&abandoned).expect("old stage");
        std::fs::write(abandoned.join("owner"), b"").expect("old owner");
        std::fs::write(abandoned.join("archive"), b"partial download").expect("old data");
        let other = root.path().join("somebody-elses-files");
        std::fs::create_dir(&other).expect("other folder");
        std::fs::write(other.join("owner"), b"").expect("other owner");
        Stage::sweep(root.path());
        assert_eq!(
            std::fs::read(live.join("archive")).expect("live unchanged"),
            b"still extracting"
        );
        assert!(!abandoned.exists());
        assert!(other.exists());
        stage.clean();
        assert!(!live.exists());
    }
}
