//! Copying in the terminal: text selected with the mouse in the thread is copied as the screen
//! shows it (no Markdown marks, no margin, bar or gutter, the lines cut for the width joined),
//! nothing moves while the button is held, and the last reply copies as written.

use std::time::Instant;

use alpaa_core::Kind;
use alpaa_engine::EngineEvent;
use alpaa_engine::lang::Lang;
use crossterm::event::{Event, KeyCode, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};

use super::{ctrl, draw, in_lang, key, row_of, show};
use crate::app::tests::{app, root};

const REPLY: &str = "Intro **strong** words that keep going for long enough to wrap past \
the width of the thread here, and on.\n\n- one item long enough to wrap past the width of the thread, so its next line goes on.\n\n```rust\nfn main() { let \
a_very_long_name_that_goes_past_the_end_of_the_line = 1; let another_one = 2; }\n```";

fn mouse(kind: MouseEventKind, column: u16, row: usize) -> Event {
    Event::Mouse(MouseEvent {
        kind,
        column,
        row: row as u16,
        modifiers: KeyModifiers::NONE,
    })
}

#[test]
fn a_selection_copies_what_the_screen_shows() {
    for l in [Lang::Fr, Lang::En] {
        in_lang(l, || {
            let mut a = app();
            a.apply(EngineEvent::Logged {
                id: "a".into(),
                roots: vec![root(2, Kind::User, "Show me"), root(3, Kind::Agent, REPLY)],
            });
            let (lines, _) = draw(&mut a, 80, 24);
            let (from, to) = (
                row_of(&lines, "Intro").unwrap(),
                row_of(&lines, "2; }").unwrap(),
            );
            let (left, right) = (a.areas.thread.x, a.areas.thread.right() - 1);
            a.input(mouse(MouseEventKind::Down(MouseButton::Left), left, from));
            a.input(mouse(MouseEventKind::Drag(MouseButton::Left), right, to));
            // Held: a reply that grows moves nothing under the selection.
            a.apply(EngineEvent::Delta {
                id: "a".into(),
                thought: false,
                text: "More words come in. ".repeat(40),
            });
            let (lines, _) = draw(&mut a, 80, 24);
            show(&format!("{l:?} 80x24 selecting"), &lines);
            assert_eq!(row_of(&lines, "Intro"), Some(from));
            a.input(mouse(MouseEventKind::Up(MouseButton::Left), right, to));
            draw(&mut a, 80, 24);
            let copied = a.take_copied(Instant::now()).unwrap();
            assert_eq!(
                copied,
                "Intro strong words that keep going for long enough to wrap past the width of the \
                 thread here, and on.\n\n- one item long enough to wrap past the width of the thread, so \
                 its next line goes on.\n\nfn main() { let \
                 a_very_long_name_that_goes_past_the_end_of_the_line = 1; let another_one = 2; }"
            );
            assert!(a.port.took(&format!("copy {copied}")));
            // Copied: the view stays where the selection was made.
            let (lines, _) = draw(&mut a, 80, 24);
            show(&format!("{l:?} 80x24 copied"), &lines);
            assert_eq!(row_of(&lines, "Intro"), Some(from));
        });
    }
}

/// Ctrl+C copies a selection again instead of stopping or quitting; Escape puts it away; Alt+C
/// copies the last reply as written; the terminal's own clipboard gets it by OSC 52.
#[test]
fn ctrl_c_copies_a_selection_and_alt_c_the_last_reply() {
    let mut a = app();
    a.apply(EngineEvent::Logged {
        id: "a".into(),
        roots: vec![root(2, Kind::User, "Show me"), root(3, Kind::Agent, REPLY)],
    });
    let (lines, _) = draw(&mut a, 80, 24);
    let row = row_of(&lines, "Intro").unwrap();
    let x = a.areas.thread.x;
    a.input(mouse(MouseEventKind::Down(MouseButton::Left), x, row));
    a.input(mouse(MouseEventKind::Drag(MouseButton::Left), x + 8, row));
    a.input(mouse(MouseEventKind::Up(MouseButton::Left), x + 8, row));
    draw(&mut a, 80, 24);
    assert_eq!(a.take_copied(Instant::now()).as_deref(), Some("Intro"));
    a.input(ctrl('c'));
    assert!(!a.quit, "a selection shows: Ctrl+C copies it");
    draw(&mut a, 80, 24);
    assert_eq!(a.take_copied(Instant::now()).as_deref(), Some("Intro"));
    a.input(key(KeyCode::Esc));
    assert!(a.selection.is_none());
    // Let go with Ctrl down: the selection ends all the same, never left held.
    let ctrl_up = Event::Mouse(MouseEvent {
        kind: MouseEventKind::Up(MouseButton::Left),
        column: x + 8,
        row: row as u16,
        modifiers: KeyModifiers::CONTROL,
    });
    a.input(mouse(MouseEventKind::Down(MouseButton::Left), x, row));
    a.input(mouse(MouseEventKind::Drag(MouseButton::Left), x + 8, row));
    a.input(ctrl_up);
    assert!(a.selection.is_some_and(|s| !s.held));

    a.input(Event::Key(crossterm::event::KeyEvent::new(
        KeyCode::Char('c'),
        KeyModifiers::ALT,
    )));
    assert_eq!(a.take_copied(Instant::now()).as_deref(), Some(REPLY));
    let mut out = Vec::new();
    crate::term::copy(&mut out, "hé");
    assert_eq!(out, b"\x1b]52;c;aMOp\x1b\\");
}

/// What only decorates is left out of a copy: a quote's bars, a rule and the air above it, a
/// quiet line's mark, a card's lines of air and a failure's key, the thought's bar; a table's cells come apart by a
/// tab, as a spreadsheet takes them.
#[test]
fn a_copy_leaves_the_decoration_out() {
    use alpaa_engine::{Failure, FailureKind};
    // The words of the engine's and the terminal's language, the same for both.
    for l in [Lang::Fr, Lang::En] {
        in_lang(l, || {
            let mut a = app();
            a.apply(EngineEvent::Logged {
                id: "a".into(),
                roots: vec![
                    root(2, Kind::User, "Show me"),
                    root(
                        3,
                        Kind::Agent,
                        "> Quoted **line**  \n> and after a break\n>\n> | a | bb |\n> |---|---|\n> | 1 | 2 |\n\n\
                 ---\n\nAfter.",
                    ),
                    root(4, Kind::Note, alpaa_engine::resume::NOTE),
                ],
            });
            let copy = |a: &mut crate::app::App<_>, last: &str| {
                let (lines, _) = draw(a, 80, 40);
                let (from, to) = (
                    row_of(&lines, "Show me").unwrap(),
                    row_of(&lines, last).unwrap(),
                );
                let (left, right) = (a.areas.thread.x, a.areas.thread.right() - 1);
                a.input(mouse(MouseEventKind::Down(MouseButton::Left), left, from));
                a.input(mouse(MouseEventKind::Drag(MouseButton::Left), right, to));
                a.input(mouse(MouseEventKind::Up(MouseButton::Left), right, to));
                draw(a, 80, 40);
                a.take_copied(Instant::now()).unwrap()
            };
            let note = alpaa_engine::resume::line(alpaa_engine::resume::NOTE);
            let reply = format!(
                "Show me\n\nQuoted line\nand after a break\n\na\tbb\n1\t2\n\nAfter.\n\n{note}"
            );
            a.apply(EngineEvent::Failure {
                id: "a".into(),
                failure: Failure {
                    kind: FailureKind::Refused,
                    text: "the CLI ended without an answer".into(),
                    connector: None,
                    folder: None,
                },
            });
            assert_eq!(
                copy(&mut a, "without an answer"),
                format!(
                    "{reply}\n\n{}\nthe CLI ended without an answer",
                    crate::texts::failure_refused()
                )
            );
            a.apply(EngineEvent::Delta {
                id: "a".into(),
                thought: true,
                text: "Weighing the two sides".into(),
            });
            assert_eq!(
                copy(&mut a, "Weighing"),
                format!(
                    "{reply}\n\n{} Weighing the two sides",
                    crate::texts::thought_label()
                )
            );
        });
    }
}

/// A copy joins again what was cut for the width (a quiet line, a table too wide shown as
/// records, an approval's command and its reason) and leaves out what only answers an approval:
/// its mark, its title, the `$` before a command, the answers and their keys.
#[test]
fn a_copy_joins_what_was_cut_and_leaves_the_answers_out() {
    use alpaa_core::{Mode, Need};
    use alpaa_engine::TurnState;

    use super::agent::{approval, coding};
    for l in [Lang::Fr, Lang::En] {
        in_lang(l, || {
            let mut a = coding(Mode::Supervised);
            a.apply(EngineEvent::Logged {
                id: "a".into(),
                roots: vec![
                    root(2, Kind::User, "Show me"),
                    root(
                        3,
                        Kind::Agent,
                        "| name | what it does |\n|---|---|\n| alpha | a cell long enough to wrap \
                         past the width of the thread |\n\n> | k | what it holds |\n> |---|---|\n> \
                         | x | a quoted cell that runs past the width |",
                    ),
                    root(4, Kind::Note, alpaa_engine::resume::NOTE),
                ],
            });
            a.apply(EngineEvent::Turn {
                id: "a".into(),
                state: TurnState::Running,
                began: None,
            });
            let mut ask = approval(
                "p1",
                Need::Command,
                "cargo test --workspace --all-targets -- --nocapture",
            );
            ask.why = Some("Supervised mode asks before every command.".into());
            a.apply(EngineEvent::Approval {
                id: "a".into(),
                approval: ask,
            });
            let (lines, _) = draw(&mut a, 40, 48);
            show(&format!("{l:?} 40x48 copy cut"), &lines);
            // Cut for the width on screen: the note's line, the record's cell, the command.
            assert!(row_of(&lines, "past the width").is_some());
            let (from, to) = (
                row_of(&lines, "Show me").unwrap(),
                row_of(&lines, crate::texts::answer_allow()).unwrap(),
            );
            let (left, right) = (a.areas.thread.x, a.areas.thread.right() - 1);
            a.input(mouse(MouseEventKind::Down(MouseButton::Left), left, from));
            a.input(mouse(MouseEventKind::Drag(MouseButton::Left), right, to));
            a.input(mouse(MouseEventKind::Up(MouseButton::Left), right, to));
            draw(&mut a, 40, 48);
            let note = alpaa_engine::resume::line(alpaa_engine::resume::NOTE);
            assert_eq!(
                a.take_copied(Instant::now()).unwrap(),
                format!(
                    "Show me\n\nname: alpha\nwhat it does: a cell long enough to wrap past the \
                     width of the thread\n\nk: x\nwhat it holds: a quoted cell that runs past the \
                     width\n\n{note}\n\ncargo test --workspace --all-targets -- \
                     --nocapture\n\nSupervised mode asks before every command."
                )
            );
        });
    }
}
