//! A conversation with a coding agent: its mode in the composer's card and its folder in the
//! status line, the mode cycled or picked, the approvals it asks answered from the keyboard; and
//! the waits the app gets out of on its own.

use alpaa_core::{Approval, Mode, Need};
use alpaa_engine::lang::Lang;
use alpaa_engine::{EngineEvent, TurnState};
use std::time::Duration;

use crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers};

use super::{ctrl, draw, has, in_lang, key, row_of, show};
use crate::app::tests::{FakePort, app, at, type_text};
use crate::app::{App, Focus, Overlay};

pub fn approval(id: &str, need: Need, what: &str) -> Approval {
    Approval {
        id: id.into(),
        need,
        tool: match need {
            Need::Edit => "Edit".into(),
            _ => "Bash".into(),
        },
        what: what.into(),
        why: None,
        input: serde_json::Value::Null,
        // As Claude Code suggests: a command's first word and what follows it; a change, every
        // change.
        covers: match need {
            Need::Command => alpaa_core::Covers::Patterns(vec![format!(
                "{}:*",
                what.split_whitespace().next().unwrap_or_default()
            )]),
            _ => alpaa_core::Covers::Need,
        },
    }
}

/// A folder as this system writes one: its last part is the name the dialogs show.
pub(super) fn work_folder(name: &str) -> String {
    match cfg!(windows) {
        true => format!("D:\\work\\{name}"),
        false => format!("/work/{name}"),
    }
}

/// The fixture's first conversation, tied to a folder, in `mode`, a turn at work.
pub(super) fn coding(mode: Mode) -> App<FakePort> {
    let mut a = app();
    let mut list = a.list.clone();
    list[0].folders = vec![work_folder("a1pa").into()];
    list[0].mode = Some(mode);
    a.apply(EngineEvent::Conversations(list));
    // Its connector's agent works in every mode.
    a.connectors[0].modes = Mode::ALL.to_vec();
    a
}

/// The card shown has been on screen a moment, and the user paused: its keys answer it.
fn age(a: &mut App<FakePort>) {
    let back = |t: std::time::Instant| t.checked_sub(Duration::from_secs(2)).unwrap_or(t);
    a.card_since = a.card_since.take().map(|(id, t)| (id, back(t)));
    a.now = std::time::Instant::now();
}

/// A mode the conversation picked can go back to the settings' (which it then follows as
/// they change), as in the window; the row shows only once one was picked.
#[test]
fn the_mode_goes_back_to_the_settings() {
    in_lang(Lang::En, || {
        let mut a = coding(Mode::Supervised);
        let open = |a: &mut App<FakePort>| {
            a.input(ctrl('k'));
            type_text(a, crate::texts::action_mode());
            a.input(key(KeyCode::Enter));
            draw(a, 120, 40).0
        };
        let lines = open(&mut a);
        show("En 120x40 modes, one picked", &lines);
        assert!(has(&lines, "As in settings (Full access)"));
        for _ in 0..4 {
            a.input(key(KeyCode::Down));
        }
        a.input(key(KeyCode::Enter));
        assert!(a.port.took("mode a None"));
        assert!(!a.mode_picked());
        assert_eq!(a.mode(), Mode::Full);
        let lines = open(&mut a);
        assert!(!has(&lines, "As in settings"));
        let full = row_of(&lines, "Full access").expect("full access");
        assert!(
            lines[full].contains("* Full access")
                && lines.iter().filter(|l| l.contains("* ")).count() == 1,
            "the settings' mode is the one in effect"
        );
    });
}

#[test]
fn the_mode_shows_in_the_card_and_turns() {
    for (l, supervised, edits) in [
        (Lang::Fr, "Supervisé", "Modifications acceptées"),
        (Lang::En, "Supervised", "Edits accepted"),
    ] {
        in_lang(l, || {
            let mut a = coding(Mode::Supervised);
            for (w, h) in [(80, 24), (120, 40)] {
                let (lines, _) = draw(&mut a, w, h);
                show(&format!("{l:?} {w}x{h} coding conversation"), &lines);
                let meta = h as usize - 3;
                assert!(lines[meta].ends_with(supervised), "{}", lines[meta]);
                assert!(lines[h as usize - 1].contains(&work_folder("a1pa")));
            }
            // Shift+Tab: the modes' menu, never the next mode at once; the one below chosen
            // shows on screen and goes to the engine.
            let shift_tab = Event::Key(KeyEvent::new(KeyCode::BackTab, KeyModifiers::SHIFT));
            a.input(shift_tab.clone());
            assert!(matches!(a.overlay, Some(Overlay::Modes(_))));
            assert_eq!(a.port.count("mode a"), 0, "nothing stepped");
            a.input(key(KeyCode::Down));
            a.input(key(KeyCode::Enter));
            assert!(a.port.took("mode a Some(Edits)"));
            let (lines, _) = draw(&mut a, 80, 24);
            assert!(lines[21].ends_with(edits));
            // To full access, the settings' own: kept as chosen, as the window keeps it.
            a.input(shift_tab);
            a.input(key(KeyCode::Down));
            a.input(key(KeyCode::Down));
            a.input(key(KeyCode::Enter));
            assert!(a.port.took("mode a Some(Full)"));
            // The modes in a dialog, from the palette.
            a.input(ctrl('k'));
            type_text(&mut a, crate::texts::action_mode());
            a.input(key(KeyCode::Enter));
            assert!(matches!(a.overlay, Some(Overlay::Modes(_))));
            let (lines, _) = draw(&mut a, 120, 40);
            show(&format!("{l:?} 120x40 modes"), &lines);
            let head = row_of(&lines, crate::texts::action_mode()).expect("the permissions title");
            assert!(lines[head].contains(crate::texts::key_esc()));
            let detail: String = crate::texts::mode_supervised_detail()
                .chars()
                .take(12)
                .collect();
            assert!(has(&lines, &detail));
            assert!(has(&lines, crate::texts::mode_supervised()));
            let full = row_of(&lines, crate::texts::mode_full()).expect("full access");
            assert!(lines[full].contains(&format!("* {}", crate::texts::mode_full())));
            assert_eq!(lines.iter().filter(|l| l.contains("* ")).count(), 1);
            assert!(!has(&lines, alpaa_engine::python::said::enter()));
            let (small, _) = draw(&mut a, 80, 24);
            assert!(has(&small, crate::texts::mode_supervised()));
            show(&format!("permissions-{l:?}-80x24"), &small);
            assert!(!has(
                &lines,
                alpaa_engine::subchats::limits::said::settings()
            ));
            a.input(key(KeyCode::Up));
            a.input(key(KeyCode::Enter));
            assert_eq!(a.port.count("mode a Some(Auto)"), 1, "picked once");
            a.connectors[0].config.kind = alpaa_engine::config::ConnectorKind::ChatgptAccount;
            a.run(crate::app::Action::AgentOptions);
            let (agent, _) = draw(&mut a, 120, 40);
            show(&format!("agent-review-{l:?}-120x40"), &agent);
            assert!(has(&agent, alpaa_engine::skills::said::review_title()));
            assert!(!has(&agent, crate::texts::mode_supervised_detail()));
            let (agent, _) = draw(&mut a, 80, 24);
            show(&format!("agent-review-{l:?}-80x24"), &agent);
            a.input(key(KeyCode::Enter));
            assert_eq!(a.port.count("review a Some(false)"), 1);
            a.run(crate::app::Action::AgentOptions);
            a.input(key(KeyCode::End));
            a.input(key(KeyCode::Enter));
            assert_eq!(a.port.count("python a true"), 1);
        });
    }
    // A chat without a folder still reaches the tool-set choice, without permission modes.
    in_lang(Lang::En, || {
        let mut a = app();
        let (lines, _) = draw(&mut a, 80, 24);
        assert!(!has(&lines, "Full access"));
        a.run(crate::app::Action::AgentOptions);
        assert!(matches!(&a.overlay, Some(Overlay::Modes(menu))
            if menu.agent && menu.list.is_empty() && !menu.python_only));
        for (w, h) in [(80, 24), (120, 40)] {
            let (lines, _) = draw(&mut a, w, h);
            show(&format!("En {w}x{h} chat agent options"), &lines);
            assert!(has(&lines, alpaa_engine::python::said::options()));
            assert!(has(&lines, alpaa_engine::python::said::enter()));
            assert!(has(&lines, "zoom and date"), "{lines:#?}");
            assert!(!has(&lines, "Supervised"));
        }
        assert_eq!(a.port.count("mode "), 0);
        assert_eq!(a.port.count("python "), 0);
        a.input(key(KeyCode::Home));
        a.input(key(KeyCode::Enter));
        assert!(matches!(a.overlay, Some(Overlay::SubagentLimits(_))));
        a.input(key(KeyCode::Esc));
        assert!(a.overlay.is_none());
        assert_eq!(a.focus, Focus::Composer);
        type_text(&mut a, "kept in the composer");
        assert_eq!(
            a.composer().map(|c| c.text.as_str()),
            Some("kept in the composer")
        );
        assert_eq!(a.port.count("mode "), 0);
        assert_eq!(a.port.count("python "), 0);
    });
}

#[test]
fn an_approval_is_answered_from_the_keyboard() {
    for (l, title, allow, turn, keys) in [
        (
            Lang::Fr,
            "△ Exécuter cette commande ?",
            "Autoriser",
            "Pour tout ce tour",
            "←→ choisir   Entrée valider",
        ),
        (
            Lang::En,
            "△ Run this command?",
            "Allow",
            "For this whole turn",
            "←→ choose   Enter confirm",
        ),
    ] {
        in_lang(l, || {
            let mut a = coding(Mode::Supervised);
            a.apply(EngineEvent::Turn {
                id: "a".into(),
                state: TurnState::Running,
                began: None,
            });
            let mut ask = approval("p1", Need::Command, "cargo test --workspace");
            ask.why = Some("Supervised mode asks before every command.".into());
            a.apply(EngineEvent::Approval {
                id: "a".into(),
                approval: ask,
            });
            a.apply(EngineEvent::Approval {
                id: "a".into(),
                approval: approval(
                    "p2",
                    Need::Edit,
                    "src/main.rs\n@@ -1,2 +1,2 @@\n-fn main() {}\n+fn main() { run() }",
                ),
            });
            // Just come up: its keys wait a moment (the card says how to reach it now).
            let (lines, _) = draw(&mut a, 120, 40);
            let answers = row_of(&lines, allow).expect("the answers");
            assert!(lines[answers].ends_with(&format!("Tab {}", crate::texts::hint_answer())));
            a.input(key(KeyCode::Enter));
            assert_eq!(a.port.count("answer "), 0, "Enter the moment it shows");
            age(&mut a);
            for (w, h) in [(80, 24), (120, 40)] {
                let (lines, _) = draw(&mut a, w, h);
                show(&format!("{l:?} {w}x{h} approval"), &lines);
                let head = row_of(&lines, title).expect("the card");
                assert!(lines[head].contains("┃  △"), "{}", lines[head]);
                assert!(lines[head].contains("Bash"));
                assert!(has(&lines, "+1"));
                assert!(has(&lines, "┃  $ cargo test --workspace"));
                assert!(has(&lines, "Supervised mode asks before every command."));
                let answers = row_of(&lines, allow).expect("the answers");
                assert!(lines[answers].contains(turn));
                // All the keys where they fit, Enter's at least.
                let enter = keys.rsplit("   ").next().unwrap_or(keys);
                assert!(lines[answers].contains(if w >= 100 { keys } else { enter }));
            }
            // The composer is empty and nothing was typed: Right and Enter answer it.
            a.input(key(KeyCode::Right));
            a.input(key(KeyCode::Enter));
            assert!(a.port.took("answer a p1 AllowTurn"));
            // The next one comes up: a file change, its signs in the diff's colors. Enter at
            // once (a key held down, a second press) does not answer it.
            a.input(key(KeyCode::Enter));
            assert_eq!(a.port.count("answer "), 1);
            assert_eq!(a.choice, 0, "no answer carries over");
            age(&mut a);
            let (lines, _) = draw(&mut a, 120, 40);
            show(&format!("{l:?} 120x40 approval of a change"), &lines);
            assert!(has(&lines, "┃  -fn main() {}"));
            assert!(has(&lines, "┃  +fn main() { run() }"));
            // Text in the composer: Enter sends it, the card is reached with Tab.
            type_text(&mut a, "wait");
            let (lines, _) = draw(&mut a, 120, 40);
            assert!(has(&lines, "Tab"));
            a.input(key(KeyCode::Tab));
            assert_eq!(a.focus, Focus::Approval);
            a.input(key(KeyCode::Right));
            a.input(key(KeyCode::Right));
            a.input(key(KeyCode::Enter));
            assert!(a.port.took("answer a p2 Deny"));
            assert_eq!(a.focus, Focus::Composer);
            assert_eq!(a.composer().map(|c| c.text.as_str()), Some("wait"));
        });
    }
}

#[test]
fn an_approval_answered_elsewhere_goes_and_typing_keeps_enter() {
    in_lang(Lang::En, || {
        let mut a = coding(Mode::Supervised);
        a.apply(EngineEvent::Approval {
            id: "a".into(),
            approval: approval("p1", Need::Command, "ls"),
        });
        // Typed a moment ago (then erased): Enter is not the card's yet.
        type_text(&mut a, "x");
        a.input(key(KeyCode::Backspace));
        a.input(key(KeyCode::Enter));
        assert_eq!(a.port.count("answer "), 0);
        // Answered in the window: the card goes.
        a.apply(EngineEvent::Approved {
            id: "a".into(),
            approval: "p1".into(),
            decision: Some(alpaa_core::Decision::Allow),
        });
        let (lines, _) = draw(&mut a, 80, 24);
        assert!(!has(&lines, "Run this command?"));
        assert!(a.approval().is_none());
    });
}

/// Typed while a card waits: a card shown a moment takes the message as its answer, and the
/// status line says Enter does that; one that just came keeps Enter queuing, as it says.
#[test]
fn a_message_typed_while_a_card_waits_answers_it() {
    in_lang(Lang::Fr, || {
        let mut a = coding(Mode::Supervised);
        a.apply(EngineEvent::Turn {
            id: "a".into(),
            state: TurnState::Running,
            began: None,
        });
        a.apply(EngineEvent::Approval {
            id: "a".into(),
            approval: approval("p1", Need::Command, "git tag v1"),
        });
        let (lines, _) = draw(&mut a, 80, 24);
        type_text(&mut a, "non, ne tague pas");
        let (lines_typed, _) = draw(&mut a, 80, 24);
        assert!(has(&lines_typed, "mettre en file"), "a card that just came");
        assert!(!has(&lines, "répondre par ce message"));
        // Shown long enough, but typed into since it came, with no pause: it takes no message.
        age(&mut a);
        let (lines, _) = draw(&mut a, 80, 24);
        assert!(has(&lines, "mettre en file"), "typed through its coming");
        // A pause, then the answer typed: it takes the message, typing or not.
        a.tests_pause();
        type_text(&mut a, " du tout");
        let (lines, _) = draw(&mut a, 120, 40);
        show("fr 120x40 typed while a card waits", &lines);
        assert!(has(&lines, "Entrée répondre par ce message"));
        assert!(!has(&lines, "mettre en file"));
        // Sent, it names the card it answers.
        a.input(key(KeyCode::Enter));
        assert!(a.port.took("send_answer a non, ne tague pas du tout p1"));
    });
}

/// A message typed through a card's coming, with no pause, waits in the queue and leaves the
/// card waiting (AGENTS.md §3, "Focus"): Enter and Ctrl+Enter alike.
#[test]
fn a_message_typed_through_a_cards_coming_leaves_it_waiting() {
    in_lang(Lang::En, || {
        let mut a = coding(Mode::Supervised);
        a.apply(EngineEvent::Turn {
            id: "a".into(),
            state: TurnState::Running,
            began: None,
        });
        a.apply(EngineEvent::Approval {
            id: "a".into(),
            approval: approval("p1", Need::Command, "git tag v1"),
        });
        draw(&mut a, 80, 24);
        type_text(&mut a, "and add a test");
        age(&mut a);
        a.input(key(KeyCode::Enter));
        assert!(
            a.port
                .calls
                .borrow()
                .iter()
                .any(|c| c == "send a and add a test"),
            "{:?}",
            a.port.calls.borrow()
        );
        type_text(&mut a, "then push");
        a.input(Event::Key(KeyEvent::new(
            KeyCode::Enter,
            KeyModifiers::CONTROL,
        )));
        assert!(
            a.port
                .calls
                .borrow()
                .iter()
                .any(|c| c == "send a then push"),
            "{:?}",
            a.port.calls.borrow()
        );
    });
}

#[test]
fn the_waits_say_when_they_end_and_the_mode_fallen_back_to() {
    for (l, limit, retry, ran) in [
        (
            Lang::Fr,
            "Limite d'usage atteinte : la file repart toute seule dans 2 h 10.",
            "Le service ne répond pas, nouvel essai automatique…",
            "L'agent travaille en mode Auto",
        ),
        (
            Lang::En,
            "Usage limit reached: the queue resumes on its own in 2 h 10 min.",
            "The service is not answering, trying again on its own…",
            "The agent works in Auto mode",
        ),
    ] {
        in_lang(l, || {
            let mut a = coding(Mode::Full);
            a.apply(EngineEvent::Turn {
                id: "a".into(),
                state: TurnState::Waiting {
                    why: "limit".into(),
                    until: Some(at(12) + 10 * 60_000),
                    limit: true,
                    in_call: false,
                },
                began: None,
            });
            a.apply(EngineEvent::RanIn {
                id: "a".into(),
                mode: Mode::Auto,
            });
            for (w, h) in [(80, 24), (120, 40)] {
                let (lines, _) = draw(&mut a, w, h);
                show(&format!("{l:?} {w}x{h} limit wait"), &lines);
                assert!(
                    lines[h as usize - 1].contains(limit),
                    "{}",
                    lines[h as usize - 1]
                );
                assert!(has(&lines, ran));
            }
            a.apply(EngineEvent::Turn {
                id: "a".into(),
                state: TurnState::Waiting {
                    why: "503".into(),
                    until: None,
                    limit: false,
                    in_call: true,
                },
                began: None,
            });
            let (lines, _) = draw(&mut a, 120, 40);
            show(&format!("{l:?} 120x40 retry wait"), &lines);
            assert!(lines[39].contains(retry));
        });
    }
}

#[test]
fn an_answer_is_clicked() {
    in_lang(Lang::En, || {
        let mut a = coding(Mode::Supervised);
        a.apply(EngineEvent::Approval {
            id: "a".into(),
            approval: approval("p1", Need::Command, "ls"),
        });
        let (lines, _) = draw(&mut a, 120, 40);
        let deny = a.areas.answers[2];
        let row = row_of(&lines, "Deny").expect("the answers");
        assert_eq!(deny.y as usize, row);
        a.input(Event::Mouse(crossterm::event::MouseEvent {
            kind: crossterm::event::MouseEventKind::Down(crossterm::event::MouseButton::Left),
            column: deny.x + 1,
            row: deny.y,
            modifiers: KeyModifiers::NONE,
        }));
        assert!(a.port.took("answer a p1 Deny"));
    });
}

/// An approval in a conversation not shown: its row in the list says it waits on the user.
#[test]
fn an_approval_elsewhere_shows_in_the_list() {
    in_lang(Lang::En, || {
        let mut a = coding(Mode::Supervised);
        a.apply(EngineEvent::Turn {
            id: "b".into(),
            state: TurnState::Running,
            began: None,
        });
        a.apply(EngineEvent::Approval {
            id: "b".into(),
            approval: approval("p1", Need::Command, "ls"),
        });
        let (lines, _) = draw(&mut a, 120, 40);
        show("en 120x40 approval in another conversation", &lines);
        let row = row_of(&lines, "Plan de migration").expect("its row");
        let list_part: String = lines[row].chars().take(34).collect();
        assert!(list_part.trim_end().ends_with('△'), "{}", lines[row]);
        // Not on this conversation's screen.
        assert!(!has(&lines, "Run this command?"));
    });
}

/// Too narrow for the answers on one line: one under the other, each where a click finds it.
#[test]
fn the_answers_stack_on_a_narrow_screen() {
    in_lang(Lang::Fr, || {
        let mut a = coding(Mode::Supervised);
        a.apply(EngineEvent::Approval {
            id: "a".into(),
            approval: approval("p1", Need::Command, "ls"),
        });
        let (lines, _) = draw(&mut a, 44, 30);
        show("fr 44x30 approval, narrow", &lines);
        let rows: Vec<usize> = ["Autoriser", "Pour tout ce tour", "Refuser"]
            .iter()
            .map(|t| row_of(&lines, &format!("┃  {t}").replace("┃  ", "┃   ")).expect(t))
            .collect();
        assert_eq!(rows[1], rows[0] + 1);
        assert_eq!(rows[2], rows[1] + 1);
        let ys: Vec<u16> = a.areas.answers.iter().map(|r| r.y).collect();
        assert_eq!(ys, rows.iter().map(|r| *r as u16).collect::<Vec<_>>());
    });
}

#[test]
fn a_letter_on_the_card_goes_to_the_composer() {
    in_lang(Lang::En, || {
        let mut a = coding(Mode::Supervised);
        a.apply(EngineEvent::Approval {
            id: "a".into(),
            approval: approval("p1", Need::Other, "network access"),
        });
        a.input(key(KeyCode::Tab));
        assert_eq!(a.focus, Focus::Approval);
        type_text(&mut a, "y");
        assert_eq!(a.focus, Focus::Composer);
        assert_eq!(a.composer().map(|c| c.text.as_str()), Some("y"));
        let (lines, _) = draw(&mut a, 80, 24);
        assert!(has(&lines, "Allow this action?"));
    });
}

/// Enter that opened a conversation never answers the card waiting there, and no answer
/// highlighted elsewhere carries over.
#[test]
fn opening_a_conversation_with_enter_never_answers_its_card() {
    in_lang(Lang::En, || {
        let mut a = coding(Mode::Supervised);
        a.apply(EngineEvent::Approval {
            id: "b".into(),
            approval: approval("p1", Need::Command, "ls"),
        });
        a.choice = 2;
        a.input(key(KeyCode::Tab));
        // From "a", in its project: down past the heading of the conversations with no folder.
        a.input(key(KeyCode::Down));
        a.input(key(KeyCode::Down));
        a.input(key(KeyCode::Enter));
        assert_eq!(a.current.as_deref(), Some("b"));
        assert_eq!(a.choice, 0);
        a.input(key(KeyCode::Enter));
        assert_eq!(a.port.count("answer "), 0);
    });
}

/// A coding turn's calls read in one line, as in the window: what was done, then what runs
/// while the turn works, and what was cut short once it is over.
#[test]
fn a_coding_turn_says_what_its_calls_did() {
    use crate::app::tests::root;
    in_lang(Lang::Fr, || {
        let mut a = coding(Mode::Full);
        a.apply(EngineEvent::Messages {
            id: "a".into(),
            from: 2,
            roots: vec![
                root(2, alpaa_core::Kind::User, "Corrige le test"),
                root(
                    3,
                    alpaa_core::Kind::Tool,
                    r#"Read {"file_path":"src/a.rs"}"#,
                ),
                root(4, alpaa_core::Kind::Echo, "fn a() {}"),
                root(
                    5,
                    alpaa_core::Kind::Tool,
                    r#"Read {"file_path":"src/b.rs"}"#,
                ),
                root(6, alpaa_core::Kind::Echo, "fn b() {}"),
                root(
                    7,
                    alpaa_core::Kind::Tool,
                    r#"Bash {"command":"cargo test"}"#,
                ),
            ],
        });
        a.apply(EngineEvent::Turn {
            id: "a".into(),
            state: TurnState::Running,
            began: None,
        });
        let (lines, _) = draw(&mut a, 80, 24);
        show("fr 80x24 coding steps", &lines);
        assert!(has(&lines, "2 fichiers lus, 1 en cours"), "{lines:#?}");
        a.apply(EngineEvent::Turn {
            id: "a".into(),
            state: TurnState::Idle,
            began: None,
        });
        let (lines, _) = draw(&mut a, 80, 24);
        assert!(has(&lines, "2 fichiers lus, 1 interrompu"), "{lines:#?}");
        // a1pa closed during that turn: the next start resumes it after its note, which reads as
        // one quiet line in the interface's language, never the words the model got.
        a.apply(EngineEvent::Messages {
            id: "a".into(),
            from: 8,
            roots: vec![
                root(8, alpaa_core::Kind::Note, alpaa_engine::resume::NOTE),
                root(9, alpaa_core::Kind::Agent, "Les tests passent."),
            ],
        });
        let (lines, _) = draw(&mut a, 80, 24);
        show("fr 80x24 coding resumed", &lines);
        assert!(has(&lines, "il reprend ici"), "{lines:#?}");
        assert!(!has(&lines, "cut short"), "{lines:#?}");
    });
}

/// A chat connector still offers the agent's tool sets without changing a permission mode.
#[test]
fn no_mode_where_the_connector_only_chats() {
    in_lang(Lang::En, || {
        let mut a = coding(Mode::Supervised);
        a.connectors[0].modes.clear();
        let (lines, _) = draw(&mut a, 80, 24);
        assert!(!lines[21].ends_with("Supervised"), "{}", lines[21]);
        assert!(!a.actions().contains(&crate::app::Action::Mode));
        assert!(a.actions().contains(&crate::app::Action::AgentOptions));
        a.input(Event::Key(KeyEvent::new(
            KeyCode::BackTab,
            KeyModifiers::SHIFT,
        )));
        assert!(a.overlay.is_none());
        a.run(crate::app::Action::AgentOptions);
        assert!(matches!(&a.overlay, Some(Overlay::Modes(menu)) if menu.agent));
        assert_eq!(a.port.count("mode "), 0);
    });
}
