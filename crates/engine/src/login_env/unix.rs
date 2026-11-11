//! Running the login shell, on macOS and Linux.

use std::ffi::{OsStr, OsString};
use std::io::Read;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::mpsc::RecvTimeoutError;
use std::time::{Duration, Instant};

use super::{ARG, Failed, Printed};

/// What the shell may print at most: past it, only the end is kept (the marks come last).
const MOST: usize = 4 << 20;
/// Once the shell has ended, how long what it left running may hold its output open.
const GRACE: Duration = Duration::from_millis(100);

unsafe extern "C" {
    /// The C library's, which the standard library links on every Unix.
    fn setsid() -> i32;
    fn kill(pid: i32, signal: i32) -> i32;
}

const SIGKILL: i32 = 9;

/// Says the read is over when dropped, however the thread ends (a panic included).
struct Over;

impl Drop for Over {
    fn drop(&mut self) {
        super::done();
    }
}

pub(super) fn load() {
    let started = std::thread::Builder::new()
        // Owned: the thread's name, once.
        .name("a1pa-login-env".into())
        .spawn(|| {
            let _over = Over;
            read_and_set();
        });
    if let Err(e) = started {
        tracing::warn!("login shell: no thread to read it ({e})");
        super::done();
    }
}

fn read_and_set() {
    // The user's shell; without one named, the system's, as a login shell still.
    let shell = std::env::var_os("SHELL")
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| OsString::from("/bin/sh"));
    let exe = match std::env::current_exe() {
        Ok(exe) => exe,
        Err(e) => {
            tracing::warn!("login shell: a1pa's own path is unknown ({e}); nothing read");
            return;
        }
    };
    let began = Instant::now();
    let got = super::capture(&Instant::now, &mut |interactive, limit| {
        run(&shell, &exe, interactive, limit)
    });
    let shown = Path::new(&shell).display();
    match got {
        Ok(vars) => {
            let set = super::changes(vars, |k| std::env::var_os(k));
            tracing::info!(
                "login shell {shown}: {} variables in {} ms",
                set.len(),
                began.elapsed().as_millis()
            );
            // Copied for the git panel: two owners, each keeps its own.
            alpaa_git::set_env(set.clone());
            alpaa_connectors::set_login_env(set);
        }
        Err((first, second)) => {
            // Allocated: the log's line, once.
            let second = second.map_or_else(String::new, |s| format!("; without -i, {s}"));
            tracing::warn!(
                "login shell {shown}: with -i, {first}{second}; a1pa keeps the environment it \
                 was started with"
            );
        }
    }
}

/// One try: the login shell (interactive or not) runs `exe ARG`, at most `limit`; what it
/// printed and its exit code. Read as soon as it holds a whole environment: what its startup
/// files leave running (a daemon holding the output) never makes a good try fail.
fn run(shell: &OsStr, exe: &Path, interactive: bool, limit: Duration) -> Printed {
    // Its bytes, quoted as one word for this shell: a path that is not text stays as it is.
    let mut line = quoted(exe.as_os_str().as_bytes(), is_fish(shell));
    line.push(b' ');
    line.extend_from_slice(ARG.as_bytes());
    let mut cmd = Command::new(shell);
    if interactive {
        cmd.arg("-i");
    }
    cmd.args(["-l", "-c"])
        .arg(OsStr::from_bytes(&line))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    // A session of its own, with no terminal: an interactive shell in a group of its own under
    // a terminal would be stopped as it reached for it (seen: the whole 20 s). Its own group
    // too: a try stopped takes what its startup files started with it, and a1pa's end takes it
    // all (the guard).
    // SAFETY: `setsid` only, between fork and exec, which is async-signal-safe.
    unsafe {
        cmd.pre_exec(|| match setsid() {
            -1 => Err(std::io::Error::last_os_error()),
            _ => Ok(()),
        });
    }
    // Owned: the reason, once.
    let mut child = cmd.spawn().map_err(|e| Failed::Start(e.to_string()))?;
    alpaa_connectors::guard_process(&child);
    let Some(mut out) = child.stdout.take() else {
        stop(child);
        // Owned: the reason, once.
        return Err(Failed::Start("no output".to_string()));
    };
    // Read beside the wait, piece by piece: told once a whole environment came, or at its end.
    let (tx, rx) = std::sync::mpsc::channel();
    let reading = std::thread::Builder::new()
        // Owned: as above, once per try.
        .name("a1pa-login-env-out".into())
        .spawn(move || {
            // Allocated: what the shell prints, a few kilobytes, `MOST` at most.
            let mut buf = Vec::new();
            let mut piece = [0u8; 8192];
            loop {
                match out.read(&mut piece) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => buf.extend_from_slice(&piece[..n]),
                }
                if buf.len() > MOST {
                    buf.drain(..buf.len() - MOST);
                }
                if super::whole(&buf) {
                    break;
                }
            }
            let _ = tx.send(buf);
        });
    if let Err(e) = reading {
        stop(child);
        // Owned: the reason, once.
        return Err(Failed::Start(e.to_string()));
    }
    let until = Instant::now() + limit;
    let mut ended: Option<Instant> = None;
    let mut code = None;
    loop {
        match rx.recv_timeout(Duration::from_millis(50)) {
            Ok(buf) => {
                if code.is_none()
                    && let Ok(Some(status)) = child.try_wait()
                {
                    code = status.code();
                }
                // Read: what it still runs is no longer waited on.
                stop(child);
                return Ok((buf, code));
            }
            Err(RecvTimeoutError::Disconnected) => {
                stop(child);
                // Owned: the reason, once.
                return Err(Failed::Start("its output was lost".to_string()));
            }
            Err(RecvTimeoutError::Timeout) => {}
        }
        if ended.is_none()
            && let Ok(Some(status)) = child.try_wait()
        {
            ended = Some(Instant::now());
            code = status.code();
        }
        let late = Instant::now() >= until || ended.is_some_and(|at| at.elapsed() >= GRACE);
        if late {
            stop(child);
            return match ended {
                // Ended, its output held open by what it left: read as it stands.
                Some(_) => Err(Failed::Unread(code)),
                None => Err(Failed::Late),
            };
        }
    }
}

/// Stops a try and what it started (its group), then lets the system take it back off this
/// path: a process stuck in the kernel never holds the read.
fn stop(mut child: std::process::Child) {
    let group = i32::try_from(child.id()).unwrap_or(0);
    if group > 0 {
        // SAFETY: a signal to the group this try leads (its own session), by its number.
        unsafe { kill(-group, SIGKILL) };
    }
    let _ = std::thread::Builder::new()
        // Owned: as above.
        .name("a1pa-login-env-reap".into())
        .spawn(move || {
            let _ = child.wait();
            alpaa_connectors::release_process(&child);
        });
}

/// Whether `shell` is fish, which reads `-i -l -c` as a POSIX shell does but its own quotes.
fn is_fish(shell: &OsStr) -> bool {
    Path::new(shell)
        .file_name()
        .is_some_and(|name| name.as_bytes() == b"fish")
}

/// `text` as one word of the shell: in single quotes; for a POSIX shell, each one inside
/// closed, escaped and opened again; for fish (`fish`), which reads a backslash in single
/// quotes, each quote and backslash escaped inside. Allocated: the word, once per try.
fn quoted(text: &[u8], fish: bool) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len() + 2);
    out.push(b'\'');
    for &b in text {
        match b {
            b'\'' if fish => out.extend_from_slice(b"\\'"),
            b'\\' if fish => out.extend_from_slice(b"\\\\"),
            b'\'' => out.extend_from_slice(b"'\\''"),
            b => out.push(b),
        }
    }
    out.push(b'\'');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A path with a quote and a backslash, quoted for each shell as it reads it; fish known by
    /// its name, wherever it lives.
    #[test]
    fn a_path_is_quoted_as_its_shell_reads_it() {
        let path = br"/home/o'brien/a\b/a1pa";
        assert_eq!(
            quoted(path, false),
            br"'/home/o'\''brien/a\b/a1pa'".to_vec()
        );
        assert_eq!(quoted(path, true), br"'/home/o\'brien/a\\b/a1pa'".to_vec());
        assert!(is_fish(OsStr::new("/usr/bin/fish")));
        assert!(!is_fish(OsStr::new("/bin/bash")));
    }
}
