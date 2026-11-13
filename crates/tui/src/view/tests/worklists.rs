//! The work lists (`alpaa_engine::worklists`): the palette opens the dialog of the project's
//! lists, each item on its row with its state and who holds it; its keys start the list, add an
//! item in the field at its foot, drop one (Ctrl+Z puts it back), and Enter opens its holder.

use alpaa_engine::lang::Lang;
use alpaa_engine::worklists::{Item, List, Phase, State};
use crossterm::event::KeyCode;

use super::{ctrl, draw, has, in_lang, key, show};
use crate::app::tests::{app, type_text};

fn item(id: u32, title: &str, state: State, holder: Option<&str>) -> Item {
    Item {
        id,
        title: title.into(),
        what: String::new(),
        done_when: String::new(),
        state,
        after: Vec::new(),
        holder: holder.map(Into::into),
        from: 0,
        by: None,
        notes: Vec::new(),
        asked: Vec::new(),
        review: Phase::None,
        changed: 0,
        quiet: 0,
        seen: 0,
    }
}

fn list() -> List {
    List {
        id: "wl-1".into(),
        title: "Migration Postgres".into(),
        project: None,
        rules: String::new(),
        handoff: None,
        items: vec![
            item(1, "Schéma des tables", State::Verified, Some("a")),
            item(2, "Script de migration", State::Doing, Some("b")),
            item(3, "Tests de charge", State::Todo, None),
        ],
        coordinator: Some("c".into()),
        running: true,
        parallel: 2,
        executor: None,
        reviewer: None,
        made: 0,
        changed: 0,
        trashed: false,
        next: 4,
    }
}

#[test]
fn a_list_shows_its_items_and_its_keys_act_on_them() {
    in_lang(Lang::Fr, || {
        let mut a = app();
        a.worklists = vec![list()];
        a.input(ctrl('k'));
        type_text(&mut a, "Chantiers");
        a.input(key(KeyCode::Enter));
        let (lines, _) = draw(&mut a, 120, 40);
        show("fr 120x40 the work lists", &lines);
        assert!(has(&lines, "Chantier : Migration Postgres"), "{lines:#?}");
        assert!(
            has(&lines, "1 en cours, 1 à faire, 1 vérifié"),
            "{lines:#?}"
        );
        assert!(
            has(&lines, "En cours  Tenu par « Plan de migration"),
            "{lines:#?}"
        );
        let (narrow, _) = draw(&mut a, 80, 24);
        show("fr 80x24 the work lists", &narrow);
        assert!(has(&narrow, "Script de migration"), "{narrow:#?}");
        // S pauses the list a1pa leads, from the conversation shown.
        a.input(key(KeyCode::Char('s')));
        assert_eq!(
            a.port.count("worklist run wl-1 false"),
            1,
            "{:?}",
            a.port.calls.borrow()
        );
        // An item added from the field at the foot.
        a.input(key(KeyCode::Char('a')));
        type_text(&mut a, "Index manquants");
        let (lines, _) = draw(&mut a, 120, 40);
        assert!(has(&lines, "Index manquants"), "{lines:#?}");
        a.input(key(KeyCode::Enter));
        assert!(a.port.took("worklist add wl-1 Index manquants"));
        // The second item dropped, then put back.
        a.input(key(KeyCode::Down));
        a.input(key(KeyCode::Delete));
        assert!(
            a.port
                .took("worklist edit wl-1 State { item: 2, state: Dropped }"),
            "{:?}",
            a.port.calls.borrow()
        );
        a.input(ctrl('z'));
        assert!(
            a.port
                .took("worklist edit wl-1 State { item: 2, state: Doing }"),
            "{:?}",
            a.port.calls.borrow()
        );
        // Enter opens the conversation that holds it.
        a.input(key(KeyCode::Enter));
        assert!(a.overlay.is_none());
        assert_eq!(a.current.as_deref(), Some("b"));
    });
}

/// E edits the highlighted item's texts in place of the keys; M opens the list's other actions:
/// how many at once and the presets turn with the arrows, the rules, the name and the export
/// open a field, the trash sends the list there; Ctrl+Z undoes each.
#[test]
fn an_items_texts_and_the_lists_other_actions_change_from_the_dialog() {
    in_lang(Lang::Fr, || {
        let mut a = app();
        a.worklists = vec![list()];
        a.order.presets = vec![alpaa_engine::presets::Preset {
            name: "Rapide".into(),
            connector: "demo".into(),
            model: "m".into(),
            effort: None,
            speed: None,
            mode: None,
            when: String::new(),
            more: Default::default(),
        }];
        a.input(ctrl('k'));
        type_text(&mut a, "Chantiers");
        a.input(key(KeyCode::Enter));
        // The third item's texts: its title kept, what to do written.
        a.input(key(KeyCode::Down));
        a.input(key(KeyCode::Down));
        a.input(key(KeyCode::Char('e')));
        a.input(key(KeyCode::Tab));
        type_text(&mut a, "Mille ");
        // A paste lands in the field written in, never in the draft behind the dialog.
        a.input(crossterm::event::Event::Paste("clients".into()));
        let (lines, _) = draw(&mut a, 120, 40);
        show("fr 120x40 an item's texts edited", &lines);
        assert!(has(&lines, "Titre du point"), "{lines:#?}");
        assert!(has(&lines, "Tests de charge"), "{lines:#?}");
        a.input(key(KeyCode::Enter));
        assert!(a.port.took(
            r#"worklist edit wl-1 Texts { item: 3, title: "Tests de charge", what: "Mille clients", done_when: "" }"#
        ), "{:?}", a.port.calls.borrow());
        a.input(ctrl('z'));
        assert!(a.port.took(
            r#"worklist edit wl-1 Texts { item: 3, title: "Tests de charge", what: "", done_when: "" }"#
        ), "{:?}", a.port.calls.borrow());
        // The other actions: three at once, then the executor's preset.
        a.input(key(KeyCode::Char('m')));
        let (lines, _) = draw(&mut a, 80, 24);
        show("fr 80x24 the list's other actions", &lines);
        assert!(
            has(&lines, "Exécutant : Choix de la conversation"),
            "{lines:#?}"
        );
        a.input(key(KeyCode::Right));
        assert!(a.port.took("worklist edit wl-1 Parallel(3)"));
        assert!(
            a.drafts.values().all(|d| d.text.is_empty()),
            "the paste stayed in the form"
        );
        a.input(key(KeyCode::Down));
        a.input(key(KeyCode::Enter));
        assert!(
            a.port.took(
                r#"worklist edit wl-1 Profiles { executor: Some("Rapide"), reviewer: None }"#
            ),
            "{:?}",
            a.port.calls.borrow()
        );
        // Renamed from a field holding the name it has.
        a.input(key(KeyCode::Down));
        a.input(key(KeyCode::Down));
        a.input(key(KeyCode::Down));
        a.input(key(KeyCode::Down));
        a.input(key(KeyCode::Enter));
        type_text(&mut a, " 2");
        a.input(key(KeyCode::Enter));
        assert!(
            a.port
                .took(r#"worklist edit wl-1 Title("Migration Postgres 2")"#),
            "{:?}",
            a.port.calls.borrow()
        );
        // Exported to a file in the field, its Markdown written off the screen's thread.
        a.input(key(KeyCode::Char('m')));
        for _ in 0..6 {
            a.input(key(KeyCode::Down));
        }
        a.input(key(KeyCode::Enter));
        let (lines, _) = draw(&mut a, 120, 40);
        assert!(has(&lines, "Migration Postgres.md"), "{lines:#?}");
        a.input(key(KeyCode::Enter));
        assert!(
            a.port
                .calls
                .borrow()
                .iter()
                .any(|c| c.starts_with("export ")
                    && c.ends_with("Migration Postgres.md # Migration Postgres")),
            "{:?}",
            a.port.calls.borrow()
        );
        // To the trash, then back by Ctrl+Z; Left on that row turns nothing.
        a.input(key(KeyCode::Char('m')));
        for _ in 0..7 {
            a.input(key(KeyCode::Down));
        }
        a.input(key(KeyCode::Left));
        assert!(!a.port.took("worklist edit wl-1 Trash(true)"));
        a.input(key(KeyCode::Enter));
        assert!(a.port.took("worklist edit wl-1 Trash(true)"));
        a.input(ctrl('z'));
        assert!(a.port.took("worklist edit wl-1 Trash(false)"));
    });
}

#[test]
fn with_no_list_the_dialog_says_what_to_do() {
    in_lang(Lang::En, || {
        let mut a = app();
        a.input(ctrl('k'));
        type_text(&mut a, "Work lists");
        a.input(key(KeyCode::Enter));
        let (lines, _) = draw(&mut a, 80, 24);
        show("en 80x24 no work list", &lines);
        assert!(has(&lines, "Add items"), "{lines:#?}");
        a.input(key(KeyCode::Char('n')));
        type_text(&mut a, "Release");
        a.input(key(KeyCode::Enter));
        assert!(
            a.port.took("worklist new false Release"),
            "{:?}",
            a.port.calls.borrow()
        );
        // Its only list in the trash: M still brings it back.
        a.worklists = vec![alpaa_engine::worklists::List {
            trashed: true,
            ..list()
        }];
        a.input(key(KeyCode::Char('m')));
        a.input(key(KeyCode::Enter));
        assert!(
            a.port.took("worklist edit wl-1 Trash(false)"),
            "{:?}",
            a.port.calls.borrow()
        );
    });
}
