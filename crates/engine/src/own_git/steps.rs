//! A try, step by step: what is needed, the package fetched and checked, unpacked and set up with
//! no window, then put in place; and what the start settles before anything runs Git Bash.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};

use super::{GitBash, VERSION, Why};
use crate::Inner;
use crate::config::AgentShell;

/// A package as git-for-windows published it: its address, its size, and its SHA-256 as the
/// release notes list it (GitHub reports the same digest for the asset).
pub(super) struct Package {
    pub url: &'static str,
    pub size: u64,
    pub sha256: &'static str,
}

const X64: Package = Package {
    url: "https://github.com/git-for-windows/git/releases/download/v2.56.0.windows.4/PortableGit-2.56.0.4-64-bit.7z.exe",
    size: 60_087_472,
    sha256: "b1f3e52216e2ed6882d1bebfd4d3fdf319bec40d2edbbf9fd26ec4fd3fce7ed1",
};

const ARM64: Package = Package {
    url: "https://github.com/git-for-windows/git/releases/download/v2.56.0.windows.4/PortableGit-2.56.0.4-arm64.7z.exe",
    size: 59_668_120,
    sha256: "044110f9d951858452ddb5e4b5415ea0f2b5b2598e794d6fec77fe28b9aa8cc0",
};

/// The package for this processor; None where Git for Windows publishes no portable one.
fn package() -> Option<&'static Package> {
    match std::env::consts::ARCH {
        "x86_64" => Some(&X64),
        "aarch64" => Some(&ARM64),
        _ => None,
    }
}

/// Where the copy and its work folders go: the machine's own data folder for the user's data
/// folder (LocalAppData on Windows: never roamed with the profile nor redirected to a share), the
/// data folder itself for a throwaway one (`A1PA_DATA`). Allocated: a path, made on each use (a
/// few times a try).
pub(crate) fn place(data: &Path) -> PathBuf {
    match directories::ProjectDirs::from("", "", "a1pa") {
        Some(d) if d.data_dir() == data => d.data_local_dir().to_path_buf(),
        _ => data.to_path_buf(),
    }
}

/// Where the copy lives.
pub(crate) fn home(data: &Path) -> PathBuf {
    place(data).join("git")
}

/// Where a new copy is made, out of the way of the one in use.
pub(super) fn staging(data: &Path) -> PathBuf {
    place(data).join("git-get")
}

/// Where folders wait to be deleted: a rename is instant, a deletion of thousands of files is
/// not, so it happens later, on a thread of its own.
pub(super) fn trash(data: &Path) -> PathBuf {
    place(data).join("git-trash")
}

/// The file in a copy that says its release, written once it is whole: the copy follows a1pa's
/// pin by it.
pub(super) const MARK: &str = ".a1pa-version";

/// The folder the package unpacks itself in, beside itself; the package's name in the stage.
pub(super) const UNPACKED: &str = "PortableGit";
const EXE: &str = "PortableGit.7z.exe";

/// Progress is told this often, in bytes (about sixty times for the whole package).
const STEP: u64 = 1 << 20;

/// The most each step takes: far beyond what they take on a slow link or disk (a few minutes,
/// about a minute, a second).
const FETCH_LIMIT: Duration = Duration::from_secs(45 * 60);
const UNPACK_LIMIT: Duration = Duration::from_secs(15 * 60);
const SETUP_LIMIT: Duration = Duration::from_secs(5 * 60);

/// What a whole copy holds: Bash and its tools, and git as the git panel runs it.
const WHOLE: [&str; 4] = [
    "bin/bash.exe",
    "usr/bin/bash.exe",
    "cmd/git.exe",
    "usr/bin/ls.exe",
];

/// One try: fetches, checks and unpacks the package where a copy is needed, then puts it in
/// place if no copy is there yet (an update waits, staged, for the next start). True if a new
/// copy went in place.
pub(super) async fn try_install(inner: &Arc<Inner>) -> Result<bool, Why> {
    // Copied: the blocking steps below own it.
    let data = inner.paths.data.clone();
    let users = crate::shell::users_git_bash(&home(&data)).is_some();
    if !needed(&data, inner.config.read().agent_shell, users) {
        return Ok(false);
    }
    let Some(package) = package() else {
        inner.tell_git_bash(GitBash::Missing);
        return Ok(false);
    };
    let stage = staging(&data);
    if !is_current(&stage.join(UNPACKED)) {
        // What earlier tries left goes first: the trash never grows from one try to the next.
        // Copied: the blocking step owns it.
        let at = data.clone();
        blocking(move || {
            empty_trash(&at);
            let stage = staging(&at);
            if stage.join(UNPACKED).exists() {
                throw(&at, &stage.join(UNPACKED))?;
                empty_trash(&at);
            }
            std::fs::create_dir_all(&stage).map_err(system)
        })
        .await?;
        // A package checked by an earlier try is kept: only a missing or wrong one is fetched.
        if !verified(&stage.join(EXE), package) {
            let fetched = fetch(inner, package, &stage);
            tokio::time::timeout(FETCH_LIMIT, fetched)
                .await
                .map_err(|_| Why::Slow)??;
        }
        // The setting may have changed while it came: kept for later then, nothing unpacked.
        if !needed(&data, inner.config.read().agent_shell, users) {
            return Ok(false);
        }
        inner.tell_git_bash(GitBash::Unpacking);
        // Shared with the blocking step, which ends its programs once the engine leaves; the
        // stage's path, owned by it.
        let (stop, at) = (Arc::clone(inner), stage);
        blocking(move || unpack(&at, package, &|| stop.leaving())).await?;
    }
    // Moved: the blocking step owns it.
    let at = data;
    let placed = blocking(move || Ok(put_in_place(&at, false))).await?;
    Ok(placed)
}

/// Whether a copy is needed: none where the user has Git Bash; an update where a1pa's copy is of
/// another release than the pin; a first copy only where the agents' shell is Bash.
pub(super) fn needed(data: &Path, choice: AgentShell, users: bool) -> bool {
    if users {
        return false;
    }
    let own = home(data);
    if own.join("bin").join("bash.exe").is_file() {
        return !is_current(&own);
    }
    choice == AgentShell::Bash
}

/// Whether the copy at `dir` is whole and of the pinned release.
pub(super) fn is_current(dir: &Path) -> bool {
    std::fs::read(dir.join(MARK)).is_ok_and(|said| said == VERSION.as_bytes())
}

async fn blocking<T: Send + 'static>(
    f: impl FnOnce() -> Result<T, Why> + Send + 'static,
) -> Result<T, Why> {
    tokio::task::spawn_blocking(f)
        .await
        .map_err(|e| Why::System(e.to_string()))?
}

/// The system's words for an error. Allocated: the words the state carries.
fn system(e: std::io::Error) -> Why {
    Why::System(e.to_string())
}

/// Fetches the package into `stage`, checking its size and SHA-256 as it comes: nothing of it is
/// kept, let alone run, unless both are the pinned ones (a partial file is deleted, whatever
/// stopped it).
async fn fetch(inner: &Inner, package: &Package, stage: &Path) -> Result<(), Why> {
    use sha2::{Digest, Sha256};
    use std::io::Write;
    /// Deletes the partial file unless it was renamed into place.
    struct Part(PathBuf, bool);
    impl Drop for Part {
        fn drop(&mut self) {
            if !self.1 {
                let _ = std::fs::remove_file(&self.0);
            }
        }
    }
    let mut part = Part(stage.join("PortableGit.7z.exe.part"), false);
    let file = std::fs::File::create(&part.0).map_err(system)?;
    // Allocated: one buffer for the whole fetch, so the disk is written in large pieces (each
    // write a moment on the runtime's thread, as a socket read is).
    let mut out = std::io::BufWriter::with_capacity(STEP as usize, file);
    let mut hash = Sha256::new();
    let (mut got, mut told) = (0u64, 0u64);
    inner.tell_git_bash(GitBash::Fetching {
        got: 0,
        of: package.size,
    });
    let fetched = alpaa_connectors::fetch_each(package.url, |chunk, _| {
        if inner.leaving() {
            // Allocated: the words of a stop nobody is shown (the engine is leaving).
            return Err("stopped".into());
        }
        got += chunk.len() as u64;
        if got > package.size {
            return Err(String::new());
        }
        hash.update(chunk);
        out.write_all(chunk).map_err(|e| e.to_string())?;
        if got - told >= STEP || got == package.size {
            told = got;
            inner.tell_git_bash(GitBash::Fetching {
                got,
                of: package.size,
            });
        }
        Ok(())
    })
    .await;
    if got > package.size {
        return Err(Why::Fingerprint);
    }
    fetched.map_err(Why::Network)?;
    out.into_inner().map_err(|e| system(e.into_error()))?;
    if got != package.size || !same(&hash.finalize(), package.sha256) {
        return Err(Why::Fingerprint);
    }
    std::fs::rename(&part.0, stage.join(EXE)).map_err(system)?;
    part.1 = true;
    Ok(())
}

/// Whether the file at `path` is the package, by its size and SHA-256 read from the disk: checked
/// again right before it runs, so only the bytes checked are ever run.
fn verified(path: &Path, package: &Package) -> bool {
    use sha2::{Digest, Sha256};
    let Ok(mut file) = std::fs::File::open(path) else {
        return false;
    };
    if file.metadata().map_or(true, |m| m.len() != package.size) {
        return false;
    }
    let mut hash = Sha256::new();
    std::io::copy(&mut file, &mut hash).is_ok() && same(&hash.finalize(), package.sha256)
}

/// Whether `digest` is the one `hex` writes (lowercase), with nothing allocated.
pub(crate) fn same(digest: &[u8], hex: &str) -> bool {
    hex.len() == digest.len() * 2
        && digest
            .iter()
            .zip(hex.as_bytes().chunks(2))
            .all(|(byte, pair)| {
                std::str::from_utf8(pair)
                    .ok()
                    .and_then(|pair| u8::from_str_radix(pair, 16).ok())
                    == Some(*byte)
            })
}

/// Unpacks the package checked in `stage`, then runs the setup step Git for Windows runs after
/// it, and marks the copy whole. `stop`: the engine is leaving, the programs are ended.
fn unpack(stage: &Path, package: &Package, stop: &dyn Fn() -> bool) -> Result<(), Why> {
    let exe = stage.join(EXE);
    if !verified(&exe, package) {
        let _ = std::fs::remove_file(&exe);
        return Err(Why::Fingerprint);
    }
    // A self-extracting archive: `-y` takes its defaults without a question, `-gm2` shows no
    // window at all (checked: none opens), and it unpacks itself beside itself, in
    // `PortableGit`.
    let unpacked = run_hidden(
        Command::new(&exe).args(["-y", "-gm2"]).current_dir(stage),
        UNPACK_LIMIT,
        stop,
    )?;
    let root = stage.join(UNPACKED);
    if !unpacked || !WHOLE.iter().all(|f| root.join(f).is_file()) {
        return Err(Why::Unpacked);
    }
    // What the package runs after unpacking, which a hidden unpacking skips: it sets up Bash's
    // own files, then deletes itself (cmd then exits with 1, finding its script gone).
    let setup = root.join("post-install.bat");
    if !setup.is_file() {
        return Err(Why::Unpacked);
    }
    run_hidden(
        Command::new(cmd_exe()?)
            .args(["/d", "/c", "post-install.bat"])
            .current_dir(&root),
        SETUP_LIMIT,
        stop,
    )?;
    if setup.exists() {
        return Err(Why::Setup);
    }
    std::fs::write(root.join(MARK), VERSION).map_err(system)?;
    let _ = std::fs::remove_file(&exe);
    Ok(())
}

/// Windows' command interpreter, by its own path: never one a folder of the PATH could hold.
fn cmd_exe() -> Result<PathBuf, Why> {
    std::env::var_os("SystemRoot")
        .or_else(|| std::env::var_os("windir"))
        .map(|root| PathBuf::from(root).join("System32").join("cmd.exe"))
        .ok_or_else(|| Why::System("SystemRoot is not set".into()))
}

/// Runs a program with no window and no input, waiting `limit` at most, or until `stop` (then
/// it is ended). True if it exited with success.
fn run_hidden(cmd: &mut Command, limit: Duration, stop: &dyn Fn() -> bool) -> Result<bool, Why> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // No console window for a console program (cmd, Bash).
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(system)?;
    let until = Instant::now() + limit;
    loop {
        if let Some(status) = child.try_wait().map_err(system)? {
            return Ok(status.success());
        }
        if stop() || Instant::now() >= until {
            let _ = child.kill();
            let _ = child.wait();
            return Err(Why::Slow);
        }
        std::thread::sleep(Duration::from_millis(200));
    }
}

/// Moves `dir` into the trash, under a name of its own. Err: it could not move (a program of it
/// runs).
pub(super) fn throw(data: &Path, dir: &Path) -> Result<(), Why> {
    let bin = trash(data);
    std::fs::create_dir_all(&bin).map_err(system)?;
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    std::fs::rename(dir, bin.join(nanos.to_string())).map_err(system)
}

/// Deletes what waits in the trash (hundreds of megabytes: on a blocking thread).
pub(super) fn empty_trash(data: &Path) {
    let bin = trash(data);
    if bin.exists()
        && let Err(e) = std::fs::remove_dir_all(&bin)
    {
        tracing::warn!("a1pa's Git Bash: emptying {}: {e}", bin.display());
    }
}

/// Puts the copy made in `git-get` where it is used: where there is none yet, or, at the start
/// (`replace`), in place of an older one, which nothing runs then. False: it waits, staged.
pub(super) fn put_in_place(data: &Path, replace: bool) -> bool {
    let (home, stage) = (home(data), staging(data));
    if home.exists() && (!replace || throw(data, &home).is_err()) {
        return false;
    }
    if std::fs::rename(stage.join(UNPACKED), &home).is_err() {
        return false;
    }
    let _ = std::fs::remove_dir_all(&stage);
    true
}

/// At the start, before anything runs Git Bash: a new copy left staged goes in place, a copy the
/// user's own Git for Windows made useless goes (`users`: it was found), and what an interrupted
/// try left goes. Only renames, here; true if the trash then holds something to delete
/// (`empty_trash`, off the start's path).
pub(super) fn settle(data: &Path, users: bool) -> bool {
    let stage = staging(data);
    let staged = stage.join(UNPACKED);
    if is_current(&staged) && !users {
        put_in_place(data, true);
    } else if staged.exists() {
        // Unpacked halfway (or useless now): the checked package beside it stays for the next try.
        let _ = throw(data, &staged);
    }
    if users {
        if stage.exists() {
            let _ = throw(data, &stage);
        }
        let home = home(data);
        if home.exists() {
            let _ = throw(data, &home);
        }
    }
    trash(data).exists()
}

/// What the start does with it (Windows only: elsewhere, the agents keep their CLI's shell).
/// Returns `(users_git_bash, git_on_path)` from the single `PATH` scan so `look_for_bash` reuses
/// it instead of scanning `PATH` again.
pub(crate) fn settle_at_start(inner: &Inner) -> (Option<PathBuf>, bool) {
    if !cfg!(windows) {
        return (None, false);
    }
    let data = &inner.paths.data;
    let (users, git_on_path) = crate::shell::users_git_bash_and_path(&home(data));
    if settle(data, users.is_some()) {
        // Copied: the blocking task owns it.
        let data = data.clone();
        inner.rt.spawn_blocking(move || empty_trash(&data));
    }
    (users, git_on_path)
}
