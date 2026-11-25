//! The helper passes inherited standard handles straight to the CLI, without copying a byte.
//! Stable Rust has no STARTUPINFO.lpDesktop setter; this tiny process sets it once, then waits.

use std::ffi::{OsStr, c_void};
use std::io;
use std::os::windows::ffi::OsStrExt;

use super::{Handle, wide};

#[repr(C)]
#[derive(Default)]
struct Startup {
    size: u32,
    reserved: *mut u16,
    desktop: *mut u16,
    title: *mut u16,
    x: u32,
    y: u32,
    width: u32,
    height: u32,
    chars_x: u32,
    chars_y: u32,
    fill: u32,
    flags: u32,
    show: u16,
    reserved_len: u16,
    reserved_bytes: *mut u8,
    stdin: Handle,
    stdout: Handle,
    stderr: Handle,
}

#[repr(C)]
#[derive(Default)]
struct Process {
    process: Handle,
    thread: Handle,
    pid: u32,
    tid: u32,
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn CreateProcessW(
        app: *const u16,
        line: *mut u16,
        process_attributes: *const c_void,
        thread_attributes: *const c_void,
        inherit: i32,
        flags: u32,
        env: *const c_void,
        cwd: *const u16,
        startup: *const Startup,
        process: *mut Process,
    ) -> i32;
    fn GetStdHandle(which: u32) -> Handle;
    fn WaitForSingleObject(handle: Handle, ms: u32) -> u32;
    fn GetExitCodeProcess(process: Handle, code: *mut u32) -> i32;
    fn ResumeThread(thread: Handle) -> u32;
    fn TerminateProcess(process: Handle, code: u32) -> i32;
    fn CloseHandle(handle: Handle) -> i32;
}

/// `CREATE_NO_WINDOW | CREATE_SUSPENDED`: the second stage starts once it is tied to this one.
const NO_WINDOW_SUSPENDED: u32 = 0x0800_0000 | 0x0000_0004;

/// Quotes by the Windows C runtime's documented backslash rule, including empty arguments and
/// trailing slashes. The CLI's arguments are never interpreted by a shell.
fn quote(line: &mut Vec<u16>, word: &OsStr) {
    line.push(b'"' as u16);
    let mut slashes = 0;
    for c in word.encode_wide() {
        if c == b'\\' as u16 {
            slashes += 1;
            continue;
        }
        if c == b'"' as u16 {
            line.extend(std::iter::repeat_n(b'\\' as u16, slashes * 2 + 1));
        } else {
            line.extend(std::iter::repeat_n(b'\\' as u16, slashes));
        }
        slashes = 0;
        line.push(c);
    }
    line.extend(std::iter::repeat_n(b'\\' as u16, slashes * 2));
    line.push(b'"' as u16);
}

pub(in crate::bench) fn launch() -> i32 {
    match run() {
        Ok(code) => code,
        Err(error) => {
            eprintln!("a1pa application bench: {error}");
            1
        }
    }
}

/// The second stage: runs the program, tied to this stage, and gives its exit code. The program
/// dies with this stage, as the stage dies with the first (`tie`): a1pa ending its child alone
/// ends the program, never only its launchers. Only the program itself is tied: a script's
/// interpreter, not what the script starts, and nothing the program starts. Untied, it runs as
/// before: the standard handles are the program's, so a failure here has nowhere to be told.
pub(crate) fn tied(mut command: std::process::Command) -> io::Result<i32> {
    use std::os::windows::io::AsRawHandle;
    use std::os::windows::process::CommandExt;
    command.creation_flags(0x0800_0000);
    let mut child = command.spawn()?;
    let _ = crate::platform::tie(child.as_raw_handle());
    Ok(child.wait()?.code().unwrap_or(1))
}

fn run() -> io::Result<i32> {
    let mut args = std::env::args_os().skip(2);
    let desktop = args
        .next()
        .ok_or_else(|| io::Error::other("Missing bench desktop."))?;
    let program = args
        .next()
        .ok_or_else(|| io::Error::other("Missing program."))?;
    if desktop == "--run" {
        // This stage was itself created on the private desktop. Rust now keeps its complete
        // launch semantics, including .cmd/.bat quoting, and its child inherits that desktop.
        let mut command = std::process::Command::new(program);
        command.args(args);
        return tied(command);
    }
    // The helper only opens desktops that a1pa names. A caller cannot use it to switch input.
    if !desktop.to_string_lossy().starts_with("a1pa-bench-") {
        return Err(io::Error::other("Invalid bench desktop name."));
    }
    // Owned buffers: CreateProcessW may modify its command line and borrows the other strings.
    let mut desktop = wide(&desktop);
    let executable = std::env::current_exe()?;
    let app = wide(executable.as_os_str());
    let mut line = Vec::new();
    quote(&mut line, executable.as_os_str());
    for argument in [
        OsStr::new(crate::bench::ARG),
        OsStr::new("--run"),
        program.as_os_str(),
    ] {
        line.push(b' ' as u16);
        quote(&mut line, argument);
    }
    for arg in args {
        line.push(b' ' as u16);
        quote(&mut line, &arg);
    }
    line.push(0);
    if line[..line.len() - 1].contains(&0) {
        return Err(io::Error::other("A program argument contains NUL."));
    }
    // SAFETY: standard handles belong to this helper. It neither reads nor closes them while
    // the child runs, and CreateProcessW duplicates the inherited pipe ends into the child.
    let mut startup = unsafe {
        Startup {
            stdin: GetStdHandle((-10i32) as u32),
            stdout: GetStdHandle((-11i32) as u32),
            stderr: GetStdHandle((-12i32) as u32),
            ..Startup::default()
        }
    };
    startup.size = std::mem::size_of::<Startup>() as u32;
    startup.desktop = desktop.as_mut_ptr();
    startup.flags = 0x100; // STARTF_USESTDHANDLES.
    let mut process = Process::default();
    // SAFETY: NUL-terminated app/desktop, mutable line, inherited environment and working
    // directory, writable output structures. No desktop handle is inherited.
    if unsafe {
        CreateProcessW(
            app.as_ptr(),
            line.as_mut_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            1,
            NO_WINDOW_SUSPENDED,
            std::ptr::null(),
            std::ptr::null(),
            &startup,
            &mut process,
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    // Tied while still suspended, before it starts anything: the second stage, and with it the
    // program, dies with this one, however a1pa ends it (`tie`). Untied, it runs as before.
    let _ = crate::platform::tie(process.process);
    // SAFETY: both handles were returned by CreateProcessW and are closed only below. A stage
    // that cannot start is ended rather than left suspended.
    if unsafe { ResumeThread(process.thread) } == u32::MAX {
        let e = io::Error::last_os_error();
        unsafe {
            TerminateProcess(process.process, 1);
            CloseHandle(process.thread);
            CloseHandle(process.process);
        }
        return Err(e);
    }
    // SAFETY: both handles were returned by CreateProcessW. Waiting keeps the helper and its
    // existing process guard alive for the call. The child shares no helper memory.
    unsafe {
        CloseHandle(process.thread);
        let waited = WaitForSingleObject(process.process, u32::MAX);
        let mut code = 1;
        let ok = GetExitCodeProcess(process.process, &mut code);
        let error = if waited == 0 && ok != 0 {
            None
        } else {
            Some(io::Error::last_os_error())
        };
        CloseHandle(process.process);
        error.map_or(Ok(code as i32), Err)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_arguments_preserve_quotes_and_trailing_backslashes() {
        let mut line = Vec::new();
        quote(&mut line, OsStr::new("a b\\\"c\\"));
        assert_eq!(String::from_utf16(&line).unwrap(), "\"a b\\\\\\\"c\\\\\"");
        line.clear();
        quote(&mut line, OsStr::new(""));
        assert_eq!(line, [34, 34]);
    }
}
