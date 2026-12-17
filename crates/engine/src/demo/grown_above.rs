//! A turn whose steps grow above the view: an edit's result comes once the reply under it has
//! pushed the steps out of view, and the edit's lines show under its call. For the capture of a
//! wheel turned up from the end, which must move the view by the notch and no more.

use std::sync::Arc;
use std::time::Duration;

use alpaa_core::Kind;
use alpaa_memory::NewMsg;

use crate::{Began, Engine, EngineEvent, TurnState};

pub(super) fn seed(engine: &Engine) {
    let meta = engine.create();
    engine.rename(&meta.id, "Étapes qui grandissent".into());
    // Owned once for the fixture: an edit of forty lines, its result still to come.
    let old: String = (0..40).map(|n| format!("let a{n} = {n};\\n")).collect();
    let new: String = (0..40).map(|n| format!("let b{n} = {n};\\n")).collect();
    let edit =
        format!(r#"Edit {{"file_path":"src/lib.rs","old_string":"{old}","new_string":"{new}"}}"#);
    // Allocated only for the fixture: a reply tall enough to push the steps out of view.
    let reply = "Le fichier est en cours de modification, je vérifie la suite.\n\n".repeat(30);
    engine.seed(
        &meta.id,
        vec![
            NewMsg::new(Kind::User, "Renomme les variables."),
            NewMsg::new(Kind::Tool, edit),
            NewMsg::new(Kind::Agent, reply),
        ],
    );
    // Shared with the delayed fixture task; the window must have drawn the end first.
    let inner = Arc::clone(&engine.inner);
    // The task owns `inner`; cloning the runtime handle releases the borrow before moving it.
    inner.rt.clone().spawn(async move {
        let Some(chat) = inner.chat(&meta.id).await else {
            return;
        };
        let first = chat.mem.count();
        inner.emit(EngineEvent::Turn {
            id: meta.id.clone(),
            state: TurnState::Running,
            began: Some(Began {
                at: crate::conversations::now_ms(),
                opener: first.checked_sub(3),
            }),
        });
        tokio::time::sleep(Duration::from_millis(1500)).await;
        match chat
            .mem
            .push(vec![NewMsg::new(Kind::Echo, "The file has been updated.")])
        {
            // The Logged event owns its id.
            Ok(roots) => inner.emit(EngineEvent::Logged {
                id: meta.id.clone(),
                roots,
            }),
            Err(error) => tracing::error!("grown above fixture: {error}"),
        }
    });
}
