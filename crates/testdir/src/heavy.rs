//! The scenarios of a test binary that start processes one after another (git, a fake CLI), a
//! few at once. Under Windows, every process a test binary starts is created under one lock of
//! the standard library: with thirty such scenarios at once, each creation waits for the others,
//! a scenario takes many times what it takes alone, and one that waits for its outcome within a
//! bound (20 s, AGENTS.md §9) misses it on a loaded machine though nothing is wrong. A few at
//! once keep that lock as busy, so the binary takes no longer, and each scenario takes about what
//! it takes alone, whatever the number of threads the machine gives the tests.

use std::sync::{Condvar, Mutex, PoisonError};

/// How many at once: about enough to keep the creation lock busy (a git process spends about a
/// quarter of its life being created), few enough that a scenario seldom waits behind another's
/// process. Measured on the engine's library under other builds: at 8, scenarios still missed
/// their bound when the machine slowed down, at 4 only in the worst spike; 4 costs about 3 s.
const AT_ONCE: usize = 4;

static RUNNING: Mutex<usize> = Mutex::new(0);
static FREED: Condvar = Condvar::new();

/// A place among the heavy scenarios of this process, held until dropped (the test's end, a
/// failure too).
pub struct Heavy(());

/// Waits for a place among the heavy scenarios of this process, then holds it. A scenario takes
/// one before it starts its first process and keeps it to its end.
pub fn heavy() -> Heavy {
    let mut running = RUNNING.lock().unwrap_or_else(PoisonError::into_inner);
    while *running >= AT_ONCE {
        running = FREED.wait(running).unwrap_or_else(PoisonError::into_inner);
    }
    *running += 1;
    Heavy(())
}

impl Drop for Heavy {
    fn drop(&mut self) {
        let mut running = RUNNING.lock().unwrap_or_else(PoisonError::into_inner);
        *running -= 1;
        FREED.notify_one();
    }
}
