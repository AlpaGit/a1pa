//! Conversations that launch conversations, for the screenshots (`subchats`): a parent that
//! started two children, the report of one that finished and of one that waits for an approval;
//! and a child, its task from its parent first. `child`: the child is the one shown. `states`:
//! two more children, and each one doing something else (at work, failed, waiting for an
//! approval), for the track's line and menu.

use alpaa_core::Kind;
use alpaa_memory::NewMsg;

use crate::Engine;
use crate::subchats::prompt;

/// Nested branches and secondary labels exercise the sidebar's connector geometry without accounts.
pub(super) fn tree_layout(engine: &Engine) {
    subchats(engine, false, false);
    // Owned metadata snapshots and ids let the fixture add descendants after releasing the list lock.
    let Some(mut parent) = engine
        .conversations()
        .into_iter()
        .find(|m| m.launched_by.is_some())
    else {
        return;
    };
    for depth in 1..=5 {
        let child = engine.create();
        engine.rename(&child.id, format!("Sous-agent niveau {depth}"));
        engine.inner.convs.lock().update(&child.id, |m| {
            m.launched_by = Some(parent.id.clone());
            if depth == 1 {
                // Owned fixture facts make a secondary branch label without running git.
                m.copy = Some(crate::copies::WorkCopy {
                    repo: std::path::PathBuf::from("demo"),
                    path: std::path::PathBuf::from("demo-copy"),
                    branch: "a1pa/interface".into(),
                    ..Default::default()
                });
            }
        });
        parent = child;
    }
    engine.inner.emit_conversations();
}

pub(super) fn subchats(engine: &Engine, child: bool, states: bool) {
    let review = engine.create();
    let migrate = engine.create();
    let parent = engine.create();
    let (p, r, m) = (parent.id.as_str(), review.id.as_str(), migrate.id.as_str());
    engine.rename(p, "Plan de migration".into());
    if states {
        engine.set_subagents(
            p,
            Some(crate::subchats::limits::Limits {
                total: std::num::NonZeroU32::new(3),
                each: std::num::NonZeroU32::new(3),
                a1pa_only: true,
            }),
        );
    }
    engine.rename(r, "Revue du parser".into());
    engine.rename(m, "Migration de la base".into());
    engine
        .inner
        .convs
        .lock()
        .update(r, |x| x.launched_by = Some(p.into()));
    engine
        .inner
        .convs
        .lock()
        .update(m, |x| x.launched_by = Some(p.into()));
    let task = |words: &str| {
        NewMsg::new(
            Kind::Work,
            prompt::task("Plan de migration", p, words, None),
        )
    };
    let review_task = "Relis `src/parse.rs` et dis-moi ce qui casserait si la grammaire passait en v2. Ne modifie rien.";
    let review_reply = "Trois points casseraient :\n\n- `parse_header` suppose une seule version ;\n- les tests de `tests/grammar.rs` figent les messages d'erreur ;\n- `Token::Arrow` change de sens en v2.\n\nLe reste passe tel quel.";
    engine.seed(
        r,
        vec![
            task(review_task),
            NewMsg::new(Kind::Tool, r#"Read {"file_path":"src/parse.rs"}"#),
            NewMsg::new(Kind::Echo, "pub fn parse_header(s: &str) {}"),
            NewMsg::new(Kind::Tool, r#"Read {"file_path":"tests/grammar.rs"}"#),
            NewMsg::new(Kind::Echo, "#[test] fn errors() {}"),
            NewMsg::new(Kind::Agent, review_reply),
        ],
    );
    engine.seed(
        m,
        vec![
            task(
                "Écris la migration de la table `users` vers le nouveau schéma, puis lance-la.",
            ),
            NewMsg::new(
                Kind::Tool,
                r#"Write {"file_path":"migrations/0042_users.sql","content":"ALTER TABLE users ADD COLUMN locale TEXT;"}"#,
            ),
            NewMsg::new(Kind::Echo, "File created successfully."),
        ],
    );
    let start = |title: &str, task: &str| {
        // Allocated: the call as a coding agent logs it.
        NewMsg::new(
            Kind::Tool,
            format!(
                "start_chat {}",
                serde_json::json!({ "title": title, "task": task })
            ),
        )
    };
    engine.seed(
        p,
        vec![
            NewMsg::new(
                Kind::User,
                "Lance une revue du parser et la migration de la base en parallèle, puis fais-moi le point.",
            ),
            start("Revue du parser", review_task),
            NewMsg::new(Kind::Echo, prompt::started(r, "Revue du parser", "claude", "opus")),
            start("Migration de la base", "Écris la migration de la table `users`."),
            NewMsg::new(Kind::Echo, prompt::started(m, "Migration de la base", "codex", "gpt-6")),
            NewMsg::new(
                Kind::Agent,
                "Deux conversations travaillent : « Revue du parser » et « Migration de la base ». Je reviens vers toi quand elles ont fini.",
            ),
            NewMsg::new(
                Kind::Work,
                prompt::finished("Revue du parser", r, review_reply),
            ),
            NewMsg::new(
                Kind::Work,
                prompt::waits(
                    "Migration de la base",
                    m,
                    "Bash: sqlx migrate run --source migrations",
                ),
            ),
            NewMsg::new(
                Kind::Agent,
                "La revue est faite : trois points casseraient en v2 (`parse_header`, les messages d'erreur figés des tests, `Token::Arrow`). La migration attend ton accord pour lancer `sqlx migrate run`.",
            ),
        ],
    );
    if states {
        more_states(engine, p, m);
    }
    // The one shown is the most recent of the list: the parent, or the child that finished.
    let now = crate::conversations::now_ms();
    let shown = if child { r } else { p };
    for (k, id) in [m, r, p, shown].into_iter().enumerate() {
        engine
            .inner
            .convs
            .lock()
            .update(id, |x| x.updated = now + k as i64);
    }
    engine.inner.emit_conversations();
}

/// Two more children of `p`, one at work and one failed (its account signed out), and child
/// `waits` waiting for an approval: the events a call would send.
fn more_states(engine: &Engine, p: &str, waits: &str) {
    // A second level exercises the sidebar's immediate parent, not just its top-level owner.
    let grandchild = engine.create();
    engine.rename(&grandchild.id, "Vérification du schéma".into());
    engine.inner.convs.lock().update(&grandchild.id, |m| {
        // Owned: the scenario's child keeps its launcher beyond this borrowed id.
        m.launched_by = Some(waits.to_string());
    });
    engine.seed(
        &grandchild.id,
        vec![NewMsg::new(
            Kind::Agent,
            "Les contraintes du schéma sont cohérentes.",
        )],
    );
    // Owned: the two ids the events name, once for the demo.
    let mut kids = Vec::new();
    for (title, task) in [
        (
            "Tests de charge",
            "Lance les tests de charge sur la préproduction.",
        ),
        (
            "Documentation de l'API",
            "Mets à jour la documentation de l'API.",
        ),
    ] {
        let kid = engine.create();
        engine.rename(&kid.id, title.into());
        engine
            .inner
            .convs
            .lock()
            .update(&kid.id, |x| x.launched_by = Some(p.into()));
        engine.seed(
            &kid.id,
            vec![NewMsg::new(
                Kind::Work,
                prompt::task("Plan de migration", p, task, None),
            )],
        );
        kids.push(kid.id);
    }
    engine.inner.emit(crate::EngineEvent::Failure {
        // Copied: the event owns the id.
        id: kids[0].clone(),
        failure: crate::Failure {
            kind: crate::FailureKind::Auth,
            text: "Please run /login.".into(),
            connector: None,
            folder: None,
        },
    });
    engine.inner.emit(crate::EngineEvent::Turn {
        // Copied: as above.
        id: kids[1].clone(),
        state: crate::TurnState::Running,
        began: None,
    });
    // Told to the interfaces only: the seeded thread holds its report already.
    let _ = engine.inner.events.send(crate::EngineEvent::Approval {
        id: waits.into(),
        approval: alpaa_core::Approval {
            id: "demo-track".into(),
            need: alpaa_core::Need::Command,
            tool: "Bash".into(),
            what: "sqlx migrate run --source migrations".into(),
            why: None,
            input: serde_json::Value::Null,
            covers: Default::default(),
        },
    });
}
