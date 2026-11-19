//! "Always" on an answer to the agent's question (`alpaa_engine::questions::always`): the rule
//! written off the window's thread, then said by the notice, which offers it back.

use alpaa_engine::questions::said;
use gpui::Context;

use super::{Change, Model};

impl Model {
    /// Whether conversation `id`'s agent's questions take their recommended choice at once (Auto
    /// decisions): the conversation's choice, else the settings'.
    pub fn auto_answers(&self, id: &str) -> bool {
        self.meta(id)
            .and_then(|m| m.auto_answers)
            .unwrap_or_else(|| self.engine.auto_answers_setting())
    }

    /// Writes the answer to question `k` of set `n` of conversation `id` as a rule in its folder's
    /// instructions file.
    pub fn always(&mut self, id: &str, n: u32, k: usize, cx: &mut Context<Model>) {
        let written = self.engine.always(id, n, k);
        cx.spawn(async move |this, cx| {
            let written = written.await;
            this.update(cx, |_, cx| {
                if let Some(text) = said::always_said(&written) {
                    cx.emit(Change::Always {
                        said: text,
                        // Boxed: the notice keeps it for its Undo.
                        rule: written.ok().map(Box::new),
                    });
                }
            })
            .ok();
        })
        .detach();
    }

    /// The notice's Undo of "Always": the rule taken back out of its file.
    /// Said by the notice when the rule was no longer there (the user changed the file).
    pub fn always_undo(
        &mut self,
        rule: alpaa_engine::questions::always::Rule,
        cx: &mut Context<Model>,
    ) {
        let undone = self.engine.always_undo(rule);
        cx.spawn(async move |this, cx| {
            if undone.await {
                return;
            }
            this.update(cx, |_, cx| {
                cx.emit(Change::Always {
                    said: said::decisions_always_gone().into(),
                    rule: None,
                });
            })
            .ok();
        })
        .detach();
    }
}
