//! What differs between platforms when running a CLI (AGENTS.md §10).

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use tokio::process::{Child, Command};

mod guard;
pub mod hold;
#[cfg(windows)]
mod holders;
pub mod machine;
#[cfg(windows)]
mod spare;
#[cfg(windows)]
mod tree;
#[cfg(unix)]
mod unix_tree;
#[cfg(unix)]
use unix_tree::{below, kill_group};

/// The watchdog of the CLIs (Windows): what has a window outlives the app.
pub use guard::{ARG as GUARD_ARG, serve as serve_guard, watchdog as guard_watchdog};
#[cfg(windows)]
pub(crate) use guard::{BenchProcesses, bench_processes, tie};
pub use guard::{bench_held, bench_holds, bench_let_go};
pub(crate) use guard::{guard, guard_for};
pub use guard::{guard_process, guard_process_for, release_process};

/// A child process with no console window of its own (Windows), killed with its call; on Unix
/// it leads a process group of its own, so whatever it starts can be killed with it.
pub(crate) fn command(program: &Path) -> Command {
    let mut cmd = Command::new(program);
    // The login shell's variables over a1pa's own (`set_login_env`), the PATH among them.
    cmd.envs(login_env().iter().map(|(k, v)| (k, v)));
    cmd.kill_on_drop(true);
    #[cfg(windows)]
    {
        // CREATE_NO_WINDOW: a GUI app's console children must not flash a window.
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    #[cfg(unix)]
    cmd.process_group(0);
    cmd
}

/// The variables of the user's login shell (macOS, Linux: `alpaa_engine::login_env`), set once:
/// laid over the environment a1pa was started with in every program it looks for and starts,
/// never written into a1pa's own environment (other threads read it, C libraries among them).
static LOGIN: OnceLock<Vec<(OsString, OsString)>> = OnceLock::new();

/// Sets the login shell's variables, once.
pub fn set_login_env(vars: Vec<(OsString, OsString)>) {
    let _ = LOGIN.set(vars);
}

/// The login shell's variables (none until set, and none on Windows).
pub fn login_env() -> &'static [(OsString, OsString)] {
    LOGIN.get().map_or(&[], Vec::as_slice)
}

/// Variable `name` as a program a1pa starts sees it: the login shell's, else a1pa's own.
pub fn env_var(name: &str) -> Option<OsString> {
    let login = login_env().iter().find(|(k, _)| k == name);
    // Copied: a value read out of the shared list, for the caller to keep.
    login
        .map(|(_, v)| v.clone())
        .or_else(|| std::env::var_os(name))
}

/// The environment a program a1pa starts gets: a1pa's own, the login shell's over it.
pub fn vars_os() -> Vec<(OsString, OsString)> {
    let login = login_env();
    // Allocated: the child's own copy, once per program started.
    let mut vars: Vec<(OsString, OsString)> = std::env::vars_os()
        .filter(|(k, _)| !login.iter().any(|(l, _)| l == k))
        .collect();
    // Copied: the child owns its environment.
    vars.extend(login.iter().cloned());
    vars
}

/// Where a1pa keeps what lies deep in its data folder (its working copies): a program started
/// in one of them is told to let git take paths past 260 characters (`deep_env`). One per engine
/// of the process (the tests run several).
static DEEP: std::sync::RwLock<Vec<PathBuf>> = std::sync::RwLock::new(Vec::new());

/// Adds `root` to the folders whose programs let git take long paths (`deep_env`).
pub fn add_deep_root(root: PathBuf) {
    // A poisoned lock only means a writer panicked between two plain pushes: the list is whole.
    let mut roots = DEEP.write().unwrap_or_else(|e| e.into_inner());
    if !roots.contains(&root) {
        roots.push(root);
    }
}

/// What a1pa adds to the environment of a CLI or an agent it launches for a conversation's work:
/// the conversation's id (`alpaa_core::CONVERSATION_VAR`) and the program of a1pa's command line
/// (`A1PA_CLI`, when it is beside this one), so a command typed in the agent's shell starts a
/// child of its conversation. Nothing for a chat.
pub fn a1pa_env(work: Option<&alpaa_core::Work>) -> Vec<(OsString, OsString)> {
    static CLI: std::sync::OnceLock<Option<PathBuf>> = std::sync::OnceLock::new();
    let Some((name, id)) = work.and_then(|w| w.conversation_env()) else {
        return Vec::new();
    };
    // Allocated: two variables, once per call.
    let mut out = vec![(OsString::from(name), OsString::from(id))];
    let cli = CLI.get_or_init(|| {
        let exe = std::env::current_exe().ok()?;
        let cli = exe.with_file_name(format!("a1pa-tui{}", std::env::consts::EXE_SUFFIX));
        cli.is_file().then_some(cli)
    });
    if let Some(cli) = cli {
        out.push((OsString::from("A1PA_CLI"), cli.clone().into_os_string()));
    }
    out
}

/// The variables a program started in `dir` gets over its environment so that git takes paths
/// past 260 characters (`core.longpaths`, by git's own variables for a setting): on Windows, for
/// a folder within a working copy deep in the data folder (`add_deep_root`), where an agent, a
/// setup or a script commits and checks out as a1pa's own runs of git do; nothing elsewhere.
pub fn deep_env(dir: &Path) -> Vec<(OsString, OsString)> {
    if !cfg!(windows) {
        return Vec::new();
    }
    let deep = DEEP
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .iter()
        .any(|root| dir.starts_with(root));
    match deep {
        true => long_paths(&vars_os()),
        false => Vec::new(),
    }
}

/// `core.longpaths` as git's variables for a setting add it to environment `vars`: after what
/// the user set by the same variables, never over a value of theirs for that key; nothing when
/// those variables do not read. An empty count is none, as git reads it.
pub(crate) fn long_paths(vars: &[(OsString, OsString)]) -> Vec<(OsString, OsString)> {
    const KEY: &str = "core.longpaths";
    // Names compared as Windows does, without case.
    let get = |name: &str| {
        vars.iter()
            .find(|(k, _)| k.to_string_lossy().eq_ignore_ascii_case(name))
            .map(|(_, v)| v.to_string_lossy())
    };
    let count = match get("GIT_CONFIG_COUNT").as_deref().map(str::trim) {
        None | Some("") => 0,
        Some(v) => match v.parse::<usize>() {
            Ok(n) => n,
            Err(_) => return Vec::new(),
        },
    };
    // The user's own keys, looked at by name (their count may be any number): one of them for
    // this key wins.
    let theirs = vars.iter().any(|(k, v)| {
        let k = k.to_string_lossy();
        let index = k
            .get(..15)
            .filter(|p| p.eq_ignore_ascii_case("GIT_CONFIG_KEY_"))
            .and_then(|_| k[15..].parse::<usize>().ok());
        index.is_some_and(|n| n < count) && v.to_string_lossy().trim().eq_ignore_ascii_case(KEY)
    });
    if theirs {
        return Vec::new();
    }
    // Allocated: three variables, once per program started in a copy.
    vec![
        (
            format!("GIT_CONFIG_KEY_{count}").into(),
            OsString::from(KEY),
        ),
        (
            format!("GIT_CONFIG_VALUE_{count}").into(),
            OsString::from("true"),
        ),
        ("GIT_CONFIG_COUNT".into(), (count + 1).to_string().into()),
    ]
}

/// The ids of the processes now running, as the system lists them (an empty list: it gave
/// none); on the calling thread, which reads the process list.
pub(crate) fn running() -> Vec<u32> {
    // One id per process, a few hundred, read once by the caller.
    #[cfg(windows)]
    {
        tree::processes().into_iter().map(|(pid, _)| pid).collect()
    }
    #[cfg(unix)]
    {
        unix_tree::processes()
            .into_iter()
            .map(|(pid, _, _)| pid)
            .collect()
    }
}

/// Ends process `pid`, which a1pa started, and all that is below it (its group elsewhere than on
/// Windows), now, on the calling thread (it reads the process list): a project's script the user
/// or an agent stops (`alpaa_engine::scripts`).
pub fn end_tree(pid: u32) {
    #[cfg(windows)]
    tree::kill(pid, false);
    #[cfg(unix)]
    unix_tree::end_now(pid);
}

/// Stop an owned, guarded runtime as a unit, including commands whose intermediate parent
/// already exited. Its child handle must still be held, so the process number cannot be reused.
pub fn end_guarded_process(pid: u32) {
    #[cfg(windows)]
    guard::end(pid);
    #[cfg(unix)]
    guard::end_owned(pid);
    end_tree(pid);
}

/// A process group created by an owned runtime (Unix). It remains guarded even after its
/// intermediate parent exits, using the same watchdog as native CLI commands.
pub fn adopt_process_group(parent: u32, group: u32) {
    #[cfg(unix)]
    guard::adopt_owned(parent, group);
    #[cfg(not(unix))]
    let _ = (parent, group);
}

/// Ends a CLI and its tree (its group elsewhere than on Windows), for a call that ends otherwise
/// than by a stop (broken, too slow to exit, a sign-in done: the browser it opened stays): a
/// program its tree no longer reaches (a dev server Git Bash left with no live parent, a
/// command's shell in a session of its own) outlives the call and dies with the app.
pub(crate) async fn kill(child: &mut Child) {
    #[cfg(windows)]
    if let Some(pid) = child.id() {
        // A look at the process list and a few calls: quick, but not on the runtime's threads.
        let _ = tokio::task::spawn_blocking(move || tree::kill(pid, false)).await;
    }
    #[cfg(unix)]
    if let Some(pid) = child.id() {
        kill_group(pid, &[]);
    }
    let _ = child.start_kill();
    let _ = child.wait().await;
}

/// What is below a CLI, read before it is told to stop (elsewhere than on Windows, where its job
/// holds it all): once it has exited, what it started is no longer below it.
#[derive(Default)]
pub(crate) struct Below(#[cfg(unix)] Vec<(u32, u32)>);

/// What is below `child` now (`Below`).
pub(crate) async fn below_now(child: &Child) -> Below {
    #[cfg(unix)]
    if let Some(pid) = child.id() {
        return Below(below(pid).await);
    }
    let _ = child;
    Below::default()
}

/// Ends a CLI with everything its call started, for a user's stop or a look done (which leaves
/// nothing behind it): on Windows its own job (what has no live parent left too, and what it left
/// when it exited first), then its tree (what it started before the guard took it, or all of it
/// without a job); elsewhere its group and all that is below it in the process list.
pub(crate) async fn stop(child: &mut Child) {
    let below = below_now(child).await;
    stop_with(child, below).await;
}

/// `stop`, with what was below the CLI read before it was told to stop (`below_now`): a CLI that
/// exits on its input closed takes its tree with it.
pub(crate) async fn stop_with(child: &mut Child, below: Below) {
    #[cfg(windows)]
    if let Some(pid) = child.id() {
        // A look at the process list and a few calls: quick, but not on the runtime's threads.
        let _ = tokio::task::spawn_blocking(move || {
            guard::end(pid);
            tree::kill(pid, false);
        })
        .await;
    }
    #[cfg(windows)]
    let _ = below;
    #[cfg(unix)]
    if let Some(pid) = child.id() {
        // Read again now, for what it started since; what it held before stays in `below`. A
        // handful: the tree.
        let mut all = below.0;
        for p in unix_tree::below(pid).await {
            if !all.contains(&p) {
                all.push(p);
            }
        }
        kill_group(pid, &all);
    }
    let _ = child.start_kill();
    let _ = child.wait().await;
}

/// A program a1pa keeps for a while (a user's MCP server): when it goes, all it started goes with
/// it (a server run through `npx` is a tree: the script's shell, Node, the server itself), where
/// dropping the `Child` alone ends only the first.
pub(crate) struct Owned(Option<Child>);

impl Owned {
    pub(crate) fn new(child: Child) -> Owned {
        Owned(Some(child))
    }
}

impl Drop for Owned {
    fn drop(&mut self) {
        let Some(child) = self.0.take() else {
            return;
        };
        let Some(pid) = child.id() else {
            return;
        };
        // Its job, at once: a call, and before the `Child` itself is killed as it drops.
        #[cfg(windows)]
        {
            guard::end(pid);
            drop(child);
        }
        // Its tree read in the process list, then the `Child` killed as it drops: off the
        // dropping thread, which the program's tree would hold up. Named: the thread's name,
        // once per program ended.
        #[cfg(unix)]
        {
            let ended = std::thread::Builder::new()
                .name("a1pa-end-tree".into())
                .spawn(move || {
                    unix_tree::end_now(pid);
                    drop(child);
                });
            if let Err(e) = ended {
                tracing::debug!("a program's tree was not ended: {e}");
            }
        }
    }
}

/// What a CLI that ends now leaves running in sessions of its own (Claude Code starts each
/// command's shell in one: a dev server among them) goes under the guard by its group, to die with
/// the app once the CLI is gone (elsewhere than on Windows, where the CLI's job holds it already).
/// Called while the CLI still runs: once it is gone, they are no longer below it.
pub(crate) async fn adopt(child: &Child) {
    #[cfg(unix)]
    if let Some(pid) = child.id() {
        guard::adopt(pid, &unix_tree::sessions(pid).await);
    }
    #[cfg(not(unix))]
    let _ = child;
}

/// Ends, off the caller, what a stopped piece of background work left running: the processes
/// the CLI `cli` started that still hold its output file `path` (Windows, where the CLI's own
/// stop misses what Git Bash started; elsewhere it ends the work's process group, which holds it
/// all). One that no longer holds the file (its output sent elsewhere) stays, and dies with the
/// app.
pub(crate) fn end_left_over(path: String, cli: Option<u32>) {
    #[cfg(windows)]
    {
        // A look at which processes hold the file takes a few hundred milliseconds: apart.
        // Named: the thread's name, once per job stopped.
        let looked = std::thread::Builder::new()
            .name("a1pa-left-over".into())
            .spawn(move || holders::end_left_over(std::path::Path::new(&path), cli));
        if let Err(e) = looked {
            tracing::debug!("what a stopped job left running was not looked for: {e}");
        }
    }
    #[cfg(not(windows))]
    let _ = (path, cli);
}

/// Whether some process holds file `path` open: on Windows, where it then cannot be opened
/// without sharing it (a look of a few microseconds). Elsewhere nothing tells so cheaply: false,
/// the file's own locks have to say it.
pub(crate) fn held_open(path: &Path) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        /// `ERROR_SHARING_VIOLATION`.
        const SHARED: i32 = 32;
        std::fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(path)
            .is_err_and(|e| e.raw_os_error() == Some(SHARED))
    }
    #[cfg(not(windows))]
    {
        let _ = path;
        false
    }
}

/// A program the user named, as a shell would find it: a path as it is, else the first match
/// on the PATH. On Windows a name without extension is tried as an executable, then as the
/// script npm installs a Node CLI as (`gemini.cmd`), which the standard library starts through
/// the command interpreter with its arguments escaped.
pub fn program(name: &str) -> Option<PathBuf> {
    let name = name.trim();
    if name.is_empty() {
        return None;
    }
    let as_path = Path::new(name);
    if as_path.components().count() > 1 || as_path.is_absolute() {
        return as_path.is_file().then(|| as_path.to_path_buf());
    }
    let path = env_var("PATH")?;
    let tries: &[&str] = if cfg!(windows) && as_path.extension().is_none() {
        &["exe", "cmd", "bat"]
    } else {
        &[""]
    };
    std::env::split_paths(&path).find_map(|dir| {
        tries.iter().find_map(|ext| {
            let p = if ext.is_empty() {
                dir.join(name)
            } else {
                dir.join(format!("{name}.{ext}"))
            };
            p.is_file().then_some(p)
        })
    })
}

/// The executable `name` on the PATH.
fn on_path(name: &str) -> Option<PathBuf> {
    let path = env_var("PATH")?;
    // On Windows only a real executable: npm also leaves extensionless shell scripts there.
    let file = if cfg!(windows) {
        format!("{name}.exe")
    } else {
        name.to_string()
    };
    std::env::split_paths(&path)
        .map(|dir| dir.join(&file))
        .find(|p| p.is_file())
}

/// Where a CLI installed by npm keeps its native binary: npm's shim directory holds only a
/// script launching it through Node, which we neither need nor want between us and the CLI.
fn npm_native(name: &str) -> Option<PathBuf> {
    let path = env_var("PATH")?;
    let (os, arch) = (std::env::consts::OS, std::env::consts::ARCH);
    let (pkg_os, triple) = match (os, arch) {
        ("windows", "x86_64") => ("win32-x64", "x86_64-pc-windows-msvc"),
        ("windows", "aarch64") => ("win32-arm64", "aarch64-pc-windows-msvc"),
        ("macos", "x86_64") => ("darwin-x64", "x86_64-apple-darwin"),
        ("macos", "aarch64") => ("darwin-arm64", "aarch64-apple-darwin"),
        ("linux", "x86_64") => ("linux-x64", "x86_64-unknown-linux-musl"),
        ("linux", "aarch64") => ("linux-arm64", "aarch64-unknown-linux-musl"),
        _ => return None,
    };
    let exe = if cfg!(windows) {
        format!("{name}.exe")
    } else {
        name.to_string()
    };
    let platform = format!("{name}-{pkg_os}");
    std::env::split_paths(&path).find_map(|dir| {
        let shim = if cfg!(windows) {
            dir.join(format!("{name}.cmd"))
        } else {
            dir.join(name)
        };
        if !shim.exists() {
            return None;
        }
        let roots = [dir.join("node_modules"), dir.join("../lib/node_modules")];
        roots.iter().find_map(|root| {
            let pkg = root.join("@openai").join(name);
            [
                pkg.join("node_modules").join("@openai").join(&platform),
                root.join("@openai").join(&platform),
            ]
            .into_iter()
            .map(|p| p.join("vendor").join(triple).join("bin").join(&exe))
            .find(|p| p.is_file())
        })
    })
}

/// Where a native installer puts a CLI (Claude Code's: `~/.local/bin`): found there even
/// before the app sees the PATH the installer changed (the app's PATH is the one it started
/// with, and the login shell's read once at start).
fn installed_native(name: &str) -> Option<PathBuf> {
    // The file's name and its path, built once per lookup (a CLI is looked up when it starts).
    let file = if cfg!(windows) {
        format!("{name}.exe")
    } else {
        name.to_string()
    };
    let p = std::env::home_dir()?.join(".local").join("bin").join(file);
    p.is_file().then_some(p)
}

/// A CLI's executable: the one configured, else the native one named `name` found on the PATH,
/// where its native installer puts it, or under npm's shim. A configured bare name is looked up
/// the same way (never npm's script); a configured path must be a file. A configured one that
/// is not found is not replaced by another: None.
pub(crate) fn resolve(configured: Option<&Path>, name: &str) -> Option<PathBuf> {
    let name = match configured {
        Some(p) if p.components().count() == 1 && !p.is_absolute() => p.to_str()?,
        Some(p) => return p.is_file().then(|| p.to_path_buf()),
        None => name,
    };
    on_path(name)
        .or_else(|| installed_native(name))
        .or_else(|| npm_native(name))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vars(list: &[(&str, &str)]) -> Vec<(OsString, OsString)> {
        list.iter()
            .map(|(k, v)| ((*k).into(), (*v).into()))
            .collect()
    }

    fn sorted(mut v: Vec<(OsString, OsString)>) -> Vec<(String, String)> {
        v.sort();
        v.into_iter()
            .map(|(k, v)| (k.to_string_lossy().into(), v.to_string_lossy().into()))
            .collect()
    }

    /// Long paths go after the user's own git settings by variables, never over theirs for the
    /// same key (named in any case), never through a count that does not read; an empty count is
    /// none.
    #[test]
    fn long_paths_join_the_users_git_settings() {
        let added = |list: &[(&str, &str)]| sorted(long_paths(&vars(list)));
        let first = sorted(vars(&[
            ("GIT_CONFIG_KEY_0", "core.longpaths"),
            ("GIT_CONFIG_VALUE_0", "true"),
            ("GIT_CONFIG_COUNT", "1"),
        ]));
        assert_eq!(added(&[("PATH", "x")]), first);
        assert_eq!(added(&[("GIT_CONFIG_COUNT", "")]), first);
        assert_eq!(
            added(&[
                ("git_config_count", "1"),
                ("GIT_CONFIG_KEY_0", "user.name"),
                ("GIT_CONFIG_VALUE_0", "A"),
            ]),
            sorted(vars(&[
                ("GIT_CONFIG_KEY_1", "core.longpaths"),
                ("GIT_CONFIG_VALUE_1", "true"),
                ("GIT_CONFIG_COUNT", "2"),
            ]))
        );
        let theirs = [
            ("GIT_CONFIG_COUNT", "4000000000"),
            ("git_config_key_7", "Core.LongPaths"),
            ("GIT_CONFIG_VALUE_7", "false"),
        ];
        assert_eq!(added(&theirs), Vec::new(), "their own value stays");
        assert_eq!(added(&[("GIT_CONFIG_COUNT", "many")]), Vec::new());
    }
}
