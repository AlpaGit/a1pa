//! A work list, for the screenshots (`worklists`): a conversation that coordinates it, five
//! items in their states (one verified, one in progress in a child, one done whose review the user
//! stopped, one after another, one to do), two children that hold theirs, and the question one of them asks the user, its card
//! in the coordinator. Paused: the demo's connector never starts chats of its own for it.

use alpaa_core::{Choice, Kind, Question};
use alpaa_memory::NewMsg;

use crate::Engine;
use crate::questions::Asker;
use crate::worklists::{Edit, Event, NewItem, Phase, State};

pub(super) fn worklists(engine: &Engine) {
    let schema = engine.create();
    let script = engine.create();
    let lead = engine.create();
    let (l, s, m) = (lead.id.as_str(), schema.id.as_str(), script.id.as_str());
    engine.rename(l, "Migration vers Postgres".into());
    engine.rename(s, "Schéma des tables".into());
    engine.rename(m, "Script de migration".into());
    for child in [s, m] {
        engine
            .inner
            .convs
            .lock()
            .update(child, |x| x.launched_by = Some(l.into()));
    }
    engine.seed(
        l,
        vec![
            NewMsg::new(
                Kind::User,
                "Fais un chantier de la migration : le schéma, le script, les tests de charge, la doc.",
            ),
            NewMsg::new(
                Kind::Agent,
                "Le chantier est prêt, cinq points. a1pa les mène deux à la fois, et chacun est relu avant d'être vérifié.",
            ),
        ],
    );
    let list = engine.worklist_new(None, "Migration vers Postgres".into());
    let items = [
        (
            "Schéma des tables",
            "Écrire le schéma Postgres des tables users, orders et payments.",
            "Le schéma passe `psql -f schema.sql` sans erreur.",
            vec![],
        ),
        (
            "Script de migration",
            "Copier les données de MySQL par lots, avec reprise.",
            "Une base de test de 1 Go migre sans perte.",
            vec![1],
        ),
        (
            "Index manquants",
            "Ajouter les index que les requêtes lentes demandent.",
            "",
            vec![1],
        ),
        (
            "Tests de charge",
            "Mesurer les requêtes du tableau de bord avant et après.",
            "",
            vec![2],
        ),
        ("Documenter la bascule", "", "", vec![]),
    ];
    for (title, what, done_when, after) in items {
        engine.worklist_add(
            &list,
            NewItem {
                title: title.into(),
                what: what.into(),
                done_when: done_when.into(),
                after,
            },
        );
    }
    for edit in [
        Edit::Hold {
            item: 1,
            by: s.into(),
            from: 0,
        },
        Edit::State {
            item: 1,
            state: State::Verified,
        },
        Edit::Hold {
            item: 2,
            by: m.into(),
            from: 0,
        },
        Edit::Hold {
            item: 3,
            by: s.into(),
            from: 0,
        },
        Edit::State {
            item: 3,
            state: State::Done,
        },
    ] {
        engine.worklist_edit(&list, edit);
    }
    // The done item's review, stopped by the user before its end: it waits to be asked again.
    let stopped = vec![Event::Review {
        item: 3,
        phase: Phase::Stopped,
    }];
    engine.inner.worklists.change(&list, |_| (stopped, ()));
    // The question the script's chat asks, as `ask_user` asks it: a card in the coordinator,
    // headed by its item, and the item waiting for the answer.
    let question = Question {
        head: "Script de migration".into(),
        text: "Garder l'ancienne base en lecture seule pendant une semaine ?".into(),
        context: "La bascule est réversible tant qu'elle est là ; elle coûte 40 Go de disque."
            .into(),
        choices: vec![
            Choice {
                label: "Oui, une semaine".into(),
                detail: "On peut revenir en arrière.".into(),
                recommended: true,
            },
            Choice {
                label: "Non, la supprimer".into(),
                detail: String::new(),
                recommended: false,
            },
        ],
        multi: false,
        blocks: true,
        secret: false,
        closed: false,
    };
    let text = question.text.clone();
    let from = Asker {
        chat: m.into(),
        list: list.clone(),
        item: Some(2),
    };
    if let Some((n, _)) = engine.inner.ask_from(l, vec![question], Some(from)) {
        let asked = vec![Event::Asked { item: 2, n, text }];
        engine.inner.worklists.change(&list, |_| (asked, ()));
        engine.inner.emit_worklists();
    }
}
