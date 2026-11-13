use std::process::Stdio;
use std::time::Duration;

use tokio::io::{AsyncBufReadExt, AsyncReadExt, BufReader};

use super::*;
use crate::platform;

/// Set in the process this test starts to play an app holding a CLI's tree.
const HELPER: &str = "A1PA_GUARD_HELPER";
/// What the program at the bottom of a CLI's tree says once it runs.
pub(in crate::platform) const UP: &str = "a1pa-program-up";
/// What the shell says before it leaves, then the program's id (Windows).
#[cfg(windows)]
pub(in crate::platform) const PID: &str = "a1pa-program-pid ";

/// A CLI's tree whose program, at the bottom, says it runs; the program keeps the inherited
/// output open for 30 s, and so does the CLI unless it `ends` once its program runs. The
/// program is out of reach of the old ways: on Windows its middle plays Git Bash running a
/// command (`play_shell`, started from the test `test` of this binary); elsewhere it runs in
/// a session of its own, as Claude Code starts a command's shell.
pub(in crate::platform) fn tree(test: &str) -> tokio::process::Command {
    tree_ending(test, false)
}

pub(in crate::platform) fn tree_ending(test: &str, ends: bool) -> tokio::process::Command {
    #[cfg(windows)]
    {
        let exe = std::env::current_exe().unwrap();
        let mut cmd = platform::command(std::path::Path::new("cmd.exe"));
        // As typed: cmd reads its own quoting (the outer quotes go, the rest stays).
        let then = if ends {
            ""
        } else {
            " & ping -n 30 127.0.0.1 >NUL"
        };
        cmd.raw_arg(format!(
            "/S /C \"\"{}\" --exact {test} --nocapture --test-threads=1{then}\"",
            exe.display()
        ))
        .env(SHELL, "1");
        cmd
    }
    #[cfg(not(windows))]
    {
        // The program in a session of its own, as Claude Code starts a command's shell.
        let _ = test;
        let mut cmd = platform::command(std::path::Path::new("/bin/sh"));
        let then = if ends { "true" } else { "sleep 30" };
        cmd.args([
            "-c",
            &format!(
                "perl -MPOSIX -e 'POSIX::setsid(); exec @ARGV' sh -c 'echo {UP}; sleep 30' & {then}"
            ),
        ]);
        cmd
    }
}

/// Set in a process that plays Git Bash running a command (`play_shell`).
#[cfg(windows)]
const SHELL: &str = "A1PA_GUARD_SHELL";

/// In a process started as Git Bash (`SHELL` set), plays it running a command, then exits:
/// MSYS2 starts the program with `CREATE_BREAKAWAY_FROM_JOB` whenever its job allows
/// breakaway, and its `exec` leaves the program with no live parent (the forked shell exits
/// at once). Elsewhere it returns.
#[cfg(windows)]
pub(in crate::platform) fn play_shell() {
    use std::os::windows::process::CommandExt;
    if std::env::var_os(SHELL).is_none() {
        return;
    }
    const BREAKAWAY: u32 = 0x0100_0000;
    const NO_WINDOW: u32 = 0x0800_0000;
    let flags = if job_allows_breakaway() { BREAKAWAY } else { 0 };
    let mut program = std::process::Command::new("cmd.exe");
    program
        .raw_arg(format!("/C \"echo {UP} & ping -n 30 127.0.0.1 >NUL\""))
        .creation_flags(NO_WINDOW | flags)
        .env_remove(SHELL)
        .env_remove(HELPER)
        .stdin(Stdio::null());
    if let Ok(program) = program.spawn() {
        println!("{PID}{}", program.id());
    }
    std::process::exit(0);
}

/// Whether this process's job lets a child break away, as MSYS2 asks it.
#[cfg(windows)]
fn job_allows_breakaway() -> bool {
    use std::ffi::c_void;
    /// `JOBOBJECT_BASIC_LIMIT_INFORMATION`.
    #[repr(C)]
    #[derive(Default)]
    struct Basic {
        user_time: i64,
        job_user_time: i64,
        flags: u32,
        min_set: usize,
        max_set: usize,
        active: u32,
        affinity: usize,
        priority: u32,
        scheduling: u32,
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn QueryInformationJobObject(
            job: *mut c_void,
            class: i32,
            info: *mut c_void,
            len: u32,
            returned: *mut u32,
        ) -> i32;
    }
    let mut basic = Basic::default();
    // SAFETY: no job named: the calling process's own (its innermost); `basic` has the
    // layout of JOBOBJECT_BASIC_LIMIT_INFORMATION and outlives the call. Not in a job: fails.
    let ok = unsafe {
        QueryInformationJobObject(
            std::ptr::null_mut(),
            2,
            &mut basic as *mut Basic as *mut c_void,
            size_of::<Basic>() as u32,
            std::ptr::null_mut(),
        )
    };
    // `JOB_OBJECT_LIMIT_BREAKAWAY_OK | JOB_OBJECT_LIMIT_SILENT_BREAKAWAY_OK`.
    ok != 0 && basic.flags & (0x0800 | 0x1000) != 0
}

/// Reads `out` until its program says it runs.
pub(in crate::platform) async fn wait_up(out: &mut BufReader<tokio::process::ChildStdout>) {
    let mut line = String::new();
    loop {
        line.clear();
        // The bound is only reached if something is broken.
        let read = tokio::time::timeout(Duration::from_secs(20), out.read_line(&mut line))
            .await
            .expect("the program says it runs")
            .unwrap();
        assert!(read > 0, "the tree ended before its program ran");
        if line.contains(UP) {
            return;
        }
    }
}

/// A stop ends everything a CLI started, even what neither a walk of its process tree nor a
/// kill of its group reaches: on Windows a program Git Bash left with no live parent,
/// elsewhere a command's shell in a session of its own.
#[tokio::test]
async fn a_stop_ends_everything_its_cli_started() {
    #[cfg(windows)]
    play_shell();
    let mut child = tree("platform::guard::tests::a_stop_ends_everything_its_cli_started")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    guard(&child);
    let mut out = BufReader::new(child.stdout.take().unwrap());
    wait_up(&mut out).await;
    platform::stop(&mut child).await;
    let mut rest = Vec::new();
    assert!(
        tokio::time::timeout(Duration::from_secs(10), out.read_to_end(&mut rest))
            .await
            .is_ok(),
        "a program of the stopped CLI still holds its output"
    );
}

#[tokio::test]
async fn a_tree_dies_with_the_app_that_holds_it() {
    #[cfg(windows)]
    play_shell();
    if std::env::var_os(HELPER).is_some() {
        // The app: a tree on its own output, guarded, then it hangs until killed.
        let child = tree("platform::guard::tests::a_tree_dies_with_the_app_that_holds_it")
            .stdout(Stdio::inherit())
            .spawn()
            .unwrap();
        guard(&child);
        println!("guard-helper-ready");
        std::future::pending::<()>().await;
    }
    let exe = std::env::current_exe().unwrap();
    let mut app = tokio::process::Command::new(exe)
        .args([
            "--exact",
            "platform::guard::tests::a_tree_dies_with_the_app_that_holds_it",
            "--nocapture",
            "--test-threads=1",
        ])
        .env(HELPER, "1")
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    let mut lines = BufReader::new(app.stdout.take().unwrap());
    let (mut ready, mut started) = (false, false);
    let mut line = String::new();
    // The bounds are only reached if something is broken.
    while !(ready && started) {
        line.clear();
        let read = tokio::time::timeout(Duration::from_secs(20), lines.read_line(&mut line))
            .await
            .expect("the helper and its tree say when they are ready")
            .unwrap();
        assert!(read > 0, "the helper ended before it was ready");
        ready |= line.contains("guard-helper-ready");
        started |= line.contains(UP);
    }
    // As a crash: no chance to clean anything up.
    app.start_kill().unwrap();
    let _ = app.wait().await;
    let mut rest = Vec::new();
    assert!(
        tokio::time::timeout(Duration::from_secs(10), lines.read_to_end(&mut rest))
            .await
            .is_ok(),
        "a process the dead app started still runs"
    );
}

/// A program a call left running in a session of its own (a dev server Claude Code started) dies
/// with the app though its CLI is gone: the call's end put its group under the guard.
#[cfg(unix)]
#[tokio::test]
async fn what_a_finished_call_left_dies_with_the_app() {
    const LEFT: &str = "A1PA_GUARD_LEFT";
    if std::env::var_os(LEFT).is_some() {
        // The app: a call whose CLI leaves a program in a session of its own, then ends.
        let mut cli = platform::command(std::path::Path::new("/bin/sh"))
            .args([
                "-c",
                &format!(
                    "perl -MPOSIX -e 'POSIX::setsid(); exec @ARGV' sh -c 'echo {UP}; sleep 30' & read x"
                ),
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::inherit())
            .spawn()
            .unwrap();
        guard(&cli);
        let pid = cli.id().unwrap();
        // The bound is only reached if something is broken.
        for _ in 0..500 {
            if !crate::platform::unix_tree::sessions(pid).await.is_empty() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        platform::adopt(&cli).await;
        drop(cli.stdin.take());
        let _ = cli.wait().await;
        println!("left-helper-ready");
        std::future::pending::<()>().await;
    }
    let exe = std::env::current_exe().unwrap();
    let mut app = tokio::process::Command::new(exe)
        .args([
            "--exact",
            "platform::guard::tests::what_a_finished_call_left_dies_with_the_app",
            "--nocapture",
            "--test-threads=1",
        ])
        .env(LEFT, "1")
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    let mut lines = BufReader::new(app.stdout.take().unwrap());
    let (mut ready, mut started) = (false, false);
    let mut line = String::new();
    // The bounds are only reached if something is broken.
    while !(ready && started) {
        line.clear();
        let read = tokio::time::timeout(Duration::from_secs(20), lines.read_line(&mut line))
            .await
            .expect("the helper and its program say when they are ready")
            .unwrap();
        assert!(read > 0, "the helper ended before it was ready");
        ready |= line.contains("left-helper-ready");
        started |= line.contains(UP);
    }
    // As a crash: no chance to clean anything up.
    app.start_kill().unwrap();
    let _ = app.wait().await;
    let mut rest = Vec::new();
    assert!(
        tokio::time::timeout(Duration::from_secs(10), lines.read_to_end(&mut rest))
            .await
            .is_ok(),
        "the program a finished call left outlives the app"
    );
}
