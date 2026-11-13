//! The scheduled tasks (`alpaa_engine::schedules`): `/planifier` sets one from the conversation
//! shown and says it at once, its dialog lists each one with when it runs, and Delete removes one
//! that Ctrl+Z brings back.

use alpaa_engine::lang::Lang;
use crossterm::event::KeyCode;

use super::{ctrl, draw, has, in_lang, key, show};
use crate::app::tests::{app, type_text};

fn task(name: &str, line: &str, paused: bool) -> alpaa_engine::schedules::Schedule {
    alpaa_engine::schedules::Schedule {
        id: format!("t-{name}"),
        name: name.into(),
        when: line.into(),
        every: alpaa_engine::wake::Every::Cron(line.into()),
        text: "Trie les issues.".into(),
        folders: Vec::new(),
        pick: None,
        mode: None,
        left: Some(3),
        until: None,
        next: Some(alpaa_engine::conversations::now_ms() + 3_600_000),
        paused,
        settle: true,
        by: None,
        late: false,
    }
}

#[test]
fn a_task_is_set_listed_removed_and_brought_back() {
    in_lang(Lang::Fr, || {
        let mut a = app();
        type_text(&mut a, "/planifier chaque jour à 9h trie les issues");
        a.input(key(KeyCode::Enter));
        assert!(
            a.port.took("schedule a chaque jour à 9h trie les issues"),
            "{:?}",
            a.port.calls.borrow()
        );
        let (lines, _) = draw(&mut a, 80, 24);
        assert!(
            has(
                &lines,
                "Tâche planifiée : trie les issues, chaque jour à 09:00"
            ),
            "{lines:#?}"
        );
        // Words that read as no time wait in the field, and the line says why.
        type_text(&mut a, "/planifier bientôt trie");
        a.input(key(KeyCode::Enter));
        let (lines, _) = draw(&mut a, 80, 24);
        assert!(has(&lines, "Écris quand elle part"), "{lines:#?}");
        // As the engine tells them back: the dialog lists them.
        a.schedules = vec![
            task("Tri des issues", "0 9 * * *", false),
            task("Point du vendredi", "0 17 * * 5", true),
        ];
        a.input(ctrl('k'));
        type_text(&mut a, "Tâches planifiées");
        a.input(key(KeyCode::Enter));
        let (lines, _) = draw(&mut a, 120, 40);
        show("fr 120x40 the scheduled tasks", &lines);
        // Its state first: a narrow dialog cuts the end (an hour from now may be tomorrow: its
        // next run then says its date, and the cut falls earlier).
        assert!(has(&lines, "chaque jour à"), "{lines:#?}");
        assert!(
            has(&lines, "en pause, chaque vendredi à 17:00"),
            "{lines:#?}"
        );
        a.input(key(KeyCode::Char('r')));
        assert!(a.port.took("run schedule t-Tri des issues"));
        a.input(key(KeyCode::Down));
        a.input(key(KeyCode::Char('p')));
        assert!(
            a.port
                .took("edit schedule t-Point du vendredi Paused(false)"),
            "{:?}",
            a.port.calls.borrow()
        );
        a.input(key(KeyCode::Delete));
        assert!(a.port.took("remove schedule t-Point du vendredi"));
        a.input(ctrl('z'));
        assert!(
            a.port.took("put schedule 1 Point du vendredi"),
            "{:?}",
            a.port.calls.borrow()
        );
    });
}
