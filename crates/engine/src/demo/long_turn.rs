//! A long coding turn arriving after the window opened, for native frame-time measurements.
//! Unlike imported history this exercises the live turn's layout, with no network or CLI.

use std::sync::Arc;
use std::time::Duration;

use alpaa_core::Kind;
use alpaa_memory::NewMsg;

use crate::{Began, Engine, EngineEvent, TurnState};

pub(super) fn seed(engine: &Engine) {
    let meta = engine.create();
    engine.rename(&meta.id, "Long tour de développement".into());
    engine.seed(
        &meta.id,
        vec![NewMsg::new(Kind::Agent, "Le banc est prêt.")],
    );
    // Shared with the delayed fixture task; the UI must have opened before its turn arrives.
    let inner = Arc::clone(&engine.inner);
    // The task owns `inner`; cloning the runtime handle releases the borrow before moving it.
    inner.rt.clone().spawn(async move {
        tokio::time::sleep(Duration::from_secs(1)).await;
        let Some(chat) = inner.chat(&meta.id).await else { return };
        let first = chat.mem.count();
        // Owned once for the fixture: independent replies and tools in one long turn, not a
        // single huge paragraph or hundreds of unrelated historical turns.
        let mut messages = vec![NewMsg::new(Kind::User, "Vérifie chaque module et garde les résultats dans le fil.")];
        for n in 0..100 {
            // Owned fixture input: each tool names a distinct file without a real read.
            messages.push(NewMsg::new(Kind::Tool, format!("Read {{\"file_path\":\"src/module_{n}.rs\"}}")));
            messages.push(NewMsg::new(Kind::Echo, "Le module compile, les appels restent compatibles."));
            // Allocated only for the fixture: enough wrapped text to make an unvirtualized
            // live turn expensive without needing a real account or a model response.
            let detail = "Les entrées sont validées avant le traitement. Le travail lourd reste hors du fil de l'interface. Les erreurs conservent le contexte utile et la reprise garde le brouillon.\n\n".repeat(10);
            messages.push(NewMsg::new(Kind::Agent, format!("## Module {n}\n\n{detail}")));
        }
        match chat.mem.push(messages) {
            Ok(roots) => {
                // The Logged event owns its id; Turn still needs the original immediately after.
                inner.emit(EngineEvent::Logged { id: meta.id.clone(), roots });
                inner.emit(EngineEvent::Turn {
                    id: meta.id,
                    state: TurnState::Running,
                    began: Some(Began { at: crate::conversations::now_ms(), opener: Some(first) }),
                });
            }
            Err(error) => tracing::error!("long turn fixture: {error}"),
        }
    });
}
