//! What is planned, for the screenshots (`planned`): two conversations with wake-ups, one of
//! them paused, the user's own scheduled task and one an agent scheduled.

use alpaa_core::Kind;
use alpaa_memory::NewMsg;

use crate::Engine;
use crate::wake::{Asked, Setter};

pub(super) fn planned(engine: &Engine) {
    let inner = &engine.inner;
    let wake = |id: &str, name: &str, every: &str, text: &str| {
        let asked = Asked {
            name,
            every,
            text,
            runs: None,
            until: None,
        };
        if let Err(why) = inner.set_wake(id, &asked, Setter::Agent) {
            tracing::warn!("a wake-up of the demo is not set: {why:?}");
        }
    };
    let migration = engine.create();
    engine.rename(&migration.id, "Migration vers Postgres".into());
    engine.seed(
        &migration.id,
        vec![
            NewMsg::new(
                Kind::User,
                "Passe la base de SQLite à Postgres, table par table.",
            ),
            NewMsg::new(
                Kind::Agent,
                "Je commence par les tables sans clé étrangère.",
            ),
        ],
    );
    wake(
        &migration.id,
        "point-du-matin",
        "30 9 * * 1-5",
        "Fais le point sur les tables migrées.",
    );
    let schedule = |by: Option<&str>, words: &str| match engine.schedule_words(None, words) {
        Ok(s) => {
            if let Some(by) = by {
                let s = crate::schedules::Schedule {
                    // Owned: the task keeps the conversation that scheduled it.
                    by: Some(by.to_string()),
                    ..s
                };
                engine.remove_schedule(&s.id);
                inner.put_task(s);
                inner.emit_schedules();
            }
        }
        Err(why) => tracing::warn!("a task of the demo is not set: {why}"),
    };
    schedule(None, "chaque jour à 9h trie les issues ouvertes");
    schedule(
        Some(&migration.id),
        "toutes les 6 h vérifie les sauvegardes de la base",
    );
    let ci = engine.create();
    engine.rename(&ci.id, "Surveiller la CI de la boutique".into());
    engine.seed(
        &ci.id,
        vec![
            NewMsg::new(Kind::User, "Surveille la CI jusqu'à ce qu'elle passe."),
            NewMsg::new(
                Kind::Agent,
                "Je regarde la CI toutes les 10 minutes et je corrige ce qui casse.",
            ),
        ],
    );
    wake(&ci.id, "ci", "10m", "Regarde la CI, corrige ce qui échoue.");
    wake(
        &ci.id,
        "point-du-soir",
        "0 18 * * *",
        "Résume la journée de la CI.",
    );
    inner.pause_wake(&ci.id, "point-du-soir", true);
}
