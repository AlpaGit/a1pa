//! The machine's own counters: the time its processors worked, the memory in use. Read from what
//! the system already keeps (Windows: `GetSystemTimes`, `GlobalMemoryStatusEx`; Linux:
//! `/proc/stat`, `/proc/meminfo`; macOS: the host's statistics and two `sysctl`s), with no
//! program started and nothing allocated. Off the interfaces' threads all the same: Windows
//! asks each processor for its time, half a millisecond on 32 of them and more under load. For
//! the user only, never told to an agent (AGENTS.md §3).

/// The processors' time since the machine started, all of them together, in the system's own
/// unit: only the difference of two reads says anything.
// Copy: two numbers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Processor {
    pub busy: u64,
    /// Busy and idle together.
    pub total: u64,
}

/// The machine's memory, in bytes.
// Copy: two numbers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Memory {
    pub used: u64,
    pub total: u64,
}

/// One read of the machine; None: the system did not say.
// Copy: four numbers, handed from the thread that reads to the one that draws.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counters {
    pub processor: Option<Processor>,
    pub memory: Option<Memory>,
}

pub fn read() -> Counters {
    Counters {
        processor: imp::processor(),
        memory: imp::memory(),
    }
}

/// The machine's memory alone.
pub fn memory() -> Option<Memory> {
    imp::memory()
}

/// How many processors the system runs programs on (logical ones), read once.
pub fn processors() -> Option<usize> {
    static COUNT: std::sync::OnceLock<Option<usize>> = std::sync::OnceLock::new();
    *COUNT.get_or_init(|| {
        std::thread::available_parallelism()
            .ok()
            .map(std::num::NonZero::get)
    })
}

#[cfg(windows)]
mod imp {
    use super::{Memory, Processor};

    /// `FILETIME`: a count of 100 ns.
    #[repr(C)]
    #[derive(Default)]
    struct FileTime {
        low: u32,
        high: u32,
    }

    impl FileTime {
        fn ticks(&self) -> u64 {
            (u64::from(self.high) << 32) | u64::from(self.low)
        }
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

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetSystemTimes(idle: *mut FileTime, kernel: *mut FileTime, user: *mut FileTime) -> i32;
        fn GlobalMemoryStatusEx(status: *mut Status) -> i32;
    }

    pub(super) fn processor() -> Option<Processor> {
        let (mut idle, mut kernel, mut user) = <(FileTime, FileTime, FileTime)>::default();
        // SAFETY: three FILETIMEs of ours, laid out as the system's, alive for the call.
        let ok = unsafe { GetSystemTimes(&mut idle, &mut kernel, &mut user) };
        if ok == 0 {
            return None;
        }
        // The kernel's time holds the idle time.
        let total = kernel.ticks().checked_add(user.ticks())?;
        Some(Processor {
            busy: total.checked_sub(idle.ticks())?,
            total,
        })
    }

    pub(super) fn memory() -> Option<Memory> {
        let mut status = Status {
            // A structure of 64 bytes.
            size: size_of::<Status>() as u32,
            ..Default::default()
        };
        // SAFETY: `status` is a MEMORYSTATUSEX of ours, its size set.
        let ok = unsafe { GlobalMemoryStatusEx(&mut status) };
        if ok == 0 {
            return None;
        }
        Some(Memory {
            used: status.total.checked_sub(status.free)?,
            total: status.total,
        })
    }
}

/// What Linux writes in `/proc`, read by its words. Built for the tests everywhere.
#[cfg(any(target_os = "linux", test))]
mod proc {
    use super::{Memory, Processor};

    /// The first line of `/proc/stat`: user, nice, system, idle, iowait, irq, softirq, steal
    /// (then the guests' time, already in the user's). Waiting for a disk is idle.
    pub(super) fn processor(stat: &str) -> Option<Processor> {
        let mut fields = stat
            .lines()
            .next()?
            .strip_prefix("cpu ")?
            .split_whitespace();
        let (mut busy, mut total) = (0u64, 0u64);
        for k in 0..8 {
            // An old kernel writes fewer: the first four are always there.
            let time: u64 = match fields.next() {
                Some(field) => field.parse().ok()?,
                None if k >= 4 => break,
                None => return None,
            };
            total = total.checked_add(time)?;
            if !matches!(k, 3 | 4) {
                busy += time;
            }
        }
        Some(Processor { busy, total })
    }

    /// `/proc/meminfo`: what programs could still take (`MemAvailable`) is not in use.
    pub(super) fn memory(info: &str) -> Option<Memory> {
        let bytes = |key: &str| -> Option<u64> {
            let line = info.lines().find_map(|l| l.strip_prefix(key))?;
            line.split_whitespace()
                .next()?
                .parse::<u64>()
                .ok()?
                .checked_mul(1024)
        };
        let (total, free) = (bytes("MemTotal:")?, bytes("MemAvailable:")?);
        Some(Memory {
            used: total.checked_sub(free)?,
            total,
        })
    }
}

#[cfg(target_os = "linux")]
mod imp {
    use std::io::Read;

    use super::{Memory, Processor, proc};

    /// What is read of a file: both say what is needed in their first lines.
    const HEAD: usize = 512;

    /// The start of `path` in `buf`, up to its last whole line.
    fn head<'a>(path: &str, buf: &'a mut [u8; HEAD]) -> Option<&'a str> {
        let n = std::fs::File::open(path).ok()?.read(buf).ok()?;
        let end = buf.get(..n)?.iter().rposition(|&b| b == b'\n')?;
        std::str::from_utf8(buf.get(..end)?).ok()
    }

    pub(super) fn processor() -> Option<Processor> {
        proc::processor(head("/proc/stat", &mut [0; HEAD])?)
    }

    pub(super) fn memory() -> Option<Memory> {
        proc::memory(head("/proc/meminfo", &mut [0; HEAD])?)
    }
}

#[cfg(target_os = "macos")]
mod imp {
    use std::ffi::{CStr, c_char, c_int, c_void};
    use std::sync::OnceLock;

    use super::{Memory, Processor};

    /// `HOST_CPU_LOAD_INFO`, and its four counts: user, system, idle, nice.
    const CPU_LOAD: c_int = 3;
    const STATES: u32 = 4;

    unsafe extern "C" {
        fn mach_host_self() -> u32;
        fn host_statistics(host: u32, flavor: c_int, info: *mut u32, count: *mut u32) -> c_int;
        fn sysctlbyname(
            name: *const c_char,
            old: *mut c_void,
            old_size: *mut usize,
            new: *const c_void,
            new_size: usize,
        ) -> c_int;
    }

    pub(super) fn processor() -> Option<Processor> {
        // Asked once: each call would take one more right on the same port.
        static HOST: OnceLock<u32> = OnceLock::new();
        // SAFETY: a plain call, which only names this machine.
        let host = *HOST.get_or_init(|| unsafe { mach_host_self() });
        let mut ticks = [0u32; STATES as usize];
        let mut count = STATES;
        // SAFETY: `ticks` holds the `count` numbers this flavor writes, both alive for the call.
        let failed = unsafe { host_statistics(host, CPU_LOAD, ticks.as_mut_ptr(), &mut count) };
        if failed != 0 || count < STATES {
            return None;
        }
        let total = ticks.iter().map(|&t| u64::from(t)).sum::<u64>();
        Some(Processor {
            busy: total - u64::from(ticks[2]),
            total,
        })
    }

    /// The number `sysctl` keeps under `name`, in a `T` of its size.
    fn number<T: Default>(name: &CStr) -> Option<T> {
        let mut value = T::default();
        let mut size = size_of::<T>();
        // SAFETY: `value` is an integer of ours (the callers below), `size` its size, which the
        // system never writes past; nothing is set.
        let failed = unsafe {
            sysctlbyname(
                name.as_ptr(),
                (&raw mut value).cast(),
                &mut size,
                std::ptr::null(),
                0,
            )
        };
        (failed == 0 && size == size_of::<T>()).then_some(value)
    }

    pub(super) fn memory() -> Option<Memory> {
        let total: u64 = number(c"hw.memsize")?;
        // The share the kernel says is free, what `memory_pressure` prints as "System-wide
        // memory free percentage".
        let free = u64::from(number::<u32>(c"kern.memorystatus_level")?.min(100));
        Some(Memory {
            used: total / 100 * (100 - free),
            total,
        })
    }
}

#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
mod imp {
    use super::{Memory, Processor};

    pub(super) fn processor() -> Option<Processor> {
        None
    }

    pub(super) fn memory() -> Option<Memory> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Linux's two files: the disk's wait counts as idle, the guests' time once, and the memory
    /// programs could still take is not in use.
    #[test]
    fn linux_files_say_the_time_at_work_and_the_memory_in_use() {
        let stat = "cpu  100 5 40 800 50 3 2 0 60 0\ncpu0 1 1 1 1 1 1 1 0 0 0\n";
        assert_eq!(
            proc::processor(stat),
            Some(Processor {
                busy: 150,
                total: 1_000
            })
        );
        assert_eq!(proc::processor("cpu  1 2 3\n"), None, "cut short");
        assert_eq!(proc::processor("intr 1 2 3 4\n"), None);
        let info = "MemTotal:  1000 kB\nMemFree:  100 kB\nMemAvailable:  400 kB\n";
        assert_eq!(
            proc::memory(info),
            Some(Memory {
                used: 600 * 1024,
                total: 1_000 * 1024
            })
        );
        assert_eq!(proc::memory("MemTotal:  1000 kB\n"), None);
    }

    /// This machine says both, each part within its whole, and its processors' time goes on.
    #[test]
    fn this_machine_says_its_time_and_its_memory() {
        let first = read();
        let (time, memory) = (first.processor.unwrap(), first.memory.unwrap());
        assert!(time.busy <= time.total && time.total > 0);
        assert!(memory.used <= memory.total && memory.total > 0);
        assert!(read().processor.unwrap().total >= time.total);
    }
}
