//! An issue or a pull request of the folder's forge joined to the draft by its number (`/issue
//! 12`, `alpaa_engine::forge`): read off the UI thread through the forge's CLI, then joined as any
//! text file is, with a line under the composer while it is read, or why it could not be.

use alpaa_engine::clip::Clip;
use alpaa_engine::forge::said;
use gpui::Context;

use super::{Change, Model};

impl Model {
    /// Issue or pull request `number` of the first folder's forge, joined to the shown
    /// conversation's draft.
    pub fn join_forge_item(&mut self, number: u64, cx: &mut Context<Model>) {
        // Copied: the task names the conversation it reads for.
        let Some(here) = self.current.clone() else {
            return;
        };
        let Some(folder) = self.folders().into_iter().next() else {
            // Copied: the line keeps the conversation it is about.
            self.forge_said = Some((here, said::forge_no_folder().to_string()));
            cx.notify();
            return;
        };
        // Counted as a file on its way, so a send waits for it (no chip shows for it).
        // Copied: the count's key; the task keeps its own.
        *self.joining.entry(here.clone()).or_default() += 1;
        // Allocated: the line while it is read; copied, the conversation it is about.
        let reading = said::forge_reading().replace("{n}", &number.to_string());
        self.forge_said = Some((here.clone(), reading));
        cx.notify();
        // Shared with the task that reads it.
        let engine = std::sync::Arc::clone(&self.engine);
        cx.spawn(async move |this, cx| {
            let read = engine.forge_item(folder, number).await;
            this.update(cx, |m, cx| {
                if let Some(left) = m.joining.get_mut(&here) {
                    *left = left.saturating_sub(1);
                    if *left == 0 {
                        m.joining.remove(&here);
                    }
                }
                match read {
                    Ok((name, text)) => {
                        // Its own line goes; another conversation's read keeps its own.
                        if m.forge_said.as_ref().is_some_and(|(of, _)| *of == here) {
                            m.forge_said = None;
                        }
                        m.join_in(Some(here), vec![Clip::Excerpt { name, text }], cx);
                    }
                    // Why not, under the composer; a send held for it is told.
                    Err(e) => {
                        // Copied: the line keeps one, the event names the other.
                        m.forge_said = Some((here.clone(), said::error(&e)));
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
