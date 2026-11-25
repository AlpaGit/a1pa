//! The engine lets its data folder go: at a quit, or for another a1pa process (a window that
//! takes over, a client taking the place of a host that quits). Nothing is lost on the way
//! (AGENTS.md §3): every turn stops where it is, and what it wrote is logged; messages waiting
//! for their answer (a usage limit, an outage, behind the turn) are kept for the next engine,
//! which asks them (`waits`); messages sent and not logged yet join the queue on disk, which the
//! next engine sends. Nothing new starts meanwhile.

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use crate::chat::Chat;
use crate::{Engine, Inner, import};

/// How long turns and messages being logged get to end; past it, the files are written all the
/// same (what was still under way is cut).
const TURNS_END: Duration = Duration::from_secs(3);
/// How long the calls' scratch folders get to go at a quit (`scratch_settled`): the calls just
/// stopped end in a few milliseconds; one still held goes a moment later.
pub(crate) const SCRATCH_END: Duration = Duration::from_secs(1);

impl Engine {
    /// Stops every turn and memory, and writes the settings and drafts not written yet: at quit,
    /// the only time it waits for the disk (what was typed last is never lost).
    pub fn shutdown(&self) {
        self.inner.leave();
        for chat in self.inner.chats.lock().values() {
            chat.mem.stop();
        }
        self.inner.cli_agents_leave();
        self.inner.saver.flush();
        self.inner.tally.close();
        self.inner.search.close();
        // The summaries just stopped take their calls' scratch folders with them before the
        // process goes (killed with it, they would wait for the next start's repair).
        alpaa_connectors::scratch_settled(SCRATCH_END);
    }

    /// Writes now, on the caller's thread, what waits to be written (the settings, the metas,
    /// the drafts), the engine running on: a scripted run's end, after which the tool that ran
    /// it may stop the process at once (`tools/screenshot.ps1`).
    pub fn write_pending(&self) {
        self.inner.saver.flush();
    }

    /// Lets the data folder go for another a1pa process: as at a quit, and every memory is
    /// closed. Waits for that: a few seconds at most.
    pub(crate) fn hand_over(&self) {
        self.inner.leave();
        let chats: Vec<Arc<Chat>> = self.inner.chats.lock().drain().map(|(_, c)| c).collect();
        let (tx, rx) = std::sync::mpsc::channel();
        self.inner.rt.spawn(async move {
            futures::future::join_all(chats.iter().map(|c| c.mem.close())).await;
            let _ = tx.send(());
        });
        if rx.recv_timeout(TURNS_END).is_err() {
            tracing::warn!("handover: memories still closing");
        }
        self.inner.cli_agents_leave();
        self.inner.saver.flush();
        self.inner.tally.close();
        self.inner.search.close();
    }
}

impl Inner {
    /// Whether the engine lets the folder go: no turn starts, no queue is sent, a message not
    /// logged yet joins the queue on disk.
    pub(crate) fn leaving(&self) -> bool {
        self.leaving.load(Ordering::SeqCst)
    }

    /// Every turn and wake-up stops; once they ended (and the messages being logged went to
    /// the queue), what waits for an answer is kept for the next engine.
    fn leave(self: &Arc<Self>) {
        self.leaving.store(true, Ordering::SeqCst);
        self.halt_all();
        // The worker saves MP4 streams, then asks Chromium to flush its owned profile before
        // process cleanup. Both network waits and child polling run on the engine runtime.
        self.browser_finish_recordings();
        // A turn stopped logs what it wrote before its memory closes; a message being logged
        // goes to the queue instead.
        let start = Instant::now();
        // A sync's integration until it is recorded, its giving up, end too: what git leaves is
        // then known to the next start.
        while start.elapsed() < TURNS_END && (self.under_way() || self.git.in_critical()) {
            std::thread::sleep(Duration::from_millis(10));
        }
        // Copied: the ids, out of the chats' lock, for the waits kept.
        let left: Vec<(String, Vec<crate::chat::Range>)> = self
            .chats
            .lock()
            .values()
            .map(|c| (c.id.clone(), std::mem::take(&mut c.st.lock().wait)))
            .collect();
        self.waits.keep(left, &self.saver);
    }

    /// What works stops where it is, at once, without waiting for it: the turns, the
    /// wake-ups, the commands the user runs, an import (`leave`, `let_go`).
    fn halt_all(self: &Arc<Self>) {
        self.python.stop_all(&self.rt);
        // The commands the user runs stop, their ends kept in the metas (`bang`).
        self.shells.leave(self);
        for chat in self.chats.lock().values() {
            let mut st = chat.st.lock();
            if let Some(halt) = &st.halt {
                halt.cancel();
            }
            if let Some(wake) = st.wake.take() {
                wake.cancel();
            }
            // Approvals of a cut turn asked again stay on disk for the next engine to ask.
            if let Some(asking) = st.asking.take() {
                asking.abort();
            }
            drop(st);
            // A goal's reviewer stops: the next engine reviews when it opens the conversation.
            self.goal_leave(chat);
        }
        // An import under way stops where it is; it goes on at the next start.
        import::halt(self);
    }

    /// A turn still running, or a message still being logged.
    fn under_way(&self) -> bool {
        !self.lanes.lock().is_empty() || self.chats.lock().values().any(|c| c.st.lock().busy)
    }

    /// A test's engine let go (`Engine`'s drop, on a runtime not its own): what works stops
    /// without being waited for, what the saver holds is written, then nothing more, and every
    /// file it holds is let go, before the test's temporary folder goes. Its tasks live on with
    /// that runtime, which ends after the folder: a late write made the folder again, a file
    /// still open kept it. What a turn stopped here logs fails (its memory is closed) and is
    /// tried again while that runtime lives (`turns::log_entries`). Not waited for: a
    /// conversation being opened at that moment, which may still make its folder (never seen).
    pub(crate) fn let_go(self: &Arc<Self>) {
        // No conversation opens any more, and none being opened is kept (`chat`).
        self.leaving.store(true, Ordering::SeqCst);
        self.halt_all();
        // Under the map's lock, as `Engine::shutdown` stops them: never taken the other way.
        for chat in self.chats.lock().values() {
            chat.mem.let_go();
        }
        // The CLIs' subagents' threads held, written now; one that ends later is not.
        self.cli_agents_leave();
        self.saver.close();
        self.tally.close();
        self.search.let_go();
    }
}
