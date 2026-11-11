//! Context from another conversation joined to the draft (`alpaa_engine::plus::context`): read
//! off the UI thread, then joined as any text file is (`files`), with a line under the composer
//! while it is read, and one when that conversation has nothing summarized yet.

use alpaa_engine::clip::Clip;
use alpaa_engine::plus::context::Shape;
use gpui::Context;

use super::{Change, Model};

impl Model {
    /// Conversation `from`'s memory, in `shape`, joined to the shown conversation's draft; with
    /// none shown, a new conversation is made at once (what is typed goes with it), so the
    /// context lands there whatever is shown by the time it is read.
    pub fn join_context(&mut self, from: &str, shape: Shape, cx: &mut Context<Model>) {
        // Copied: the task names the conversation it reads for.
        let here = match self.current.clone() {
            Some(id) => id,
            None => self.new_conversation(cx),
        };
        // Counted as a file on its way, so a send waits for it (no chip shows for it).
        // Copied: the count's key; the task keeps its own.
        *self.joining.entry(here.clone()).or_default() += 1;
        // Copied: the line under the composer names its conversation.
        self.context_reading = Some(here.clone());
        self.context_empty = None;
        cx.notify();
        let read = self.engine.context(from, shape);
        cx.spawn(async move |this, cx| {
            let taken = read.await;
            this.update(cx, |m, cx| {
                m.context_reading = None;
                if let Some(left) = m.joining.get_mut(&here) {
                    *left = left.saturating_sub(1);
                    if *left == 0 {
                        m.joining.remove(&here);
                    }
                }
                match taken {
                    // A text file like any other.
                    Some(t) => {
                        let clips = vec![Clip::Excerpt {
                            name: t.name,
                            text: t.text,
                        }];
                        m.join_in(Some(here), clips, cx)
                    }
                    // Nothing to take: the line says so, and a send held for it is told (it
                    // stays in the field, as when the editor's selection does not come).
                    None => {
                        // Copied: the line keeps one, the event names the other.
                        m.context_empty = Some(here.clone());
                        cx.emit(Change::Files(here));
                        cx.notify();
                    }
                }
            })
            .ok();
        })
        .detach();
    }
}
