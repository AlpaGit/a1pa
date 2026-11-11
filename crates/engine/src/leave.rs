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

impl Engine {
    /// Stops every turn and memory, and writes the settings and drafts not written yet: at quit,
    /// the only time it waits for the disk (what was typed last is never lost).
    pub fn shutdown(&self) {
        self.inner.leave();
        for chat in self.inner.chats.lock().values() {
            chat.mem.stop();
        }
        self.inner.saver.flush();
        self.inner.tally.close();
        self.inner.search.close();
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
        // A turn stopped logs what it wrote before its memory closes; a message being logged
        // goes to the queue instead.
        let start = Instant::now();
        while start.elapsed() < TURNS_END && self.under_way() {
            std::thread::sleep(Duration::from_millis(10));
        }
        let left: Vec<(String, Vec<crate::chat::Range>)> = self
            .chats
            .lock()
            .values()
            .map(|c| (c.id.clone(), std::mem::take(&mut c.st.lock().wait)))
            .collect();
        self.waits.keep(left, &self.saver);
    }

    /// A turn still running, or a message still being logged.
    fn under_way(&self) -> bool {
        !self.lanes.lock().is_empty() || self.chats.lock().values().any(|c| c.st.lock().busy)
    }
}
