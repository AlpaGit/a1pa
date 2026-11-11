//! The folders the user last worked in with a CLI, offered on the empty state of a conversation
//! without a folder (`alpaa_engine::import::worked`): read off the UI thread once the first frame
//! is on its way, and again when the window comes back (at most once a minute).

use gpui::Context;

use super::Model;

impl Model {
    /// Reads the folders worked in again; the empty state redraws only when they change.
    pub fn look_for_worked(&mut self, cx: &mut Context<Model>) {
        let read = cx
            .background_executor()
            .spawn(async { alpaa_engine::import::worked::worked_here() });
        self.worked_task = Some(cx.spawn(async move |this, cx| {
            let found = read.await;
            let _ = this.update(cx, |m, cx| {
                // The same folders in another order keep the order shown: nothing moves under
                // the pointer of a user coming back to the window (AGENTS.md §3.5).
                let same = m.worked_in.len() == found.len()
                    && found.iter().all(|f| m.worked_in.contains(f));
                if !same {
                    m.worked_in = found;
                    cx.notify();
                }
            });
        }));
    }
}
