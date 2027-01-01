//! A CLI's tree elsewhere than on Windows: its process group, and what is below it in the
//! process list. A session of its own takes a process out of its group, never out of its tree:
//! Claude Code starts each command's shell in one, so a stop or the watchdog that ended the group
//! alone would leave the command running.

unsafe extern "C" {
    fn kill(pid: i32, signal: i32) -> i32;
}

/// `SIGKILL`, the same on Linux and macOS.
const SIGKILL: i32 = 9;

/// Sends `SIGKILL` to process `pid`, or to the group it names when `group` (none sent to a
/// number that is no process id).
fn signal(pid: u32, group: bool) {
    let Ok(pid) = i32::try_from(pid) else {
        return;
    };
    if pid <= 0 {
        return;
    }
    let to = if group { -pid } else { pid };
    // SAFETY: a plain system call with a checked id: never 0 nor -1 (the caller's group, every
    // process), only the process or the group named.
    unsafe { kill(to, SIGKILL) };
}

/// Every process now running: its id, its parent's and its group's. Linux reads `/proc` (no
/// program started for it); elsewhere `ps`. None read: none.
pub(super) fn processes() -> Vec<(u32, u32, u32)> {
    #[cfg(target_os = "linux")]
    {
        let Ok(dir) = std::fs::read_dir("/proc") else {
            return Vec::new();
        };
        // One buffer for every `stat` read, and one entry per process, a few hundred.
        let mut stat = Vec::new();
        let mut path = std::path::PathBuf::from("/proc");
        dir.filter_map(|entry| {
            let entry = entry.ok()?;
            let pid: u32 = entry.file_name().to_str()?.parse().ok()?;
            path.push(entry.file_name());
            path.push("stat");
            stat.clear();
            // Read, then the path back to `/proc` whatever came of it (a process gone meanwhile).
            let read = std::fs::File::open(&path)
                .and_then(|mut f| std::io::Read::read_to_end(&mut f, &mut stat));
            path.pop();
            path.pop();
            read.ok()?;
            // After the command's name, which may hold spaces, parentheses or bytes that are no
            // UTF-8: its state, its parent, its group.
            let end = stat.iter().rposition(|&b| b == b')')?;
            let rest = std::str::from_utf8(&stat[end + 1..]).ok()?;
            let mut fields = rest.split_whitespace();
            let _state = fields.next()?;
            Some((
                pid,
                fields.next()?.parse().ok()?,
                fields.next()?.parse().ok()?,
            ))
        })
        .collect()
    }
    #[cfg(not(target_os = "linux"))]
    {
        let listed = std::process::Command::new("ps")
            .args(["-A", "-o", "pid=", "-o", "ppid=", "-o", "pgid="])
            .stdin(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .output();
        let Ok(listed) = listed else {
            return Vec::new();
        };
        // One per process, a few hundred.
        String::from_utf8_lossy(&listed.stdout)
            .lines()
            .filter_map(|l| {
                let mut words = l.split_whitespace().map(str::parse::<u32>);
                Some((
                    words.next()?.ok()?,
                    words.next()?.ok()?,
                    words.next()?.ok()?,
                ))
            })
            .collect()
    }
}

/// The processes below `root` in `all` (its children, theirs, and so on), each with its group.
fn below_in(all: &[(u32, u32, u32)], root: u32) -> Vec<(u32, u32)> {
    // The tree, a handful: walked once per process found.
    let mut found = vec![(root, root)];
    let mut i = 0;
    while i < found.len() {
        let parent = found[i].0;
        i += 1;
        for &(pid, _, group) in all
            .iter()
            .filter(|&&(p, pp, _)| pp == parent && p != parent)
        {
            if !found.iter().any(|&(f, _)| f == pid) {
                found.push((pid, group));
            }
        }
    }
    found.remove(0);
    found
}

/// The processes below `root`, each with its group. Read before anything ends: an ended parent's
/// children go to init, out of the tree.
pub(super) async fn below(root: u32) -> Vec<(u32, u32)> {
    tokio::task::spawn_blocking(move || below_in(&processes(), root))
        .await
        .unwrap_or_default()
}

/// Kills the process group `pid` leads, and each process `below` with the group it leads (one it
/// started since the list was read, too).
pub(super) fn kill_group(pid: u32, below: &[(u32, u32)]) {
    signal(pid, true);
    for &(p, _) in below {
        signal(p, true);
        signal(p, false);
    }
}

/// Ends the group `pid` led, its leader gone already (`hold`).
pub(super) fn end_group(pid: u32) {
    signal(pid, true);
}

/// Ends `root`'s group and all that is below it, now, on the calling thread (one that may wait for
/// the process list).
pub(super) fn end_now(root: u32) {
    kill_group(root, &below_in(&processes(), root));
}

/// The groups a CLI's commands lead in sessions of their own (below `root`, each its own leader,
/// none the CLI's): what a guard of the CLI's group alone would miss once the CLI is gone.
pub(super) async fn sessions(root: u32) -> Vec<u32> {
    // A handful.
    below(root)
        .await
        .into_iter()
        .filter(|&(p, g)| p == g && g != root)
        .map(|(_, g)| g)
        .collect()
}
