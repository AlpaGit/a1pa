//! What each conversation's agents run on the machine, for the user only: nothing here is ever
//! told to an agent (AGENTS.md §3). The processes the CLIs of a conversation started (`guard_for`:
//! its CLI, the servers, builds and shells it left running, theirs), each with its memory and
//! the processor time it used; the machine's memory load; and an end for a conversation's
//! processes, as a Stop's (under Windows, what shows a window stays; elsewhere its groups end
//! whole). Read only when asked: nothing runs while nobody looks.

/// A process a conversation's agent started, as read now.
#[derive(Debug, PartialEq, Eq)]
pub struct Proc {
    pub pid: u32,
    /// The process that started it (0: unknown).
    pub parent: u32,
    /// Its program's name (`node.exe`, `cargo`).
    pub name: String,
    /// The memory it holds now, in bytes (its working set, its resident size).
    pub memory: u64,
    /// The processor time it used since it started, in milliseconds; None: unread.
    pub cpu_ms: Option<u64>,
}

/// Every conversation's processes now, by its id: only those with one at least. Reads the
/// system: off the UI's thread.
pub fn processes() -> Vec<(String, Vec<Proc>)> {
    imp::processes()
}

/// Ends every process conversation `id`'s agents started, as a Stop does (under Windows, what
/// shows a window stays, with all it started). Off the UI's thread.
pub fn end_conversation(id: &str) {
    imp::end_conversation(id);
}

/// The share of the machine's memory in use, from 0 to 100. None: the system did not say.
pub fn memory_load() -> Option<u8> {
    imp::memory_load()
}

#[cfg(windows)]
mod imp {
    use std::ffi::c_void;

    use super::Proc;
    use crate::platform::{guard, tree};

    type Handle = *mut c_void;

    /// `PROCESS_QUERY_LIMITED_INFORMATION`: enough for the memory counters and the times (a
    /// command run as an administrator is still read).
    const QUERY: u32 = 0x1000;

    /// `PROCESS_MEMORY_COUNTERS`.
    #[repr(C)]
    #[derive(Default)]
    struct Counters {
        size: u32,
        page_faults: u32,
        peak_working_set: usize,
        working_set: usize,
        quota_peak_paged: usize,
        quota_paged: usize,
        quota_peak_non_paged: usize,
        quota_non_paged: usize,
        pagefile: usize,
        peak_pagefile: usize,
    }

    /// `MEMORYSTATUSEX`.
    #[repr(C)]
    #[derive(Default)]
    struct Status {
        size: u32,
        load: u32,
        total: u64,
        free: u64,
        total_page: u64,
        free_page: u64,
        total_virtual: u64,
        free_virtual: u64,
        free_extended: u64,
    }

    /// `FILETIME`.
    #[repr(C)]
    #[derive(Default)]
    struct FileTime {
        low: u32,
        high: u32,
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn OpenProcess(access: u32, inherit: i32, pid: u32) -> Handle;
        fn K32GetProcessMemoryInfo(process: Handle, counters: *mut Counters, size: u32) -> i32;
        fn GetProcessTimes(
            process: Handle,
            created: *mut FileTime,
            exited: *mut FileTime,
            kernel: *mut FileTime,
            user: *mut FileTime,
        ) -> i32;
        fn GlobalMemoryStatusEx(status: *mut Status) -> i32;
        fn CloseHandle(handle: Handle) -> i32;
        fn GetSystemTimeAsFileTime(now: *mut FileTime);
    }

    /// A time as a count of 100 ns.
    fn ticks(t: &FileTime) -> u64 {
        (u64::from(t.high) << 32) | u64::from(t.low)
    }

    /// The memory held and the processor time used by process `pid`. None: it is gone, closed
    /// to us, or started after `listed` (its id used again since the job was listed: another
    /// program's).
    fn measured(pid: u32, listed: u64) -> Option<(u64, Option<u64>)> {
        // SAFETY: a plain call; the handle is checked, then closed below.
        let process = unsafe { OpenProcess(QUERY, 0, pid) };
        if process.is_null() {
            return None;
        }
        let mut counters = Counters {
            size: size_of::<Counters>() as u32,
            ..Default::default()
        };
        let (mut created, mut exited, mut kernel, mut user) = Default::default();
        // SAFETY: `process` is live; each pointer is to a structure of ours of the size given,
        // laid out as the system's.
        let (memory, times) = unsafe {
            (
                K32GetProcessMemoryInfo(process, &mut counters, counters.size),
                GetProcessTimes(process, &mut created, &mut exited, &mut kernel, &mut user),
            )
        };
        // SAFETY: `process` is live and closed only here.
        unsafe { CloseHandle(process) };
        if times == 0 || ticks(&created) > listed {
            return None;
        }
        let cpu_ms = Some((ticks(&kernel) + ticks(&user)) / 10_000);
        (memory != 0).then_some((counters.working_set as u64, cpu_ms))
    }

    pub(super) fn processes() -> Vec<(String, Vec<Proc>)> {
        // The moment before the jobs are listed: a process started after it is no longer theirs.
        let mut now = FileTime::default();
        // SAFETY: `now` is a FILETIME of ours.
        unsafe { GetSystemTimeAsFileTime(&mut now) };
        let listed = ticks(&now);
        // Owned: the ids leave the guard's lock (a handful of conversations).
        let jobs: Vec<(String, Vec<u32>)> = guard::with(|g| {
            g.conversations()
                .into_iter()
                .map(|(id, pids)| (id.to_string(), pids))
                .collect()
        })
        .unwrap_or_default();
        // One look at the system for every conversation's processes.
        // Allocated: the ids of all, a few dozen.
        let all: Vec<u32> = jobs
            .iter()
            .flat_map(|(_, pids)| pids.iter().copied())
            .collect();
        let mut named = tree::named(&all);
        let mut out: Vec<(String, Vec<Proc>)> = Vec::new();
        for (id, pids) in jobs {
            // Owned: the processes of this job, taken out of the look.
            let theirs: Vec<(u32, u32, String)> = named
                .extract_if(.., |(pid, _, _)| pids.contains(pid))
                // Allocated: what each process is, read once a look.
                .collect();
            let procs: Vec<Proc> = theirs
                .into_iter()
                .filter_map(|(pid, parent, name)| {
                    let (memory, cpu_ms) = measured(pid, listed)?;
                    Some(Proc {
                        pid,
                        parent,
                        name,
                        memory,
                        cpu_ms,
                    })
                })
                .collect();
            if procs.is_empty() {
                continue;
            }
            // A conversation's calls, one job each: gathered under its id.
            match out.iter_mut().find(|(of, _)| *of == id) {
                Some((_, all)) => all.extend(procs),
                None => out.push((id, procs)),
            }
        }
        out
    }

    pub(super) fn end_conversation(id: &str) {
        // Taken under the lock, ended outside it, as a Stop does.
        let calls = guard::with(|g| g.take_conversation(id)).unwrap_or_default();
        for call in calls {
            call.end();
            // A Stop leaves GUI processes and their descendants running. Keep their job's
            // conversation attribution until its last survivor exits.
            guard::with(|guard| guard.keep_survivors(call));
        }
    }

    pub(super) fn memory_load() -> Option<u8> {
        let mut status = Status {
            size: size_of::<Status>() as u32,
            ..Default::default()
        };
        // SAFETY: `status` is a MEMORYSTATUSEX of ours, its size set.
        let ok = unsafe { GlobalMemoryStatusEx(&mut status) };
        (ok != 0).then(|| status.load.min(100) as u8)
    }
}

#[cfg(unix)]
mod imp {
    use super::Proc;
    use crate::platform::guard;

    /// One line of `ps`: id, parent, group, resident size in KiB, processor time, name.
    #[derive(Debug, PartialEq, Eq)]
    pub(super) struct Line {
        pub(super) pid: u32,
        pub(super) parent: u32,
        pub(super) group: u32,
        pub(super) kib: u64,
        pub(super) cpu_ms: u64,
        pub(super) name: String,
    }

    /// The processor time `ps` writes (`[[dd-]hh:]mm:ss[.cc]`), in milliseconds.
    #[cfg(any(not(target_os = "linux"), test))]
    pub(super) fn time_ms(text: &str) -> Option<u64> {
        let (days, rest) = match text.split_once('-') {
            Some((d, r)) => (d.parse::<u64>().ok()?, r),
            None => (0, text),
        };
        let mut ms = days * 86_400_000;
        // Borrowed: three parts at most, read once.
        let parts: Vec<&str> = rest.split(':').collect();
        let (whole, rest) = parts.split_last()?;
        let secs: f64 = whole.parse().ok()?;
        let mut unit = 60_000;
        for p in rest.iter().rev() {
            ms += p.parse::<u64>().ok()? * unit;
            unit *= 60;
        }
        Some(ms + (secs * 1000.0) as u64)
    }

    /// The lines of `ps -A -o pid=,ppid=,pgid=,rss=,time=,comm=`; one it cannot read is left
    /// out.
    #[cfg(any(not(target_os = "linux"), test))]
    pub(super) fn parse(out: &str) -> Vec<Line> {
        out.lines()
            .filter_map(|l| {
                let mut f = l.split_whitespace();
                let pid = f.next()?.parse().ok()?;
                let parent = f.next()?.parse().ok()?;
                let group = f.next()?.parse().ok()?;
                let kib = f.next()?.parse().ok()?;
                let cpu_ms = time_ms(f.next()?)?;
                // Owned: the name the user reads, the rest of the line (it may hold spaces).
                let name: String = f.collect::<Vec<_>>().join(" ");
                let name = name.rsplit('/').next().unwrap_or(&name).to_string();
                Some(Line {
                    pid,
                    parent,
                    group,
                    kib,
                    cpu_ms,
                    name,
                })
            })
            // Allocated: the lines read, once a look.
            .collect()
    }

    /// The processes of `groups` in `all`, and those below them (one in a session of its own,
    /// out of its group, still below it).
    pub(super) fn of(all: &[Line], groups: &[u32]) -> Vec<Proc> {
        // The ids taken, a handful: walked once per process found.
        let mut taken: Vec<u32> = all
            .iter()
            .filter(|l| groups.contains(&l.group))
            .map(|l| l.pid)
            .collect();
        let mut i = 0;
        while i < taken.len() {
            let parent = taken[i];
            i += 1;
            for l in all.iter().filter(|l| l.parent == parent) {
                if !taken.contains(&l.pid) {
                    taken.push(l.pid);
                }
            }
        }
        all.iter()
            .filter(|l| taken.contains(&l.pid))
            .map(|l| Proc {
                pid: l.pid,
                parent: l.parent,
                // Copied: the process outlives the lines read.
                name: l.name.clone(),
                memory: l.kib * 1024,
                cpu_ms: Some(l.cpu_ms),
            })
            // Allocated: what the user is shown of them, once a look.
            .collect()
    }

    /// Each conversation's live groups, out of the guard's lock; those gone are forgotten first,
    /// so that a number used again since never names another program's processes.
    fn groups() -> Vec<(String, Vec<u32>)> {
        guard::with(|g| {
            g.forget_gone();
            let mut out: Vec<(String, Vec<u32>)> = Vec::new();
            for (id, group) in g.conversations() {
                match out.iter_mut().find(|(of, _)| of == id) {
                    Some((_, gs)) => gs.push(group),
                    // Owned: the id leaves the lock.
                    // Allocated: a list of one, the first group of this conversation.
                    None => out.push((id.to_string(), vec![group])),
                }
            }
            out
        })
        .unwrap_or_default()
    }

    /// Every process now: Linux reads `/proc` (its times to the hundredth of a second, no
    /// program started for it); elsewhere `ps` (one column a `-o`: after a `=`, the rest of an
    /// argument is the column's title).
    fn lines() -> Vec<Line> {
        #[cfg(target_os = "linux")]
        {
            proc_lines()
        }
        #[cfg(not(target_os = "linux"))]
        {
            let out = std::process::Command::new("ps")
                .args([
                    "-A", "-o", "pid=", "-o", "ppid=", "-o", "pgid=", "-o", "rss=", "-o", "time=",
                    "-o", "comm=",
                ])
                .stdin(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .output();
            match out {
                Ok(out) => parse(&String::from_utf8_lossy(&out.stdout)),
                Err(_) => Vec::new(),
            }
        }
    }

    #[cfg(target_os = "linux")]
    unsafe extern "C" {
        fn sysconf(name: i32) -> std::ffi::c_long;
    }

    /// Every process as `/proc` tells it: its `stat` (parent, group, processor time in clock
    /// ticks, resident pages, its name as the kernel keeps it, 15 bytes at most).
    #[cfg(target_os = "linux")]
    fn proc_lines() -> Vec<Line> {
        // `_SC_CLK_TCK` and `_SC_PAGESIZE`, as Linux's C libraries number them.
        // SAFETY: plain calls that only read the system's constants.
        let (tick, page) = unsafe { (sysconf(2), sysconf(30)) };
        let (Ok(tick), Ok(page)) = (u64::try_from(tick), u64::try_from(page)) else {
            return Vec::new();
        };
        if tick == 0 {
            return Vec::new();
        }
        let Ok(dir) = std::fs::read_dir("/proc") else {
            return Vec::new();
        };
        // One buffer for every file read; a line per process, a few hundred, once a look.
        let mut buf = Vec::new();
        dir.filter_map(|entry| {
            let entry = entry.ok()?;
            let pid: u32 = entry.file_name().to_str()?.parse().ok()?;
            let dir = entry.path();
            buf.clear();
            let mut stat = std::fs::File::open(dir.join("stat")).ok()?;
            std::io::Read::read_to_end(&mut stat, &mut buf).ok()?;
            let open = buf.iter().position(|&b| b == b'(')?;
            let end = buf.iter().rposition(|&b| b == b')')?;
            // Owned: the kernel's name, kept unless the command line names the program.
            let comm = String::from_utf8_lossy(buf.get(open + 1..end)?).into_owned();
            // Borrowed: the fields after the name, read once.
            let fields: Vec<&str> = std::str::from_utf8(buf.get(end + 1..)?)
                .ok()?
                .split_whitespace()
                .collect();
            // A process ended and not yet waited for holds nothing: left out.
            if fields.first() == Some(&"Z") {
                return None;
            }
            let num = |k: usize| fields.get(k)?.parse::<u64>().ok();
            // After the name: state, parent, group, then user and system time (11, 12) and
            // resident pages (21).
            let (parent, group) = (u32::try_from(num(1)?).ok()?, u32::try_from(num(2)?).ok()?);
            let cpu_ms = (num(11)? + num(12)?) * 1000 / tick;
            let kib = num(21)? * page / 1024;
            Some(Line {
                pid,
                parent,
                group,
                kib,
                cpu_ms,
                name: comm,
            })
        })
        .collect()
    }

    /// The program process `pid` runs, by the end of the path its command line starts with,
    /// when that name starts as the kernel's own (`comm`, cut at 15 bytes) does; else none (a
    /// process that wrote its own title there).
    #[cfg(target_os = "linux")]
    fn full_name(pid: u32, comm: &str) -> Option<String> {
        let line = std::fs::read(format!("/proc/{pid}/cmdline")).ok()?;
        let first = String::from_utf8_lossy(line.split(|&b| b == 0).next()?);
        let name = first.rsplit('/').next()?;
        // Owned: the name the user reads.
        (!comm.is_empty() && name.starts_with(comm)).then(|| name.to_string())
    }

    pub(super) fn processes() -> Vec<(String, Vec<Proc>)> {
        let groups = groups();
        if groups.is_empty() {
            return Vec::new();
        }
        let all = lines();
        groups
            .into_iter()
            .map(|(id, gs)| {
                let procs = of(&all, &gs);
                // Only the few shown are named in full.
                #[cfg(target_os = "linux")]
                let procs: Vec<Proc> = procs
                    .into_iter()
                    .map(|mut p| {
                        if let Some(name) = full_name(p.pid, &p.name) {
                            p.name = name;
                        }
                        p
                    })
                    .collect();
                (id, procs)
            })
            .filter(|(_, procs)| !procs.is_empty())
            // Allocated: each conversation with its processes, once a look.
            .collect()
    }

    unsafe extern "C" {
        fn kill(pid: i32, signal: i32) -> i32;
    }

    pub(super) fn end_conversation(id: &str) {
        let groups = groups();
        for (_, gs) in groups.iter().filter(|(of, _)| of == id) {
            // What the page lists of it, read before anything ends (a process whose parent ends
            // leaves its tree): its groups' processes and all below them, one in a session of
            // its own included.
            let listed = of(&lines(), gs);
            for &g in gs {
                crate::platform::unix_tree::end_now(g);
            }
            for p in listed {
                if let Ok(pid) = i32::try_from(p.pid)
                    && pid > 1
                {
                    // SAFETY: a plain system call to a process this conversation's CLI started,
                    // read just above; never 0, -1 nor init.
                    unsafe { kill(pid, 9) };
                }
            }
        }
    }

    pub(super) fn memory_load() -> Option<u8> {
        #[cfg(target_os = "linux")]
        {
            let info = std::fs::read_to_string("/proc/meminfo").ok()?;
            let kib = |key: &str| -> Option<u64> {
                let line = info.lines().find(|l| l.starts_with(key))?;
                line.split_whitespace().nth(1)?.parse().ok()
            };
            let (total, free) = (kib("MemTotal:")?, kib("MemAvailable:")?);
            (total > 0).then(|| (100 - free.min(total) * 100 / total) as u8)
        }
        #[cfg(not(target_os = "linux"))]
        {
            // macOS: the share of memory the kernel says is free (`kern.memorystatus_level`, what
            // `memory_pressure` prints as "System-wide memory free percentage").
            let out = std::process::Command::new("sysctl")
                .args(["-n", "kern.memorystatus_level"])
                .stdin(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .output()
                .ok()?;
            let free: u8 = String::from_utf8_lossy(&out.stdout).trim().parse().ok()?;
            Some(100 - free.min(100))
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::imp::*;

    /// The processes of a conversation's group and those below it, out of `ps`'s lines; the
    /// times as Linux and macOS write them.
    #[test]
    fn a_conversations_processes_are_its_groups_and_below() {
        assert_eq!(time_ms("00:01:02"), Some(62_000));
        assert_eq!(time_ms("1-00:00:01"), Some(86_401_000));
        assert_eq!(time_ms("0:01.50"), Some(1_500));
        let all = parse(
            " 10 1 10 2048 00:00:03 /usr/bin/claude\n 11 10 11 1024 0:00.50 node\n 12 11 12 512 \
             00:00:00 sh -c x\n 20 1 20 100 00:00:00 other\n",
        );
        let got = of(&all, &[10]);
        let ids: Vec<u32> = got.iter().map(|p| p.pid).collect();
        assert_eq!(ids, [10, 11, 12]);
        assert_eq!(got[0].name, "claude");
        assert_eq!(got[0].memory, 2048 * 1024);
        assert_eq!(got[2].name, "sh -c x");
    }
}

#[cfg(test)]
mod live_tests {
    use std::process::Stdio;
    use std::time::Duration;

    /// What a conversation's CLI started is listed under the conversation, with its memory, and
    /// ends with the conversation's processes.
    #[tokio::test]
    async fn a_conversations_processes_are_listed_then_ended() {
        let id = "machine-test-conversation";
        #[cfg(windows)]
        let mut child = tokio::process::Command::new("cmd");
        #[cfg(windows)]
        child.args(["/c", "ping -n 30 127.0.0.1 >nul"]);
        // A CLI leads a process group of its own, as the connectors start one.
        #[cfg(unix)]
        let mut child = tokio::process::Command::new("sh");
        #[cfg(unix)]
        // And below it, a command in a session of its own, out of the CLI's group (as Claude
        // Code starts each command's shell): listed and ended too.
        child
            .args(["-c", "setsid sleep 30 & sleep 30; true"])
            .process_group(0);
        let mut child = child
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        crate::platform::guard_for(&child, Some(id));
        let pid = child.id().unwrap();
        let listed = super::processes().into_iter().find(|(of, _)| of == id);
        let (_, procs) = listed.expect("the conversation's processes");
        assert!(
            procs
                .iter()
                .any(|p| p.pid == pid && p.memory > 0 && !p.name.is_empty())
        );
        #[cfg(unix)]
        let below: Vec<u32> = {
            // The session of its own may take a moment to start.
            let mut below = Vec::new();
            for _ in 0..200 {
                let (_, procs) = super::processes()
                    .into_iter()
                    .find(|(of, _)| of == id)
                    .expect("the conversation's processes");
                below = procs.iter().map(|p| p.pid).filter(|p| *p != pid).collect();
                if below.len() >= 2 {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
            assert!(below.len() >= 2, "both commands listed: {below:?}");
            below
        };
        super::end_conversation(id);
        let ended = tokio::time::timeout(Duration::from_secs(20), child.wait()).await;
        assert!(ended.is_ok_and(|s| s.is_ok_and(|s| !s.success())));
        #[cfg(unix)]
        for p in below {
            let gone = || !std::path::Path::new(&format!("/proc/{p}")).exists();
            let mut waited = 0;
            while !gone() && waited < 2_000 {
                tokio::time::sleep(Duration::from_millis(10)).await;
                waited += 1;
            }
            assert!(gone(), "process {p} still runs");
        }
        assert!(super::processes().iter().all(|(of, _)| of != id));
        assert!(super::memory_load().is_some_and(|l| l <= 100));
    }
}
