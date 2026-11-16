//! The guard elsewhere than on Windows: the watchdog shell and its pipe (`super`).

use std::io::{self, Write};
use std::process::{Child, ChildStdin, Command, Stdio};

unsafe extern "C" {
    fn kill(pid: i32, signal: i32) -> i32;
}

/// Whether process group `group` is gone (a probe, no signal sent), or no longer ours to signal
/// (`EPERM`: its processes run as another user now): either way, none of ours.
fn gone(group: u32) -> bool {
    let Ok(group) = i32::try_from(group) else {
        return true;
    };
    // SAFETY: signal 0 only checks the group exists and may be signaled; nothing is sent.
    let probed = unsafe { kill(-group, 0) };
    probed != 0
}

/// The watchdog's script. It reads groups (`-` before one to forget) until the pipe closes;
/// then it reads, before anything ends, the processes below those still in the groups (a
/// session of their own takes them out of a group, never out of its tree: Claude Code starts
/// each command's shell in one), kills the groups, then each of those with the group it
/// leads.
const WATCHDOG: &str = r#"gs=' '; while read -r g; do case "$g" in
-*) gs=$(printf '%s' "$gs" | sed "s/ ${g#-} / /") ;;
*) gs="$gs$g " ;; esac; done
ds=$(ps -A -o pid= -o ppid= -o pgid= 2>/dev/null | awk -v gs="$gs" 'BEGIN { n = split(gs, r, " "); for (i = 1; i <= n; i++) g[r[i]] = 1 } { p[$1] = $2; if ($3 in g) k[$1] = 1 } END { do { c = 0; for (x in p) if (!(x in k) && (p[x] in k)) { k[x] = 1; c = 1 } } while (c); for (x in k) print x }')
for g in $gs; do kill -s KILL -- "-$g" 2>/dev/null; done
for d in $ds; do kill -s KILL -- "-$d" 2>/dev/null; kill -s KILL "$d" 2>/dev/null; done"#;

/// The watchdog and the pipe it reads: each line a process group to kill when it closes, or
/// one to forget (`-` before it).
pub(in crate::platform) struct Guard {
    pipe: ChildStdin,
    /// Never waited for nor killed: it outlives the app to do its work.
    _shell: Child,
    /// The groups the watchdog was told, a handful at a time: one gone is forgotten at the
    /// next one told, so a number used again later never names a process of another's.
    groups: Vec<u32>,
    /// The groups told for a conversation (`guard_for`), and its id: forgotten with them.
    of: Vec<(u32, String)>,
    /// When each group's leader started, where the system says (Linux): a process of that
    /// number started at another time is another program's, its group no longer ours.
    started: Vec<(u32, u64)>,
    /// Owned runtime groups, including an orphan whose intermediate parent already exited.
    /// Each pair is the still-owned runtime's process number and its adopted group.
    owned: Vec<(u32, u32)>,
}

/// When process `pid` started, in clock ticks since the machine did (Linux's `stat`, its 22nd
/// field); None elsewhere, or when it is gone.
fn start_of(pid: u32) -> Option<u64> {
    #[cfg(target_os = "linux")]
    {
        let stat = std::fs::read(format!("/proc/{pid}/stat")).ok()?;
        let end = stat.iter().rposition(|&b| b == b')')?;
        let rest = std::str::from_utf8(stat.get(end + 1..)?).ok()?;
        // After the name: state (3) ... start time (22).
        rest.split_whitespace().nth(19)?.parse().ok()
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = pid;
        None
    }
}

impl Guard {
    pub(super) fn new() -> io::Result<Guard> {
        use std::os::unix::process::CommandExt;
        // In a group of its own, so a signal to the app's group (Ctrl+C in a terminal) does
        // not end it first.
        let mut shell = Command::new("/bin/sh")
            .args(["-c", WATCHDOG])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .process_group(0)
            .spawn()?;
        let pipe = shell
            .stdin
            .take()
            .ok_or_else(|| io::Error::other("the watchdog started without its pipe"))?;
        Ok(Guard {
            pipe,
            _shell: shell,
            groups: Vec::new(),
            of: Vec::new(),
            started: Vec::new(),
            owned: Vec::new(),
        })
    }

    /// The conversation group `group` was told for, if any.
    pub(super) fn conversation_of(&self, group: u32) -> Option<String> {
        // Owned: the id leaves the guard's lock.
        self.of
            .iter()
            .find(|(g, _)| *g == group)
            .map(|(_, id)| id.clone())
    }

    /// Forgets the groups gone (`gone`), told to the watchdog too: before a look at the
    /// conversations' processes or their end: a number used again (seen gone, or under Linux a
    /// leader started at another time) never names another's. Limit: under macOS, a number used
    /// again between two looks is not told apart.
    pub(in crate::platform) fn forget_gone(&mut self) {
        // A group gone, or whose number another program's process now has (its leader started
        // at another time; a leader gone while its group lives keeps the number from reuse).
        let reused = |g: u32| {
            self.started
                .iter()
                .find(|(of, _)| *of == g)
                .is_some_and(|(_, at)| start_of(g).is_some_and(|now| now != *at))
        };
        // Allocated: the groups gone, a few, to forget past the borrow.
        let stale: Vec<u32> = self
            .groups
            .iter()
            .copied()
            .filter(|&g| gone(g) || reused(g))
            .collect();
        for g in stale {
            if let Err(e) = self.forget(g) {
                tracing::debug!("a group gone was not forgotten by the watchdog: {e}");
            }
        }
    }

    /// Each conversation's groups still alive, by its id.
    pub(in crate::platform) fn conversations(&self) -> Vec<(&str, u32)> {
        self.of
            .iter()
            .filter(|(g, _)| !gone(*g))
            .map(|(g, id)| (id.as_str(), *g))
            .collect()
    }

    pub(super) fn add(
        &mut self,
        process: super::Process,
        conversation: Option<&str>,
    ) -> io::Result<()> {
        let group = process.ok_or_else(|| io::Error::other("the process has already exited"))?;
        self.forget_gone();
        // Gone groups forgotten first: a number used again names the new one's conversation.
        if let Some(id) = conversation {
            self.of.retain(|(g, _)| *g != group);
            // Owned: kept as long as the group is told, a short id.
            self.of.push((group, id.to_string()));
        }
        if self.groups.contains(&group) {
            return Ok(());
        }
        // One short line per process: its group (it leads one, `platform::command`).
        writeln!(self.pipe, "{group}")?;
        self.pipe.flush()?;
        self.groups.push(group);
        if let Some(at) = start_of(group) {
            self.started.push((group, at));
        }
        Ok(())
    }

    pub(super) fn forget(&mut self, group: u32) -> io::Result<()> {
        self.groups.retain(|&g| g != group);
        self.of.retain(|(g, _)| *g != group);
        self.started.retain(|(g, _)| *g != group);
        self.owned.retain(|(_, g)| *g != group);
        writeln!(self.pipe, "-{group}")?;
        self.pipe.flush()
    }

    pub(super) fn own(&mut self, parent: u32, group: u32) {
        if self.groups.contains(&group) {
            self.owned.retain(|(_, g)| *g != group);
            self.owned.push((parent, group));
        }
    }

    pub(super) fn take_owned(&mut self, parent: u32) -> Vec<u32> {
        // A reused group number must never be signaled. A leader gone while its group still
        // has members does not free that number, so its orphaned commands remain ours.
        self.forget_gone();
        // Owned: the kill runs outside the watchdog lock, on its caller's blocking worker.
        let groups = self
            .owned
            .iter()
            .filter_map(|(p, g)| (*p == parent).then_some(*g))
            .collect();
        self.owned.retain(|(p, _)| *p != parent);
        groups
    }
}
