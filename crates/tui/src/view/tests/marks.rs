//! The list's marks: a turn that ended in a conversation not shown says so in a word (a failure
//! first) until the conversation is shown; Ctrl+L goes to it.

use alpaa_engine::lang::Lang;
use alpaa_engine::{EngineEvent, Failure, FailureKind, TurnState};

use super::{ctrl, draw, in_lang, show};
use crate::app::tests::app;

fn turn(id: &str, state: TurnState) -> EngineEvent {
    EngineEvent::Turn {
        id: id.into(),
        state,
        began: None,
    }
}

#[test]
fn a_turn_ended_elsewhere_is_marked_until_shown() {
    in_lang(Lang::En, || {
        let mut a = app();
        a.apply(turn("b", TurnState::Running));
        a.apply(turn("b", TurnState::Idle));
        a.apply(turn("a", TurnState::Running));
        a.apply(turn("a", TurnState::Idle));
        let (lines, _) = draw(&mut a, 120, 40);
        show("En 120x40 list marks", &lines);
        let row = |lines: &[String], title: &str| {
            lines
                .iter()
                .find(|l| l.contains(title))
                .cloned()
                .unwrap_or_default()
        };
        assert!(row(&lines, "Plan de migration").contains("done"));
        assert!(
            !row(&lines, "Architecture").contains("done"),
            "ended where shown"
        );

        a.apply(turn("c", TurnState::Running));
        a.apply(EngineEvent::Failure {
            id: "c".into(),
            failure: Failure {
                kind: FailureKind::Unknown,
                text: "x".into(),
                connector: None,
            },
        });
        a.apply(turn("c", TurnState::Idle));
        let (lines, _) = draw(&mut a, 120, 40);
        show("En 120x40 list marks failed", &lines);
        // Its failure shows: it waits for the user, the mark that comes first.
        assert!(row(&lines, "week-end").contains('△'));

        // Ctrl+L: the next one marked after the conversation shown, then it is seen.
        a.input(ctrl('l'));
        assert_eq!(a.current.as_deref(), Some("b"));
        let (lines, _) = draw(&mut a, 120, 40);
        assert!(!row(&lines, "Plan de migration").contains("done"));
    });
}

/// A closed project says the most important of what it holds: a turn ended unseen, then a failure,
/// which waits on the user and says so before any mark.
#[test]
fn a_closed_project_says_the_worst_of_what_it_holds() {
    in_lang(Lang::En, || {
        let mut a = app();
        let mut list = a.list.clone();
        list[1].folders = vec!["C:/work/site".into()];
        list[2].folders = vec!["C:/work/site".into()];
        a.apply(EngineEvent::Conversations(list));
        let mut projects = alpaa_engine::projects::Projects::default();
        projects.states.insert(
            "C:/work/site".into(),
            alpaa_engine::projects::ProjectState {
                closed: true,
                ..Default::default()
            },
        );
        a.apply(EngineEvent::Projects(projects));
        a.apply(turn("b", TurnState::Running));
        a.apply(turn("b", TurnState::Idle));
        let (lines, _) = draw(&mut a, 120, 40);
        show("En 120x40 closed project done", &lines);
        let row = |lines: &[String]| {
            lines
                .iter()
                .find(|l| l.contains("site"))
                .cloned()
                .unwrap_or_default()
        };
        assert!(row(&lines).contains("done"), "{lines:?}");
        a.apply(turn("c", TurnState::Running));
        a.apply(EngineEvent::Failure {
            id: "c".into(),
            failure: Failure {
                kind: FailureKind::Unknown,
                text: "x".into(),
                connector: None,
            },
        });
        a.apply(turn("c", TurnState::Idle));
        let (lines, _) = draw(&mut a, 120, 40);
        show("En 120x40 closed project failed", &lines);
        // A failure to act on waits for the user: its mark, before a turn at work.
        assert!(row(&lines).contains('△'), "{lines:?}");
    });
}

/// Ctrl+L walks the list as it shows: a pinned conversation comes first, so the next one marked
/// after the one shown is the one under it in the list, not the next by date; past the end, the
/// top.
#[test]
fn the_next_marked_follows_the_lists_order() {
    let mut a = app();
    if let Some(m) = a.list.iter_mut().find(|m| m.id == "b") {
        m.pinned = Some(1);
    }
    for id in ["b", "c"] {
        a.apply(turn(id, TurnState::Running));
        a.apply(turn(id, TurnState::Idle));
    }
    a.input(ctrl('l'));
    assert_eq!(a.current.as_deref(), Some("c"));
    a.input(ctrl('l'));
    assert_eq!(a.current.as_deref(), Some("b"), "round to the top");
}

/// A turn at work when the link to the host went, and no longer at work in the catch-up of the
/// next link, ended meanwhile: marked; one the catch-up shows still at work is not.
#[test]
fn a_turn_ended_while_the_link_was_down_is_marked_at_the_catch_up() {
    use alpaa_engine::host::LinkState;

    use crate::port::Msg;
    in_lang(Lang::En, || {
        let mut a = app();
        a.apply(turn("b", TurnState::Running));
        a.apply(turn("c", TurnState::Running));
        a.handle(Msg::Link(LinkState::Connected));
        // The catch-up: c still works, b's turn ended while the link was down.
        a.apply(turn("c", TurnState::Running));
        a.handle(Msg::Link(LinkState::CaughtUp { same_run: true }));
        let (lines, _) = draw(&mut a, 120, 40);
        let row = |title: &str| {
            lines
                .iter()
                .find(|l| l.contains(title))
                .cloned()
                .unwrap_or_default()
        };
        assert!(row("Plan de migration").contains("done"));
        assert!(!row("week-end").contains("done"), "still at work");
    });
}

/// "Mark as unread" from the palette: the conversation shown gets its mark back, kept while it
/// shows (a look, a dialog closed); opened again, it goes. Not offered while it is marked.
#[test]
fn a_conversation_marked_unread_keeps_its_mark_until_opened() {
    use crate::app::Action;
    in_lang(Lang::Fr, || {
        let mut a = app();
        assert!(a.actions().contains(&Action::MarkUnread));
        a.run(Action::MarkUnread);
        a.tick(std::time::Instant::now());
        let (lines, _) = draw(&mut a, 120, 40);
        show("Fr 120x40 a conversation marked unread", &lines);
        let line = lines
            .iter()
            .find(|l| l.contains("Architecture"))
            .cloned()
            .unwrap_or_default();
        assert!(line.contains("fini"), "{line}");
        assert!(!a.actions().contains(&Action::MarkUnread));
        a.select("b");
        a.select("a");
        assert_eq!(a.seen.of("a"), None, "opened again");
    });
}

/// A sibling branch that finishes a background turn (getting an unseen mark and a newer `updated`)
/// never hijacks clicks, Enter, or Ctrl+L away from the branch the user chose in that family.
#[test]
fn a_sibling_branchs_background_turn_never_hijacks_the_chosen_branch() {
    use alpaa_engine::conversations::Parent;
    use crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers};
    in_lang(Lang::En, || {
        let mut a = app();
        let mut branch = crate::app::tests::meta("a2", "Architecture", a.now_ms - 1_000);
        branch.parent = Some(Parent {
            id: "a".into(),
            at: 1,
        });
        let mut list = a.list.clone();
        list.push(branch);
        a.apply(EngineEvent::Conversations(list));

        // User moves onto branch "a2", then switches to another conversation "b".
        a.select("a2");
        a.select("b");

        // Old parent branch "a" runs a background turn: unseen finish + newer `updated`.
        a.apply(turn("a", TurnState::Running));
        a.apply(turn("a", TurnState::Idle));
        let mut updated = a.list.clone();
        if let Some(m) = updated.iter_mut().find(|m| m.id == "a") {
            m.updated = a.now_ms;
        }
        a.apply(EngineEvent::Conversations(updated));

        let (lines, _) = draw(&mut a, 120, 40);
        let arch = lines
            .iter()
            .find(|l| l.contains("Architecture"))
            .cloned()
            .unwrap_or_default();
        assert!(
            !arch.contains("done"),
            "sibling's unseen finish must not show as a stuck mark on the chosen branch: {arch}"
        );
        // The list row click target opens "a2", never the background-updated sibling "a".
        assert!(
            a.areas.rows.iter().any(|(_, id)| id == "a2"),
            "row opens chosen branch a2: {:?}",
            a.areas.rows
        );
        assert!(
            !a.areas.rows.iter().any(|(_, id)| id == "a"),
            "row must not open sibling a: {:?}",
            a.areas.rows
        );
        // Ctrl+L (NextUnseen) does not hijack into sibling "a".
        a.input(ctrl('l'));
        assert_eq!(a.current.as_deref(), Some("b"));

        // Pressing Enter on the Architecture row in the list opens "a2".
        let arch_row = a
            .listed()
            .iter()
            .position(|r| r.family().is_some_and(|f| f.root == "a"))
            .unwrap();
        a.focus = crate::app::Focus::List;
        a.list_sel = arch_row;
        a.input(Event::Key(KeyEvent::new(
            KeyCode::Enter,
            KeyModifiers::NONE,
        )));
        assert_eq!(a.current.as_deref(), Some("a2"));

        // When the chosen branch "a2" itself finishes while the user is elsewhere, it shows "done"
        // and Ctrl+L jumps straight to "a2".
        a.select("b");
        a.apply(turn("a2", TurnState::Running));
        a.apply(turn("a2", TurnState::Idle));
        let (lines, _) = draw(&mut a, 120, 40);
        let arch = lines
            .iter()
            .find(|l| l.contains("Architecture"))
            .cloned()
            .unwrap_or_default();
        assert!(arch.contains("done"), "{arch}");
        a.input(ctrl('l'));
        assert_eq!(a.current.as_deref(), Some("a2"));
        assert_eq!(a.seen.of("a2"), None);

        // Explicitly switching to "a" updates the remembered branch for future clicks.
        a.select("a");
        a.select("b");
        let _ = draw(&mut a, 120, 40);
        assert!(a.areas.rows.iter().any(|(_, id)| id == "a"));
    });
}
