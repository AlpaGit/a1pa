//! What shows a window outlives a stop and the app's end (Windows): a fake CLI starts a program
//! that shows a window and one that has none, side by side, as an agent's command opens a
//! browser beside a server. The window is one no user sees: a tool window of one pixel, far off
//! the screen, that never takes the focus.

use std::ffi::c_void;
use std::process::Stdio;
use std::time::Duration;

use tokio::io::{AsyncBufReadExt, BufReader};

use super::*;
use crate::platform;

/// Set in a process that plays a program showing a window (`play_roles`).
const WINDOW: &str = "A1PA_GUARD_WINDOW";
/// Set in a process that plays a program with no window.
const QUIET: &str = "A1PA_GUARD_QUIET";
/// Set in a process that plays the app (`what_shows_a_window_outlives_the_app`).
const APP: &str = "A1PA_GUARD_APP";
/// Set in a process that plays the app's watchdog: the file it writes its id to first.
const WATCHER: &str = "A1PA_GUARD_WATCHER";
/// Set in a process that plays a launcher of a1pa's: it starts a CLI and ties it to itself.
const LAUNCHER: &str = "A1PA_GUARD_LAUNCHER";
/// Set in a process that plays the CLI a launcher started: it starts a program with no window.
const CLI: &str = "A1PA_GUARD_CLI";
/// What each program says once it runs, then its id.
const WINDOW_PID: &str = "a1pa-window-pid ";
const QUIET_PID: &str = "a1pa-quiet-pid ";
const CLI_PID: &str = "a1pa-cli-pid ";

type Handle = *mut c_void;

#[link(name = "kernel32")]
unsafe extern "system" {
    fn OpenProcess(access: u32, inherit: i32, pid: u32) -> Handle;
    fn WaitForSingleObject(handle: Handle, ms: u32) -> u32;
    fn TerminateProcess(process: Handle, code: u32) -> i32;
    fn GetExitCodeProcess(process: Handle, code: *mut u32) -> i32;
    fn CloseHandle(handle: Handle) -> i32;
    fn GetModuleHandleW(name: *const u16) -> Handle;
    fn FreeConsole() -> i32;
}

#[link(name = "user32")]
unsafe extern "system" {
    fn RegisterClassW(class: *const WindowClass) -> u16;
    fn CreateWindowExW(
        ex_style: u32,
        class: *const u16,
        name: *const u16,
        style: u32,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        parent: Handle,
        menu: Handle,
        instance: Handle,
        param: *mut c_void,
    ) -> Handle;
    fn DefWindowProcW(window: Handle, message: u32, w: usize, l: isize) -> isize;
    fn PeekMessageW(msg: *mut c_void, window: Handle, min: u32, max: u32, remove: u32) -> i32;
    fn DispatchMessageW(msg: *const Msg) -> isize;
    fn ShowWindow(window: Handle, how: i32) -> i32;
}

/// `WNDCLASSW`.
#[repr(C)]
struct WindowClass {
    style: u32,
    proc: unsafe extern "system" fn(Handle, u32, usize, isize) -> isize,
    class_extra: i32,
    window_extra: i32,
    instance: Handle,
    icon: Handle,
    cursor: Handle,
    background: Handle,
    menu: *const u16,
    name: *const u16,
}

/// `MSG`.
#[repr(C)]
struct Msg {
    window: Handle,
    message: u32,
    w: usize,
    l: isize,
    time: u32,
    point: [i32; 2],
    private: u32,
}

/// A process the test watches, opened as soon as its id is read (the id stays its own).
struct Program(Handle);

impl Program {
    fn open(pid: u32) -> Program {
        // `SYNCHRONIZE | PROCESS_TERMINATE | PROCESS_QUERY_LIMITED_INFORMATION`.
        // SAFETY: a plain call; checked below.
        let handle = unsafe { OpenProcess(0x0010_0000 | 0x0001 | 0x1000, 0, pid) };
        assert!(!handle.is_null(), "process {pid} opens");
        Program(handle)
    }

    fn ended_within(&self, ms: u32) -> bool {
        // SAFETY: the handle is live until drop.
        unsafe { WaitForSingleObject(self.0, ms) == 0 }
    }

    /// Its exit code, once it has ended.
    fn exit_code(&self) -> Option<u32> {
        let mut code = 0;
        // SAFETY: the handle is live until drop, opened with PROCESS_QUERY_LIMITED_INFORMATION;
        // `code` is ours to write.
        (unsafe { GetExitCodeProcess(self.0, &mut code) } != 0).then_some(code)
    }
}

impl Drop for Program {
    fn drop(&mut self) {
        // SAFETY: the handle is live and closed only here; ending it first leaves nothing behind
        // the test (a process already ended only fails the call).
        unsafe {
            TerminateProcess(self.0, 1);
            CloseHandle(self.0);
        }
    }
}

/// In a process started to play one (the variables above), plays it and exits: a program that
/// shows a window or one that has none, for 30 s; the app's watchdog. Otherwise it returns.
fn play_roles() {
    if let Some(file) = std::env::var_os(WATCHER) {
        // Written beside, then moved in place: the test never reads half an id.
        let file = std::path::PathBuf::from(file);
        let part = file.with_extension("part");
        if std::fs::write(&part, std::process::id().to_string()).is_ok()
            && std::fs::rename(&part, &file).is_err()
        {
            let _ = std::fs::remove_file(&part);
        }
        std::process::exit(watchdog());
    }
    if std::env::var_os(QUIET).is_some() {
        println!("{QUIET_PID}{}", std::process::id());
        std::thread::sleep(Duration::from_secs(30));
        std::process::exit(0);
    }
    if std::env::var_os(LAUNCHER).is_some() {
        // The bench's own second stage, as it runs a CLI.
        std::process::exit(crate::bench::tied(role(CLI, LAUNCHER)).unwrap());
    }
    if std::env::var_os(CLI).is_some() {
        let _quiet = role(QUIET, CLI).spawn().unwrap();
        println!("{CLI_PID}{}", std::process::id());
        std::thread::sleep(Duration::from_secs(30));
        std::process::exit(0);
    }
    if std::env::var_os(WINDOW).is_none() {
        return;
    }
    // Off the shared console, as a program with a window is (its output stays the pipe).
    // SAFETY: plain calls; the window class lives for the whole process.
    unsafe {
        FreeConsole();
        let name: Vec<u16> = "a1pa-test-window\0".encode_utf16().collect();
        let instance = GetModuleHandleW(std::ptr::null());
        let class = WindowClass {
            style: 0,
            proc: DefWindowProcW,
            class_extra: 0,
            window_extra: 0,
            instance,
            icon: std::ptr::null_mut(),
            cursor: std::ptr::null_mut(),
            background: std::ptr::null_mut(),
            menu: std::ptr::null(),
            name: name.as_ptr(),
        };
        RegisterClassW(&class);
        // `WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE`, `WS_POPUP`, then shown without activation
        // (`SW_SHOWNOACTIVATE`): visible to the system, to no one else (no taskbar button, never
        // active, one pixel far off the screen).
        let window = CreateWindowExW(
            0x0000_0080 | 0x0800_0000,
            name.as_ptr(),
            name.as_ptr(),
            0x8000_0000,
            -32000,
            -32000,
            1,
            1,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            instance,
            std::ptr::null_mut(),
        );
        assert!(!window.is_null(), "the window opens");
        ShowWindow(window, 4);
        println!("{WINDOW_PID}{}", std::process::id());
        // Its messages answered, as a live program's are, for 30 s.
        let mut msg: Msg = std::mem::zeroed();
        for _ in 0..1500 {
            while PeekMessageW((&mut msg as *mut Msg).cast(), std::ptr::null_mut(), 0, 0, 1) != 0 {
                DispatchMessageW(&msg);
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }
    std::process::exit(0);
}

/// This process's test again, to play `set` in place of `unset`, its output on this one's.
fn role(set: &str, unset: &str) -> std::process::Command {
    let mut cmd = std::process::Command::new(std::env::current_exe().unwrap());
    cmd.args(std::env::args_os().skip(1))
        .env(set, "1")
        .env_remove(unset);
    cmd
}

/// A fake CLI that starts, side by side, a program that shows a window (in the background) and
/// one that has none (that it waits for), both played by the test `test` of this binary.
fn beside_a_window(test: &str) -> tokio::process::Command {
    let exe = std::env::current_exe().unwrap();
    let run = format!(
        "\"{}\" --exact {test} --nocapture --test-threads=1",
        exe.display()
    );
    let mut cmd = platform::command(std::path::Path::new("cmd.exe"));
    // As typed: cmd reads its own quoting (the outer quotes go, the rest stays).
    cmd.raw_arg(format!(
        "/S /C \"set {WINDOW}=1& start /B \"\" {run} & set {WINDOW}=& set {QUIET}=1& {run}\""
    ));
    cmd
}

/// A file of the test's and the one written beside it, removed when this goes.
struct Gone(std::path::PathBuf);

impl Drop for Gone {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
        let _ = std::fs::remove_file(self.0.with_extension("part"));
    }
}

/// Reads `out` until both programs have said their ids, and opens them.
async fn both(out: &mut BufReader<impl tokio::io::AsyncRead + Unpin>) -> (Program, Program) {
    two(out, WINDOW_PID, QUIET_PID).await
}

/// Reads `out` until the programs that say `first` and `second` have said their ids, and opens
/// them, in that order.
async fn two(
    out: &mut BufReader<impl tokio::io::AsyncRead + Unpin>,
    first: &str,
    second: &str,
) -> (Program, Program) {
    let (mut a, mut b) = (None, None);
    let mut line = String::new();
    // For all the lines together: only reached if something is broken.
    let until = tokio::time::Instant::now() + Duration::from_secs(20);
    while a.is_none() || b.is_none() {
        line.clear();
        let read = tokio::time::timeout_at(until, out.read_line(&mut line))
            .await
            .unwrap_or_else(|_| panic!("the programs say {first} and {second}"))
            .unwrap();
        assert!(read > 0, "the tree ended before its programs ran");
        // Anywhere in the line: the test harness's own words may come before it.
        let id = |head: &str| line.split(head).nth(1)?.trim().parse::<u32>().ok();
        if let Some(pid) = id(first) {
            a = Some(Program::open(pid));
        }
        if let Some(pid) = id(second) {
            b = Some(Program::open(pid));
        }
    }
    (a.unwrap(), b.unwrap())
}

/// A stop ends what the CLI started but a program that shows a window.
#[tokio::test]
async fn a_stop_leaves_what_shows_a_window() {
    play_roles();
    let mut child = beside_a_window("platform::guard::windows::a_stop_leaves_what_shows_a_window")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    guard(&child);
    let mut out = BufReader::new(child.stdout.take().unwrap());
    let (window, quiet) = both(&mut out).await;
    platform::stop(&mut child).await;
    assert!(quiet.ended_within(10_000), "what has no window ends");
    assert!(!window.ended_within(0), "what shows a window stays");
}

/// The app ends as a crash ends it: its watchdog ends what has no window, and what shows one
/// outlives it.
#[tokio::test]
async fn what_shows_a_window_outlives_the_app() {
    const TEST: &str = "platform::guard::windows::what_shows_a_window_outlives_the_app";
    play_roles();
    if let Some(file) = std::env::var_os(APP) {
        // The app: it serves the watchdog, as a1pa's binary does, played by this test.
        let _ = WATCHDOG.set(Box::new(move || {
            let mut cmd = std::process::Command::new(std::env::current_exe().ok()?);
            cmd.args(["--exact", TEST, "--nocapture", "--test-threads=1"])
                .env(WATCHER, &file)
                .env_remove(APP);
            Some(cmd)
        }));
        let child = beside_a_window(TEST)
            .env_remove(APP)
            .stdout(Stdio::inherit())
            .spawn()
            .unwrap();
        guard(&child);
        std::future::pending::<()>().await;
    }
    // Where the watchdog writes its id, so that the test sees it end; gone with the test,
    // whichever way it ends.
    let file = tempfile::named("watchdog").unwrap();
    let _gone = Gone(file.clone());
    let exe = std::env::current_exe().unwrap();
    let mut app = tokio::process::Command::new(exe)
        .args(["--exact", TEST, "--nocapture", "--test-threads=1"])
        .env(APP, &file)
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    let mut out = BufReader::new(app.stdout.take().unwrap());
    let (window, quiet) = both(&mut out).await;
    // The watchdog started with the first process in the job, before the programs said they ran;
    // its id may come a moment after theirs (its process starts as theirs do).
    let start = std::time::Instant::now();
    let pid = loop {
        if let Some(pid) = std::fs::read_to_string(&file)
            .ok()
            .and_then(|s| s.parse().ok())
        {
            break pid;
        }
        assert!(
            start.elapsed() < Duration::from_secs(20),
            "the watchdog says its id"
        );
        tokio::time::sleep(Duration::from_millis(5)).await;
    };
    let watcher = Program::open(pid);
    // As a crash: no chance to clean anything up.
    app.start_kill().unwrap();
    let _ = app.wait().await;
    assert!(
        quiet.ended_within(10_000),
        "what has no window dies with the app"
    );
    // The watchdog done: a job that kept its kill would have ended the window as it exited.
    assert!(watcher.ended_within(10_000), "the watchdog finishes");
    assert_eq!(
        watcher.exit_code(),
        Some(0),
        "the watchdog lifts the job's kill (1: handed nothing, 2: more than windows left in the \
         job, 3: the kill not lifted)"
    );
    assert!(
        !window.ended_within(0),
        "what shows a window outlives the app"
    );
}

/// A CLI a launcher of a1pa's tied to itself ends when a1pa ends that launcher alone, as it lets
/// a held CLI go once its work is done; what the CLI started outlives it.
#[tokio::test]
async fn a_cli_ends_with_the_launcher_that_tied_it() {
    const TEST: &str = "platform::guard::windows::a_cli_ends_with_the_launcher_that_tied_it";
    play_roles();
    let exe = std::env::current_exe().unwrap();
    let mut launcher = platform::command(&exe)
        .args(["--exact", TEST, "--nocapture", "--test-threads=1"])
        .env(LAUNCHER, "1")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    guard(&launcher);
    let mut out = BufReader::new(launcher.stdout.take().unwrap());
    let (cli, quiet) = two(&mut out, CLI_PID, QUIET_PID).await;
    // Itself alone, as a held CLI is let go.
    launcher.start_kill().unwrap();
    let _ = launcher.wait().await;
    assert!(cli.ended_within(10_000), "the CLI ends with its launcher");
    assert!(!quiet.ended_within(0), "what the CLI started stays");
}

/// A background command that opened a window and ended: the window goes on, still known as the
/// command's conversation's, until it closes; what had no window went with the command.
#[test]
fn a_window_a_background_command_left_is_its_conversations_until_it_closes() {
    play_roles();
    let test = "platform::guard::windows::a_window_a_background_command_left_is_its_conversations_until_it_closes";
    let exe = std::env::current_exe().unwrap();
    let run = format!(
        "\"{}\" --exact {test} --nocapture --test-threads=1",
        exe.display()
    );
    let mut cmd = std::process::Command::new("cmd.exe");
    std::os::windows::process::CommandExt::raw_arg(
        &mut cmd,
        format!("/S /C \"set {WINDOW}=1& start /B \"\" {run} & set /P x=\""),
    );
    cmd.stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let name = format!("a1pa-test-window-{}", std::process::id());
    let mut hold = Hold::start(&mut cmd, &name, std::path::Path::new("")).unwrap();
    let mut out = std::io::BufReader::new(hold.child().stdout.take().unwrap());
    let mut line = String::new();
    let pid: u32 = loop {
        line.clear();
        assert!(std::io::BufRead::read_line(&mut out, &mut line).unwrap() > 0);
        if let Some(pid) = line.split(WINDOW_PID).nth(1) {
            break pid.trim().parse().unwrap();
        }
    };
    let window = Program::open(pid);
    // Its shell reads a line, then ends.
    hold.wait().unwrap();
    let done = hold.finish();
    assert!(done.windows, "{:?}", done.left);
    assert!(!window.ended_within(0));
    bench_held("a", &name);
    let of = |owner: &str| bench_processes(owner).unwrap().contains(pid);
    assert!(of("a") && !of("b"));
    drop(window);
    hold.windows_closed();
    assert!(!of("a"));
    bench_let_go(&name);
}
