//! The scratch folders the CLIs' calls leave in the system's temporary folder when their
//! process ends in the middle of one (killed, a crash): removed in the background once a front
//! end hosts the engine (`alpaa_connectors::tidy_scratch`, which knows them by their names).

use crate::Engine;

impl Engine {
    /// Removes, off the caller and once per process, the scratch folders of a1pa's processes
    /// now ended; logged. A scenario, a scripted run or a capture leaves the machine's folders
    /// alone.
    pub fn tidy_scratch(&self) {
        if self.inner.pretend.get().is_some() || crate::editors::scripted() {
            return;
        }
        self.inner.rt.spawn_blocking(alpaa_connectors::tidy_scratch);
    }
}
