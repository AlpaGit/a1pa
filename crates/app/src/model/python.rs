//! Switching tool sets opens the engine's actual branch, never an optimistic copy.

use std::sync::Arc;

use gpui::{AppContext, Context};

use super::{Change, Model};

impl Model {
    pub fn python_only(&self, id: &str) -> bool {
        self.meta(id).is_some_and(|meta| meta.python_only)
    }

    pub fn continue_with_python(&mut self, python_only: bool, cx: &mut Context<Self>) {
        // Owned by the background request, after the model borrow ends.
        let Some(id) = self.current.clone() else {
            return;
        };
        if self.python_only(&id) == python_only
            || self.python_switches.contains(&id)
            || self.meta(&id).is_none_or(|meta| meta.room.is_some())
        {
            return;
        }
        // The set owns its key while a worker holds the independent request id.
        self.python_switches.insert(id.clone());
        // Shared with the worker; branch creation can touch the disk.
        let engine = Arc::clone(&self.engine);
        // Separate copy: the UI checks where the gesture originated after the worker returns.
        let from = id.clone();
        cx.spawn(async move |this, cx| {
            let made = cx
                .background_spawn(async move {
                    engine.cli_count(&id).await?;
                    engine.continue_with_python(&id, python_only)
                })
                .await;
            let _ = this.update(cx, |m, cx| {
                m.python_switches.remove(&from);
                let Some(meta) = made else {
                    // Owned by the notice until it disappears.
                    cx.emit(Change::Told(
                        alpaa_engine::python::said::failed().to_owned(),
                    ));
                    return;
                };
                // The id is needed after the returned metadata moves into the list.
                let id = meta.id.clone();
                if let Some(old) = m.list.iter_mut().find(|old| old.id == id) {
                    *old = meta;
                } else {
                    m.list.insert(0, meta);
                }
                m.list_rev += 1;
                if m.current.as_deref() == Some(&from) {
                    m.select(&id, cx);
                }
                cx.emit(Change::List);
                cx.notify();
            });
        })
        .detach();
    }

    pub fn python_codex(&self, id: &str) -> bool {
        let pick = self.meta(id).and_then(|meta| meta.pick.as_ref());
        // Only the default pick needs an owned settings snapshot; an explicit one is borrowed.
        let default = pick
            .is_none()
            .then(|| self.engine.config().default_pick)
            .flatten();
        pick.or(default.as_ref()).is_some_and(|pick| {
            self.connectors.iter().any(|connector| {
                connector.config.id == pick.connector
                    && connector.config.kind == alpaa_engine::config::ConnectorKind::ChatgptAccount
            })
        })
    }
}
