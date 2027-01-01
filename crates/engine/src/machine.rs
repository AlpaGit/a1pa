//! What each conversation's agents run on the machine, for the user only: nothing here is ever
//! told to an agent (AGENTS.md §3, the agent is never restrained). The processes its CLIs
//! started (`alpaa_connectors::machine`: the CLI, the servers, builds and shells it left
//! running), each with the memory it holds and the share of a processor it took since the last
//! look; the machine's memory load, said only from `PRESSED` up. Read when an interface asks,
//! never on a timer of the engine's: nothing runs while nobody looks. The machine at a glance
//! (`meter`) follows the same rules.

pub mod meter;
pub mod said;

use std::collections::HashMap;
use std::sync::LazyLock;
use std::time::Instant;

use parking_lot::Mutex;
use serde::{Deserialize, Serialize};

use crate::Engine;

/// From this share of the machine's memory in use, the interfaces say it.
pub const PRESSED: u8 = 90;
/// A look this far from the last one replaces it as what the next measures against.
const KEPT_FROM: u64 = 1_000;
/// A look older than this measures no share of a processor against the next one.
const STALE: std::time::Duration = std::time::Duration::from_secs(6);

/// What the machine runs for the conversations, as read now.
// Clone: an answer an interface keeps while it shows it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Machine {
    /// Each conversation with a process at least, by its id.
    pub conversations: Vec<Ran>,
    /// The share of the machine's memory in use, from 0 to 100; None: unread.
    pub load: Option<u8>,
}

/// A conversation's processes.
// Clone: as `Machine`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ran {
    pub id: String,
    pub procs: Vec<Proc>,
}

/// A process a conversation's agent started.
// Clone: as `Machine`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Proc {
    pub pid: u32,
    /// The process that started it (0: unknown).
    pub parent: u32,
    /// Its program's name (`node.exe`, `cargo`).
    pub name: String,
    /// The memory it holds, in bytes.
    pub memory: u64,
    /// The share of one processor it took since the last look, in percent (above 100 on
    /// several); None: the first look at it.
    pub cpu: Option<u32>,
}

impl Ran {
    /// The memory its processes hold together, in bytes.
    pub fn memory(&self) -> u64 {
        self.procs.iter().map(|p| p.memory).sum()
    }

    /// Its processes as a tree shows them: each one after the process that started it, one step
    /// further in (its depth); the first ones those whose parent is not among them, in the
    /// order read. Every process once, whatever the parents say.
    pub fn tree(&self) -> Vec<(usize, &Proc)> {
        let procs = &self.procs;
        let listed = |pid: u32| procs.iter().any(|p| p.pid == pid);
        // Allocated: the rows in their order, once a drawing (a few dozen processes); a stack
        // of the processes left to place, deepest last.
        let mut rows: Vec<(usize, &Proc)> = Vec::with_capacity(procs.len());
        let mut stack: Vec<(usize, &Proc)> = Vec::new();
        // The first ones, then what a loop of parents left with no way in, from its first.
        let roots = procs
            .iter()
            .filter(|p| p.parent == p.pid || !listed(p.parent))
            .chain(procs.iter());
        for root in roots {
            stack.push((0, root));
            while let Some((depth, p)) = stack.pop() {
                if rows.iter().any(|(_, r)| r.pid == p.pid) {
                    continue;
                }
                rows.push((depth, p));
                stack.extend(
                    procs
                        .iter()
                        .rev()
                        .filter(|c| c.parent == p.pid && c.pid != p.pid)
                        .map(|c| (depth + 1, c)),
                );
            }
        }
        rows
    }
}

/// The conversations whose processes the user stopped (`ending`, each with the reads seen
/// since), after a new `read`: one it no longer has is done; one a second read still has is
/// shown as it is again (a new turn started its agents again, or something outlived the stop),
/// so that it can be stopped again. The same rule in the window and the terminal.
pub fn still_ending(ending: &mut HashMap<String, u8>, read: &Machine) {
    ending.retain(|id, seen| {
        *seen += 1;
        *seen < 2 && read.conversations.iter().any(|r| r.id == *id)
    });
}

/// The share of the machine's memory in use now, from 0 to 100 (None: the system did not say),
/// for the line that says it from `PRESSED` up: a call of the system (macOS: a `sysctl`), off
/// the interfaces' threads.
pub fn load() -> Option<u8> {
    if let Some(m) = PRETEND.lock().as_ref() {
        return m.load;
    }
    crate::demo::meter::load().or_else(alpaa_connectors::machine::memory_load)
}

/// What a scenario pretends the machine runs (`demo`), read in place of the system: a capture
/// shows the same page on every machine, never the user's own processes.
static PRETEND: Mutex<Option<Machine>> = Mutex::new(None);

pub(crate) fn pretend(machine: Machine) {
    *PRETEND.lock() = Some(machine);
}

/// A look: when, and each process's processor time then.
type Look = (Option<Instant>, HashMap<u32, u64>);

/// The last look. In memory only.
static LAST: LazyLock<Mutex<Look>> = LazyLock::new(Default::default);

/// The share of one processor a process took between two looks `ms` apart, its processor time
/// going from `before` to `now`, in percent. None: no look before, unread, or none apart.
fn share(before: Option<u64>, now: Option<u64>, ms: u64) -> Option<u32> {
    let used = now?.checked_sub(before?)?;
    (ms > 0).then(|| (used * 100 / ms) as u32)
}

/// What the machine runs for the conversations now, each process's share since the last look.
/// Reads the system: off the UI's thread and the engine's own.
pub fn read() -> Machine {
    // Copied: a scenario's pretended machine, a few rows, once a look.
    if let Some(m) = PRETEND.lock().clone() {
        return m;
    }
    // Under the lock from the reading on: two looks at once never measure one against the other.
    let mut last = LAST.lock();
    let read = alpaa_connectors::machine::processes();
    let now = Instant::now();
    // A look too long ago says nothing of now: the page opened again after a while shows no
    // share until its next look, never an average over the time it was closed.
    let apart = last.0.map(|t| now.saturating_duration_since(t));
    let ms = apart
        .filter(|apart| *apart <= STALE)
        .map_or(0, |apart| apart.as_millis() as u64);
    // Allocated: this look's times, kept for the next one (a few dozen processes).
    let mut times = HashMap::new();
    let mut conversations: Vec<Ran> = read
        .into_iter()
        .map(|(id, mut procs)| Ran {
            id,
            // The same order at each look, so that nothing moves under the pointer.
            procs: {
                procs.sort_by_key(|p| p.pid);
                procs
            }
            .into_iter()
            .map(|p| {
                if let Some(ms) = p.cpu_ms {
                    times.insert(p.pid, ms);
                }
                Proc {
                    cpu: share(last.1.get(&p.pid).copied(), p.cpu_ms, ms),
                    pid: p.pid,
                    parent: p.parent,
                    name: p.name,
                    memory: p.memory,
                }
            })
            // Allocated: what the user is shown, once a look.
            .collect(),
        })
        .collect();
    conversations.sort_by(|a, b| a.id.cmp(&b.id));
    // Two looks close together (the window's and the terminal's) keep the older one to measure
    // against: a share over a few milliseconds says nothing.
    if apart.is_none_or(|a| a.as_millis() as u64 >= KEPT_FROM) {
        *last = (Some(now), times);
    }
    Machine {
        conversations,
        load: load(),
    }
}

impl Engine {
    /// What the machine runs for the conversations now (`read`), on the engine's runtime; the
    /// answer comes through the future.
    pub fn machine(&self) -> impl Future<Output = Machine> + Send + 'static {
        let read = self.inner.rt.spawn_blocking(read);
        async move {
            read.await.unwrap_or_else(|e| {
                // Said, then shown as nothing read: the next look tries again.
                tracing::warn!("the agents' processes were not read: {e}");
                Machine::default()
            })
        }
    }

    /// Ends every process conversation `id`'s agents started: its turn stopped first, as a Stop
    /// (so that nothing asks again for the CLI it ends), then all its calls left running (under
    /// Windows, what shows a window stays). Off the caller's thread.
    pub fn end_processes(&self, id: &str) {
        self.stop(id);
        if let Some(m) = PRETEND.lock().as_mut() {
            m.conversations.retain(|r| r.id != id);
            return;
        }
        // Owned: the id outlives this call.
        let id = id.to_string();
        self.inner.rt.spawn_blocking(move || {
            // Under the look's lock: a look meanwhile never shows what is being ended.
            let _look = LAST.lock();
            alpaa_connectors::machine::end_conversation(&id);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A share is the processor time taken between two looks over the time between them; the
    /// first look at a process has none.
    #[test]
    fn a_share_is_the_time_taken_since_the_last_look() {
        assert_eq!(share(None, Some(500), 1_000), None);
        assert_eq!(share(Some(100), Some(600), 1_000), Some(50));
        assert_eq!(
            share(Some(0), Some(3_000), 1_000),
            Some(300),
            "three processors"
        );
        assert_eq!(share(Some(10), Some(5), 1_000), None, "an id used again");
        assert_eq!(share(Some(10), None, 1_000), None, "unread");
        // The machine's memory is said only from `PRESSED` up.
        assert!(said::pressed_line(Some(PRESSED - 1)).is_none());
        assert!(said::pressed_line(Some(PRESSED)).is_some());
        assert!(said::pressed_line(None).is_none());
    }

    /// A conversation being stopped stays so until a read no longer has it, or a second read
    /// still does (started again): it can be stopped again then.
    #[test]
    fn a_stop_is_done_when_a_read_no_longer_has_it_or_twice_does() {
        let ran = |id: &str| Ran {
            id: id.into(),
            procs: Vec::new(),
        };
        let read = Machine {
            conversations: vec![ran("a"), ran("b")],
            load: None,
        };
        let mut ending = HashMap::from([("a".to_string(), 0), ("c".to_string(), 0)]);
        still_ending(&mut ending, &read);
        assert_eq!(ending.keys().collect::<Vec<_>>(), ["a"], "c is done");
        still_ending(&mut ending, &read);
        assert!(ending.is_empty(), "a shown as it is again");
    }

    /// A conversation's processes show as a tree: each under the one that started it, the
    /// first ones those whose parent is not theirs; each once, a loop of parents included.
    #[test]
    fn processes_show_under_the_one_that_started_them() {
        let p = |pid, parent, memory| Proc {
            pid,
            parent,
            name: format!("p{pid}"),
            memory,
            cpu: None,
        };
        let ran = Ran {
            id: "a".into(),
            procs: vec![
                p(30, 20, 1),
                p(10, 1, 2),
                p(20, 10, 4),
                p(40, 1, 8),
                p(21, 10, 16),
                p(50, 51, 32),
                p(51, 50, 64),
            ],
        };
        let rows: Vec<(usize, u32)> = ran.tree().iter().map(|(d, p)| (*d, p.pid)).collect();
        assert_eq!(
            rows,
            [
                (0, 10),
                (1, 20),
                (2, 30),
                (1, 21),
                (0, 40),
                (0, 50),
                (1, 51)
            ]
        );
        assert_eq!(ran.memory(), 127);
    }
}
