//! The host a command line starts when no engine runs, detached from the command (no console and
//! out of its job under Windows, a session of its own elsewhere). Where the window's program sits
//! beside this one and the system shows its sign (the notification area's icon on Windows, the
//! tray on a Linux desktop, the Dock on macOS), it is a1pa's background mode (`BACKGROUND`): the
//! window's program with no window yet, hosting as a window closed with work going on does, seen
//! and quit by its sign, its Open bringing up the window in the same process. Elsewhere (no
//! window's program, no desktop: a server reached by SSH), it is this program again with no
//! screen (`ARG`), that takes the data folder as a terminal would (`host::Front::start`). Either
//! lets the folder go once nothing keeps it working (`background`) for a minute (`GRACE`), so the
//! next command finds it. The CLIs it runs die with it, as with any host.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crate::config::Paths;
use crate::host::Front;
use crate::{Options, connect};

/// The argument that makes this program the command line's host.
pub const ARG: &str = "--a1pa-host";

/// The argument that starts the window's program as a1pa's background mode, for the command
/// line: hosting with no window, its sign shown.
pub const BACKGROUND: &str = "--a1pa-background";

/// How long the command line's host stays once nothing keeps it working: the next command finds
/// it. How often the screenless one looks.
pub const GRACE: Duration = Duration::from_secs(60);
const LOOK: Duration = Duration::from_secs(2);

/// The window's program beside this one, when this system shows a1pa's sign: the command line's
/// host is then a1pa's background mode. On Linux, only on a desktop (a display to reach); never
/// for a command typed over SSH, whose desktop (if any) is not the user's screen.
fn window_program() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    // Allocated: the program's name, once per host started.
    let window = exe.with_file_name(format!("a1pa{}", std::env::consts::EXE_SUFFIX));
    let set = |v: &str| std::env::var_os(v).is_some_and(|s| !s.is_empty());
    let ssh = set("SSH_CONNECTION") || set("SSH_TTY");
    let desktop =
        cfg!(any(windows, target_os = "macos")) || set("DISPLAY") || set("WAYLAND_DISPLAY");
    (desktop && !ssh && window != exe && window.is_file()).then_some(window)
}

/// What a capture or a script sets for a window, never for the command line's host: its folders,
/// theme, color, size and script would act on the folder `--data` names. A demo scenario stays
/// only on a throwaway folder (`A1PA_DATA`), as the screenless host keeps it.
const NOT_FOR_THE_HOST: [&str; 7] = [
    "A1PA_FOLDER",
    "A1PA_THEME",
    "A1PA_SIGNATURE",
    "A1PA_WINDOW",
    "A1PA_SCRIPT",
    "A1PA_CAPTURE",
    "A1PA_STARTUP",
];

/// The paths of a host started for the command line: the data folder of the command that
/// started it (`--data`), whatever its own environment says.
pub fn paths() -> Paths {
    let mut paths = Paths::detect();
    let mut args = std::env::args_os().skip(1);
    while let Some(arg) = args.next() {
        if arg == "--data"
            && let Some(dir) = args.next()
        {
            paths.data = dir.into();
        }
    }
    paths
}

/// Opens a1pa's window, as its icon does, where its program sits beside this one (never on a
/// throwaway folder, where a test runs this program alone). Whether it started.
pub fn open() -> bool {
    if std::env::var_os("A1PA_DATA").is_some_and(|d| !d.is_empty()) {
        return false;
    }
    window_program().is_some_and(|window| {
        std::process::Command::new(window)
            .env_remove(crate::command_line::CONVERSATION)
            .env_remove("A1PA_CLI")
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .is_ok()
    })
}

/// Starts the command line's host for the data folder `data`: a1pa's background mode where it can
/// show its sign, else this program with no screen. Whether it started.
pub fn start(data: &Path) -> bool {
    use std::process::Stdio;
    let Ok(exe) = std::env::current_exe() else {
        return false;
    };
    // Its folder is its working directory: there before the first a1pa ever ran.
    if let Err(e) = std::fs::create_dir_all(data) {
        tracing::warn!("the command line could not make the data folder: {e}");
        return false;
    }
    let (program, arg) = match window_program() {
        Some(window) => (window, BACKGROUND),
        None => (exe, ARG),
    };
    let mut cmd = std::process::Command::new(program);
    cmd.arg(arg)
        .arg("--data")
        .arg(data)
        // Not the folder the command was typed in: the host would hold it while it runs.
        .current_dir(data)
        // Not an agent's: the host is no conversation's, nor are the programs it starts.
        .env_remove(crate::command_line::CONVERSATION)
        .env_remove("A1PA_CLI")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    for name in NOT_FOR_THE_HOST {
        cmd.env_remove(name);
    }
    if std::env::var_os("A1PA_DATA").is_none_or(|d| d.is_empty()) {
        cmd.env_remove("A1PA_SCENARIO");
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        own_handles();
        // CREATE_NO_WINDOW and CREATE_NEW_PROCESS_GROUP: no console, and a Ctrl+C in the
        // command's console never reaches it. CREATE_BREAKAWAY_FROM_JOB: out of a job the
        // command runs in (an editor's terminal), whose end would take it along; a job that
        // lets nothing out refuses it, and it starts in the job then.
        const QUIET: u32 = 0x0800_0000 | 0x0000_0200;
        cmd.creation_flags(QUIET | 0x0100_0000);
        if let Ok(_child) = cmd.spawn() {
            return true;
        }
        cmd.creation_flags(QUIET);
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        unsafe extern "C" {
            fn setsid() -> i32;
        }
        // SAFETY: setsid is async-signal-safe and touches nothing of this process's memory; it
        // runs in the child between fork and exec, where the child is never a group leader (it
        // shares its parent's group), so it only fails if called twice, and then changes
        // nothing.
        unsafe {
            // A session of its own: the terminal's Ctrl+C, its hang-up and a kill of the
            // command's group never reach it.
            cmd.pre_exec(|| {
                setsid();
                Ok(())
            });
        }
    }
    match cmd.spawn() {
        Ok(_child) => true,
        Err(e) => {
            tracing::warn!("the command line could not start a host: {e}");
            false
        }
    }
}

/// The command's standard handles kept from the host it starts: the system hands a child every
/// inheritable handle of its parent, so the pipe a shell reads the command's answer from (an
/// agent's, `$(…)`) would stay open in the host, and the shell would wait for the host to end.
/// The command ends right after: nothing else of it starts a child.
#[cfg(windows)]
pub(crate) fn own_handles() {
    use std::os::windows::io::AsRawHandle;
    unsafe extern "system" {
        fn SetHandleInformation(handle: *mut std::ffi::c_void, mask: u32, flags: u32) -> i32;
    }
    const HANDLE_FLAG_INHERIT: u32 = 1;
    let handles = [
        std::io::stdin().as_raw_handle(),
        std::io::stdout().as_raw_handle(),
        std::io::stderr().as_raw_handle(),
    ];
    for raw in handles.into_iter().filter(|h| !h.is_null()) {
        // SAFETY: a flag change on a standard handle this process holds open for its whole life
        // (never closed); nothing else reads the flag.
        unsafe { SetHandleInformation(raw, HANDLE_FLAG_INHERIT, 0) };
    }
}

/// Hosts the engine until nothing keeps it working: what this process returns.
pub fn main() -> i32 {
    let paths = paths();
    // Copied: the front end keeps its folder, the options their paths.
    let data = paths.data.clone();
    crate::logs::install(&data, false);
    // The interface's language, as the command that started it says it (`A1PA_LANG`), else as
    // the settings say it: what the engine writes in words.
    let lang = match std::env::var("A1PA_LANG").ok().filter(|t| !t.is_empty()) {
        Some(tag) => crate::lang::from_tag(&tag),
        None => crate::lang::resolve(crate::config::Config::load(&paths.config).language),
    };
    crate::lang::set(lang);
    // The demo connector answers only on a demo scenario in a throwaway folder of its own
    // (`A1PA_DATA`), as in the terminal: never on the user's own data.
    let set = |name: &str| std::env::var_os(name).is_some_and(|s| !s.is_empty());
    let demo = set("A1PA_SCENARIO") && set("A1PA_DATA");
    let options = move || Options {
        // Copied: each engine started from these options keeps its own.
        paths: paths.clone(),
        factory: connect::factory(demo),
        pricer: connect::pricer(),
    };
    let front = Front::start(&data, options, |_| {});
    let mut busy = Instant::now();
    let mut checked = false;
    loop {
        std::thread::sleep(LOOK);
        // Another app has the work: this host quits, whatever its turns do.
        if crate::moving::moved(&data).is_some() {
            break;
        }
        let bench = !matches!(crate::bench::has_windows(), Ok(false));
        let keeps = match front.engine() {
            // Another front end runs the engine (a window took it over, or ran it already): it
            // is not needed.
            None if !bench => break,
            None => true,
            Some(engine) => {
                // What every host does once it holds the folder: the accounts' windows and
                // their links, the keys' models, Git Bash, the scratch folders left behind.
                if !std::mem::replace(&mut checked, true) {
                    engine.read_plans(connect::plan_reader());
                    engine.read_models(crate::key_models::reader());
                    engine.spend_resets(connect::reset_spender());
                    engine.make_images(connect::image_maker());
                    engine.erase_sessions(connect::session_eraser());
                    engine.check_accounts();
                    engine.keep_git_bash();
                    engine.tidy_scratch();
                }
                bench || keeps(engine.background())
            }
        };
        if keeps {
            busy = Instant::now();
        } else if busy.elapsed() >= GRACE {
            break;
        }
    }
    // Its clients take its place, its turns stop where they are and its files are written.
    front.quit();
    0
}

/// Whether what works keeps the command line's host: a turn, what waits to ask again on its
/// own, a coding agent's work in the background, a service, a request for the user's answer
/// while a command waits on its conversation. Not a paired phone, nor a wake-up or a task days
/// away: no one sees this process, the next a1pa takes them.
pub(crate) fn keeps(bg: crate::background::Background) -> bool {
    bg.working + bg.waiting + bg.jobs + bg.services + bg.awaited > 0
}
