//! a1pa's own review of a turn's work, for the screenshots (`review`): a turn that changed a file
//! and ran the tests, the reviewer's report as one quiet line ("Relu par Sonnet 5.5 : 2 points")
//! and the turn that answers it; the reviewer itself in the conversation's track. `working`: a
//! second review at work in the track, after the answer.

use alpaa_core::{Kind, Mode};
use alpaa_memory::NewMsg;

use crate::Engine;
use crate::subchats::prompt;

const TITLE: &str = "Parser vide";
const ASKED: &str = "Fais accepter une entrée vide à `parse`, avec un test.";
const FINDINGS: &str = "1. **src/parse.rs:14** Une entrée faite seulement d'espaces renvoie encore `Err(Empty)` : `trim()` avant le test.\n2. **tests/parse.rs:31** Le test vérifie `is_ok()` mais pas que l'`Ast` est vide.";

pub(super) fn reviewed(engine: &Engine, working: bool) {
    // The folder it works in: its name shows over the composer.
    let parent = engine.create_in(vec![std::path::PathBuf::from("D:\\work\\parser")]);
    let p = parent.id.as_str();
    engine.rename(p, TITLE.into());
    let reviewer = engine.create_in(vec![std::path::PathBuf::from("D:\\work\\parser")]);
    let r = reviewer.id.as_str();
    engine.rename(r, format!("Relecture : {TITLE}"));
    engine.inner.convs.lock().update(r, |m| {
        // Owned: the reviewer reports to the conversation it reviews.
        m.launched_by = Some(p.into());
        m.mode = Some(Mode::Plan);
        m.review = Some(false);
        m.reviewer = true;
        // Its review given, it left the track for the settled ones.
        m.settled = true;
    });
    engine.seed(
        r,
        vec![
            NewMsg::new(
                Kind::Work,
                prompt::task(
                    TITLE,
                    p,
                    "Review, adversarially, the work of the turn below.",
                    None,
                ),
            ),
            NewMsg::new(Kind::Tool, r#"Read {"file_path":"src/parse.rs"}"#),
            NewMsg::new(Kind::Echo, "pub fn parse(s: &str) -> Result<Ast, Error> {}"),
            NewMsg::new(Kind::Agent, FINDINGS),
        ],
    );
    let edit = |path: &str, old: &str, new: &str| {
        // Allocated: the call as a coding agent logs it.
        NewMsg::new(
            Kind::Tool,
            format!(
                "Edit {}",
                serde_json::json!({ "file_path": path, "old_string": old, "new_string": new })
            ),
        )
    };
    let mut thread = vec![
        NewMsg::new(Kind::User, ASKED),
        edit(
            "src/parse.rs",
            "if s.is_empty() {\n    return Err(Empty);\n}",
            "if s.is_empty() {\n    return Ok(Ast::default());\n}",
        ),
        NewMsg::new(Kind::Echo, "The file src/parse.rs has been updated."),
        NewMsg::new(Kind::Tool, r#"Bash {"command":"cargo test"}"#),
        NewMsg::new(Kind::Echo, "test result: ok. 43 passed"),
        NewMsg::new(
            Kind::Agent,
            "C'est fait : une entrée vide donne un `Ast` vide, et les 43 tests passent.",
        ),
        NewMsg::new(
            Kind::Work,
            prompt::reviewed(
                &format!("Relecture : {TITLE}"),
                r,
                "Sonnet 5.5",
                Some(2),
                FINDINGS,
            ),
        ),
        edit("src/parse.rs", "if s.is_empty()", "if s.trim().is_empty()"),
        NewMsg::new(Kind::Echo, "The file src/parse.rs has been updated."),
        edit(
            "tests/parse.rs",
            "assert!(parse(\"\").is_ok());",
            "assert_eq!(parse(\"\"), Ok(Ast::default()));",
        ),
        NewMsg::new(Kind::Echo, "The file tests/parse.rs has been updated."),
        NewMsg::new(Kind::Tool, r#"Bash {"command":"cargo test"}"#),
        NewMsg::new(Kind::Echo, "test result: ok. 43 passed"),
        NewMsg::new(
            Kind::Agent,
            "Les deux points sont corrigés : une entrée faite d'espaces donne aussi un `Ast` vide, et le test compare l'`Ast` lui-même. Les 43 tests passent.",
        ),
    ];
    if working {
        thread.push(NewMsg::new(
            Kind::User,
            "Ajoute aussi un test pour une entrée d'un seul retour à la ligne.",
        ));
        thread.push(edit("tests/parse.rs", "}\n", "}\n\n#[test]\nfn newline() {\n    assert_eq!(parse(\"\\n\"), Ok(Ast::default()));\n}\n"));
        thread.push(NewMsg::new(
            Kind::Echo,
            "The file tests/parse.rs has been updated.",
        ));
        thread.push(NewMsg::new(Kind::Agent, "Ajouté : `newline` passe."));
    }
    engine.seed(p, thread);
    if working {
        let again = engine.create_in(vec![std::path::PathBuf::from("D:\\work\\parser")]);
        engine.rename(&again.id, format!("Relecture : {TITLE}"));
        engine.inner.convs.lock().update(&again.id, |m| {
            // Owned: as above.
            m.launched_by = Some(p.into());
            m.mode = Some(Mode::Plan);
            m.review = Some(false);
            m.reviewer = true;
        });
        engine.seed(
            &again.id,
            vec![NewMsg::new(
                Kind::Work,
                prompt::task(
                    TITLE,
                    p,
                    "Review, adversarially, the work of the turn below.",
                    None,
                ),
            )],
        );
        engine.inner.emit(crate::EngineEvent::Turn {
            // Copied: the event owns the id.
            id: again.id.clone(),
            state: crate::TurnState::Running,
            began: None,
        });
    }
    // The one shown is the most recent of the list: the parent.
    let now = crate::conversations::now_ms();
    engine
        .inner
        .convs
        .lock()
        .update(p, |m| m.updated = now + 10);
    engine.inner.emit_conversations();
}
