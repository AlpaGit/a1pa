//! Turns cut by a restart, for the screenshots: one left cut (its quiet line), one whose coding
//! agent waited on the user, its approval asked again at the next start (`resume`). And a turn
//! failed on an account whose CLI is at a version a1pa cannot work with (`A1PA_CLI_MANIFEST`
//! marks it so): told, never sent, so no CLI runs.

use alpaa_core::{Approval, Kind, Need};
use alpaa_memory::NewMsg;

use crate::Engine;

/// A turn cut when the app closed and left so (resuming turned off): its quiet line.
pub(super) fn cut(engine: &Engine) {
    let meta = engine.create();
    engine.rename(&meta.id, "Lancer les tests".into());
    engine.seed(
        &meta.id,
        vec![
            NewMsg::new(Kind::User, "Lance les tests et corrige ce qui casse."),
            NewMsg::new(Kind::Tool, r#"Bash {"command":"cargo test"}"#),
            NewMsg::new(Kind::Note, crate::resume::CUT),
        ],
    );
}

/// A turn cut while its coding agent waited on the user: at the next start, the approval is
/// asked again, as the turn left it, and nothing goes on before the user answers.
pub(super) fn asked_again(engine: &Engine) {
    // The demo's own folder: the conversation works in it, nothing is run.
    let folder = std::env::temp_dir().join("a1pa-demo-project");
    let _ = std::fs::create_dir_all(&folder);
    let meta = engine.create_in(vec![folder]);
    engine.rename(&meta.id, "Nettoyer le build".into());
    // Supervised, as a conversation whose agent asks before a command is.
    engine.set_mode(&meta.id, Some(alpaa_core::Mode::Supervised));
    engine.seed(
        &meta.id,
        vec![
            NewMsg::new(Kind::User, "Nettoie le build puis relance la compilation."),
            NewMsg::new(Kind::Tool, r#"Bash {"command":"make clean"}"#),
        ],
    );
    let approval = Approval {
        id: "demo-1".into(),
        need: Need::Command,
        tool: "Bash".into(),
        what: "make clean".into(),
        why: None,
        input: serde_json::Value::Null,
        covers: Default::default(),
    };
    // Shared with the task that waits for the conversation to open, as a start opens it.
    let (inner, id) = (std::sync::Arc::clone(&engine.inner), meta.id);
    engine.inner.rt.spawn(async move {
        if let Some(chat) = inner.chat(&id).await {
            crate::resume::ask_again(&inner, &chat, vec![approval]);
        }
    });
}

/// A turn failed on the account "claude-perso" (its failure told as a call would, nothing sent).
pub(super) fn cli_failed(engine: &Engine) {
    let meta = engine.create();
    engine.rename(&meta.id, "Relire le module de paiement".into());
    engine.set_pick(
        &meta.id,
        alpaa_core::Pick {
            connector: "claude-perso".into(),
            model: "claude-opus-5-5".into(),
            effort: None,
            speed: None,
        },
    );
    engine.seed(
        &meta.id,
        vec![NewMsg::new(Kind::User, "Relis le module de paiement.")],
    );
    engine.inner.emit(crate::EngineEvent::Failure {
        id: meta.id,
        failure: crate::Failure {
            kind: crate::FailureKind::Down,
            text: "the CLI ended without an answer".into(),
            connector: Some("claude-perso".into()),
            folder: None,
        },
    });
}

/// A turn that failed as `kind` says, on the first account, for the screenshots of its card:
/// signed out (with another account beside it), a reply the output limit stopped, a failure
/// nothing tells apart.
pub(super) fn failed(engine: &Engine, kind: crate::FailureKind) {
    let meta = engine.create();
    engine.rename(&meta.id, "Écrire le guide d'installation".into());
    engine.set_pick(
        &meta.id,
        alpaa_core::Pick {
            connector: "claude-perso".into(),
            model: "claude-opus-5-5".into(),
            effort: None,
            speed: None,
        },
    );
    // A demo's few messages, built once at its start.
    let mut msgs = vec![NewMsg::new(
        Kind::User,
        "Écris le guide d'installation complet, chaque plateforme en détail.",
    )];
    if kind == crate::FailureKind::Cut {
        msgs.push(NewMsg::new(
            Kind::Agent,
            "## Windows\n\nTélécharge l'installateur, puis lance-le. Il installe a1pa dans ton dossier.",
        ));
    }
    engine.seed(&meta.id, msgs);
    let text = match kind {
        crate::FailureKind::Auth => "Please run /login.",
        crate::FailureKind::Cut => "",
        _ => "Claude Code exited with code 3.",
    };
    engine.inner.emit(crate::EngineEvent::Failure {
        id: meta.id,
        failure: crate::Failure {
            kind,
            text: text.into(),
            connector: Some("claude-perso".into()),
            folder: None,
        },
    });
}
