//! The list with some twenty conversations, for the screenshots of the list itself: three
//! projects, two of them with conversations in working copies, a conversation that launched two
//! others, conversations without a folder, one pinned, one snoozed, two settled; and the states a
//! row shows (at work, waiting for an approval, failed, finished and not seen).

use std::path::PathBuf;

use alpaa_core::Kind;
use alpaa_memory::NewMsg;

use crate::Engine;

/// A folder of the demo, written as the system writes one.
fn folder(name: &str) -> PathBuf {
    if cfg!(windows) {
        PathBuf::from(r"D:\work").join(name)
    } else {
        PathBuf::from("/work").join(name)
    }
}

pub(super) fn sidebar(engine: &Engine) {
    let said = |id: &str, ask: &str, reply: &str| {
        engine.seed(
            id,
            vec![
                NewMsg::new(Kind::User, ask),
                NewMsg::new(Kind::Agent, reply),
            ],
        );
    };
    // Oldest first: the list puts the latest on top.
    let made = |title: &str, folders: Vec<PathBuf>| {
        std::thread::sleep(super::STEP);
        let meta = engine.create_in(folders);
        engine.rename(&meta.id, title.into());
        said(&meta.id, title, "C'est fait.");
        meta.id
    };
    let settled_a = made("Ancienne migration MySQL", vec![folder("boutique")]);
    let settled_b = made("Essai de Svelte", vec![folder("site")]);
    let snoozed = made("Relancer le fournisseur", Vec::new());
    made("Notes de lecture", Vec::new());
    made("Recette du pain au levain", Vec::new());
    made("Documentation OpenAPI", vec![folder("api")]);
    made("Formulaire de contact", vec![folder("site")]);
    made("Refonte de l'accueil", vec![folder("site")]);
    let pinned = made("Plan du trimestre", Vec::new());
    let pages = made("Pagination des résultats", vec![folder("api")]);
    let rate = made("Limite de débit", vec![folder("api")]);
    made("Idées pour le week-end à Lyon", Vec::new());
    let migrate = made("Migration des données", vec![folder("boutique")]);
    let review = made("Revue du schéma", vec![folder("boutique")]);
    let index = made("Index manquants", vec![folder("boutique")]);
    let cart = made("Corriger le panier", vec![folder("boutique")]);
    let load = made("Tests de charge", vec![folder("boutique")]);
    let pay = made("Paiement par carte", vec![folder("boutique")]);
    let page = made("Page produit", vec![folder("boutique")]);
    engine.set_pinned(&pinned, Some(crate::conversations::now_ms()));
    engine.set_snoozed(&snoozed, Some(crate::conversations::now_ms() + 3_600_000));
    engine.set_settled(&settled_a, true);
    engine.set_settled(&settled_b, true);
    {
        let mut convs = engine.inner.convs.lock();
        // Two conversations the migration launched.
        for kid in [&review, &index] {
            convs.update(kid, |m| m.launched_by = Some(migrate.clone()));
        }
        // Two in working copies of their repository.
        for (id, repo, name, branch) in [
            (&migrate, "boutique", "calm-heron", "a1pa/migration-donnees"),
            (&rate, "api", "swift-otter", "a1pa/limite-de-debit"),
        ] {
            let path = folder("copies").join(format!("{repo}-1a2b3c4d")).join(name);
            convs.update(id, |m| {
                // Owned: the meta keeps them.
                m.folders = vec![path.clone()];
                m.copy = Some(crate::copies::WorkCopy {
                    repo: folder(repo),
                    path: path.clone(),
                    branch: branch.into(),
                    base: "origin/main".into(),
                    named: true,
                    ..Default::default()
                });
            });
        }
    }
    engine.inner.emit_conversations();
    // The states a row shows: at work, an approval asked, failed, out of usage, finished while
    // not shown.
    let turn = |id: &str, state: crate::TurnState| {
        engine.inner.emit(crate::EngineEvent::Turn {
            // Copied: the event owns the id.
            id: id.into(),
            state,
            began: None,
        });
    };
    turn(&page, crate::TurnState::Running);
    turn(&index, crate::TurnState::Running);
    turn(&cart, crate::TurnState::Running);
    turn(&cart, crate::TurnState::Idle);
    engine.inner.emit(crate::EngineEvent::Failure {
        // Copied: as above.
        id: load.clone(),
        failure: crate::Failure {
            kind: crate::FailureKind::Auth,
            text: "Please run /login.".into(),
            connector: None,
            folder: None,
        },
    });
    // Out of usage: the limit said, its turn waiting two hours for the reset.
    engine.inner.emit(crate::EngineEvent::Failure {
        // Copied: as above.
        id: pages.clone(),
        failure: crate::Failure {
            kind: crate::FailureKind::Limit,
            text: String::new(),
            connector: None,
            folder: None,
        },
    });
    turn(
        &pages,
        crate::TurnState::Waiting {
            // Owned: the state keeps its words.
            why: "usage limit".into(),
            until: Some(crate::conversations::now_ms() + 2 * 3_600_000),
            limit: true,
            in_call: false,
            folder: None,
        },
    );
    // A breakdown a1pa retries on its own: nothing calls the user.
    engine.inner.emit(crate::EngineEvent::Failure {
        // Copied: as above.
        id: rate.clone(),
        failure: crate::Failure {
            kind: crate::FailureKind::Down,
            text: "Overloaded.".into(),
            connector: None,
            folder: None,
        },
    });
    // Two approvals asked at once: the row counts them.
    for (n, what) in [(1, "npm run deploy"), (2, "npm run migrate")] {
        let _ = engine.inner.events.send(crate::EngineEvent::Approval {
            // Copied: as above.
            id: pay.clone(),
            approval: alpaa_core::Approval {
                // Owned: the approval keeps its id.
                id: format!("demo-sidebar-{n}"),
                need: alpaa_core::Need::Command,
                tool: "Bash".into(),
                what: what.into(),
                why: None,
                input: serde_json::Value::Null,
                covers: Default::default(),
            },
        });
    }
}

/// The list of `sidebar`, with more: a project long enough for "Show more", two conversations
/// that share one working copy (its line), and a pull request on another copy.
pub(super) fn long(engine: &Engine) {
    // Made before the rest of the list: older, they go behind "Show more".
    for title in [
        "Export CSV",
        "Cache des images",
        "E-mails de commande",
        "Traductions",
    ] {
        std::thread::sleep(super::STEP);
        let meta = engine.create_in(vec![folder("boutique")]);
        engine.rename(&meta.id, title.into());
        engine.seed(
            &meta.id,
            vec![
                NewMsg::new(Kind::User, title),
                NewMsg::new(Kind::Agent, "C'est fait."),
            ],
        );
    }
    sidebar(engine);
    // Each conversation by its title, read before the conversations are locked below.
    let all = engine.conversations();
    let id = |t: &str| all.iter().find(|m| m.title == t).map(|m| m.id.clone());
    let (Some(migrate), Some(cart), Some(rate)) = (
        id("Migration des données"),
        id("Corriger le panier"),
        id("Limite de débit"),
    ) else {
        return;
    };
    // Older moments, so the rows' ends say them.
    let now = crate::conversations::now_ms();
    let older: Vec<(String, i64)> = [
        ("Export CSV", 10 * 86_400_000),
        ("Cache des images", 3 * 86_400_000),
        ("E-mails de commande", 5 * 3_600_000),
        ("Traductions", 25 * 60_000),
        ("Idées pour le week-end à Lyon", 2 * 3_600_000),
        ("Recette du pain au levain", 26 * 3_600_000),
    ]
    .into_iter()
    .filter_map(|(t, ago)| Some((id(t)?, now - ago)))
    .collect();
    let mut convs = engine.inner.convs.lock();
    let copy = convs.get(&migrate).and_then(|m| m.copy.clone());
    convs.update(&cart, |m| {
        if let Some(copy) = &copy {
            // Copied: the meta keeps its own record of the copy they share.
            m.folders = vec![copy.path.clone()];
            m.copy = Some(copy.clone());
        }
    });
    convs.update(&rate, |m| {
        if let Some(c) = m.copy.as_mut() {
            c.pr = Some(42);
        }
    });
    for (id, at) in &older {
        convs.update(id, |m| m.updated = *at);
    }
    drop(convs);
    engine.inner.emit_conversations();
    // A project with an icon the user picked (a1pa's own, for the demo).
    if let Ok(id) = engine
        .inner
        .files
        .put(include_bytes!("../../web/icon-192.png"))
    {
        engine.set_project(
            &folder("site"),
            crate::projects::ProjectState {
                icon: Some(id),
                ..Default::default()
            },
        );
    }
}
