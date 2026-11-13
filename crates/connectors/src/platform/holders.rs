//! What a stopped piece of background work left running (Windows): the processes that still
//! hold its output file. Claude Code stops one by ending its shell's tree, which never reaches
//! what Git Bash started with `exec` (the forked shell that started it has exited, so its parent
//! is gone); each of those still writes to the work's output file, which is how they are found:
//! by the Restart Manager, the system's own answer to "who holds this file".

use std::ffi::c_void;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;

use super::tree::{self, Opened};

/// `ERROR_MORE_DATA`: the list grew between two looks.
const MORE: u32 = 234;
/// `CCH_RM_SESSION_KEY + 1`.
const KEY: usize = 33;

/// `RM_UNIQUE_PROCESS`: a process and when it started.
// Copy: three numbers, read out of the list the system fills.
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Unique {
    pid: u32,
    start_low: u32,
    start_high: u32,
}

/// `RM_PROCESS_INFO`.
// Copy: plain numbers and arrays, for the blank entries the list is made of.
#[repr(C)]
#[derive(Clone, Copy)]
struct Info {
    process: Unique,
    app: [u16; 256],
    service: [u16; 64],
    kind: i32,
    status: u32,
    session: u32,
    restartable: i32,
}

#[link(name = "rstrtmgr")]
unsafe extern "system" {
    fn RmStartSession(session: *mut u32, flags: u32, key: *mut u16) -> u32;
    fn RmRegisterResources(
        session: u32,
        files: u32,
        names: *const *const u16,
        processes: u32,
        list: *const c_void,
        services: u32,
        service_names: *const *const u16,
    ) -> u32;
    fn RmGetList(
        session: u32,
        needed: *mut u32,
        count: *mut u32,
        infos: *mut Info,
        reasons: *mut u32,
    ) -> u32;
    fn RmEndSession(session: u32) -> u32;
}

/// The processes holding `path` open, each with when it started. None found, or a list the
/// system does not give: none.
fn holders(path: &Path) -> Vec<Unique> {
    // The path as the system reads it, ended by a zero: built once per look.
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    let mut key = [0u16; KEY];
    let mut session = 0u32;
    // SAFETY: `session` and `key` are ours, `key` as long as the call asks.
    if unsafe { RmStartSession(&mut session, 0, key.as_mut_ptr()) } != 0 {
        return Vec::new();
    }
    let names = [wide.as_ptr()];
    // SAFETY: the session is live; `names` holds one pointer to a zero-ended path that outlives
    // the call; no processes and no services.
    let registered = unsafe {
        RmRegisterResources(
            session,
            1,
            names.as_ptr(),
            0,
            std::ptr::null(),
            0,
            std::ptr::null(),
        )
    } == 0;
    // A few at most: the processes of one piece of work. Grown when the list says so.
    let mut infos: Vec<Info> = Vec::new();
    // The holders found, a few: the caller's to walk.
    let mut found = Vec::new();
    for _ in 0..3 {
        if !registered {
            break;
        }
        let (mut needed, mut count, mut reasons) = (0u32, infos.len() as u32, 0u32);
        // SAFETY: the session is live; `infos` has room for `count` entries (none at first).
        let got = unsafe {
            RmGetList(
                session,
                &mut needed,
                &mut count,
                infos.as_mut_ptr(),
                &mut reasons,
            )
        };
        if got == MORE {
            let blank = Info {
                process: Unique::default(),
                app: [0; 256],
                service: [0; 64],
                kind: 0,
                status: 0,
                session: 0,
                restartable: 0,
            };
            infos = vec![blank; needed as usize + 2];
            continue;
        }
        if got == 0 {
            found.extend(infos.iter().take(count as usize).map(|i| i.process));
        }
        break;
    }
    // SAFETY: the session is live and ended only here.
    unsafe { RmEndSession(session) };
    found
}

/// Ends what holds `path` open among the processes the guarded process `cli` started, with
/// what they started, but `cli` itself (a stop of its work never ends it). A process outside
/// them (an editor, a `tail` of the user's) is left alone.
pub(super) fn end_left_over(path: &Path, cli: Option<u32>) {
    for held in holders(path) {
        if Some(held.pid) == cli {
            continue;
        }
        let Some(opened) = Opened::open(held.pid) else {
            continue;
        };
        let start = (u64::from(held.start_high) << 32) | u64::from(held.start_low);
        // Another process since, under the same id: not ours.
        if opened.created != start || !super::guard::started_by(cli, opened.handle()) {
            continue;
        }
        // Held open meanwhile: its id stays its own while its tree ends.
        tree::kill(held.pid, true);
        drop(opened);
    }
}

#[cfg(test)]
mod tests {
    use std::ffi::c_void;
    use std::process::Stdio;
    use std::time::Duration;

    use super::*;
    use crate::platform::guard::tests::{PID, play_shell, tree, tree_ending};

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn OpenProcess(access: u32, inherit: i32, pid: u32) -> *mut c_void;
        fn WaitForSingleObject(handle: *mut c_void, ms: u32) -> u32;
        fn CloseHandle(handle: *mut c_void) -> i32;
    }

    /// The program of a tree, held open to see it end (its id stays its own meanwhile).
    struct Program(*mut c_void);

    impl Program {
        /// Waits for the program of a tree whose output goes to `path` to say its id, then holds
        /// it.
        async fn of(path: &Path) -> Program {
            // The bound is only reached if something is broken.
            let said = async {
                loop {
                    let text = std::fs::read_to_string(path).unwrap_or_default();
                    // After the test harness's own words on the line, maybe.
                    let pid = text
                        .lines()
                        .find_map(|l| l.find(PID).map(|k| &l[k + PID.len()..]))
                        .and_then(|p| p.trim().parse::<u32>().ok());
                    if let Some(pid) = pid {
                        return pid;
                    }
                    tokio::time::sleep(Duration::from_millis(10)).await;
                }
            };
            let pid = tokio::time::timeout(Duration::from_secs(20), said)
                .await
                .expect("the program says its id");
            // SAFETY: a plain call: `SYNCHRONIZE`, to wait on it; the program still runs.
            let handle = unsafe { OpenProcess(0x0010_0000, 0, pid) };
            assert!(!handle.is_null(), "the program runs");
            Program(handle)
        }

        /// Whether it ended within `ms`.
        fn ended_within(&self, ms: u32) -> bool {
            // SAFETY: the handle is live until drop.
            unsafe { WaitForSingleObject(self.0, ms) == 0 }
        }
    }

    impl Drop for Program {
        fn drop(&mut self) {
            // SAFETY: opened by `of`, closed only here.
            unsafe { CloseHandle(self.0) };
        }
    }

    /// A temporary file for a tree's output, kept open by this test (a process outside the CLI
    /// that holds it, as an editor would).
    fn output(name: &str) -> (std::path::PathBuf, std::fs::File) {
        let path = tempfile::named(&format!("{name}.output")).unwrap();
        let file = std::fs::File::create(&path).unwrap();
        (path, file)
    }

    /// A call that ends leaves running what its CLI started (a dev server the user asked for):
    /// its job of its own goes with it, and only a stop or the app's end takes what it held.
    #[tokio::test]
    async fn a_call_that_ends_leaves_what_its_cli_started_running() {
        play_shell();
        let (path, file) = output("call-end");
        let test = "platform::holders::tests::a_call_that_ends_leaves_what_its_cli_started_running";
        let mut cli = tree_ending(test, true)
            .stdin(Stdio::null())
            .stdout(file.try_clone().unwrap())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        crate::platform::guard(&cli);
        let program = Program::of(&path).await;
        let _ = cli.wait().await;
        // The next process guarded lets go of the ended CLI's job.
        let next = crate::platform::command(Path::new("cmd.exe"))
            .args(["/C", "exit"])
            .spawn()
            .unwrap();
        crate::platform::guard(&next);
        assert!(!program.ended_within(100), "the program went with the call");
        // As the app's end takes it: nothing left behind for the next tests.
        end_left_over(&path, None);
        assert!(program.ended_within(10_000));
        drop(file);
        let _ = std::fs::remove_file(&path);
    }

    /// A piece of work stopped: what the stop left running (a program with no live parent,
    /// still writing to the work's output file) ends, never a process outside the CLI that holds
    /// the same file (this test).
    #[tokio::test]
    async fn what_a_stop_left_running_ends_and_nothing_else() {
        play_shell();
        let (path, file) = output("left-over");
        let test = "platform::holders::tests::what_a_stop_left_running_ends_and_nothing_else";
        let mut cli = tree(test)
            .stdin(Stdio::null())
            .stdout(file.try_clone().unwrap())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        crate::platform::guard(&cli);
        let pid = cli.id().unwrap();
        let program = Program::of(&path).await;
        end_left_over(&path, Some(pid));
        assert!(
            program.ended_within(10_000),
            "what the stop left still runs"
        );
        crate::platform::stop(&mut cli).await;
        drop(file);
        let _ = std::fs::remove_file(&path);
    }
}
