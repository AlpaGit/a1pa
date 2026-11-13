//! The agent's own list in a turn at work, for the screenshots (`todos`): its steps checked as it
//! goes, one at work; `todos-writing`: the same while its reply is being written.

use alpaa_core::{Kind, Todo, TodoState};
use alpaa_memory::NewMsg;

use crate::Engine;

pub(super) fn todos(engine: &Engine, writing: bool) {
    let meta = engine.create();
    engine.rename(&meta.id, "Séparer la facturation".into());
    engine.seed(
        &meta.id,
        vec![
            NewMsg::new(
                Kind::User,
                "Sors la logique de facturation du module de paiement, sans changer son API.",
            ),
            NewMsg::new(Kind::Tool, r#"Read {"file_path":"src/payment.rs"}"#),
            NewMsg::new(
                Kind::Echo,
                "pub fn pay(order: &Order) -> Result<Receipt> {}",
            ),
        ],
    );
    let now = crate::conversations::now_ms();
    engine.inner.emit(crate::EngineEvent::Turn {
        // Copied: the event owns the id.
        id: meta.id.clone(),
        state: crate::TurnState::Running,
        began: Some(crate::Began {
            at: now - 48_000,
            opener: Some(0),
        }),
    });
    let step = |text: &str, state| Todo {
        text: text.into(),
        state,
        doing: None,
    };
    engine.inner.emit(crate::EngineEvent::Todos {
        // Copied: the event owns the id.
        id: meta.id.clone(),
        todos: vec![
            step("Lire le module de paiement", TodoState::Done),
            // The step at work in its words at work, as Claude Code gives them.
            Todo {
                doing: Some("Extraction de la facturation dans src/billing.rs".into()),
                ..step(
                    "Sortir la facturation dans src/billing.rs",
                    TodoState::Doing,
                )
            },
            step(
                "Garder l'API publique de pay telle quelle",
                TodoState::Pending,
            ),
            step(
                "Mettre à jour les tests et lancer la suite",
                TodoState::Pending,
            ),
        ],
    });
    if writing {
        // Once the conversation shows: words told before it opens wait for the next ones.
        // Shared: the engine outlives the scenario's call, its thread tells the words later.
        let inner = std::sync::Arc::clone(&engine.inner);
        let id = meta.id;
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(1500));
            inner.emit(crate::EngineEvent::Delta {
                id,
                thought: false,
                text: "La facturation part dans `src/billing.rs` : `pay` garde sa signature \
                       et appelle `billing::invoice`.\n\n"
                    .into(),
            });
        });
    }
}
