//! A fork of a conversation (`alpaa_engine::fork`): made by the engine off the window's thread,
//! then opened by the workspace with its Undo (`Change::Forked`).

use std::sync::Arc;

use gpui::{AppContext, Context};

use super::{Change, Model};

impl Model {
    /// Conversation `id` forked through message `through` (None: as it stands).
    pub fn fork(&mut self, id: &str, through: Option<u64>, cx: &mut Context<Self>) {
        if self.meta(id).is_none_or(|m| m.room.is_some()) {
            return;
        }
        // Shared with the worker: the fork reads the original's journal, off the window's thread.
        let engine = Arc::clone(&self.engine);
        // Owned by the worker, and by the notice that offers the original back.
        let (id, from) = (id.to_string(), id.to_string());
        cx.spawn(async move |this, cx| {
            let made = cx
                .background_spawn(async move { engine.fork(&id, through).await })
                .await;
            let _ = this.update(cx, |m, cx| {
                let Some(meta) = made else {
                    // Owned by the notice until it goes.
                    cx.emit(Change::Told(
                        alpaa_engine::fork::said::fork_failed().to_owned(),
                    ));
                    return;
                };
                // The id is needed after the meta moves into the list.
                let id = meta.id.clone();
                m.upsert_front(meta);
                cx.emit(Change::List);
                cx.emit(Change::Forked { id, from });
                cx.notify();
            });
        })
        .detach();
    }
}
