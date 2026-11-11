//! The skills in the terminal: each with its state in the conversation shown (and what made it
//! so) and how the user wants it, changed at once and sent to the host; an answer to an earlier
//! read never undoes the mode just chosen.

use alpaa_engine::lang::Lang;
use alpaa_engine::skills::{Mode, Reason, SkillView, Skills, State};
use crossterm::event::KeyCode;

use super::{ctrl, draw, has, in_lang, key, show};
use crate::app::Overlay;
use crate::app::tests::{app, type_text};
use crate::port::Msg;

fn view(name: &str, state: State, mode: Mode) -> SkillView {
    SkillView {
        name: name.into(),
        description: format!("Use when the task is about {name}."),
        own: name == "deploy",
        mode,
        state,
        reason: (name == "rust").then(|| Reason {
            file: Some("Cargo.toml".into()),
            folder: "a1pa".into(),
        }),
    }
}

fn skills(reaches: bool, rust: Mode) -> Skills {
    Skills {
        reaches,
        list: vec![
            view("natural-writing", State::Present, Mode::Auto),
            view("rust", State::Present, rust),
            view("deploy", State::Offered, Mode::Auto),
        ],
    }
}

#[test]
fn the_skills_dialog_sets_a_mode_at_once() {
    for (l, present, yours, unreached) in [
        (
            Lang::En,
            "present: Cargo.toml in a1pa",
            "deploy (yours)",
            "nothing goes",
        ),
        (
            Lang::Fr,
            "présent : Cargo.toml dans a1pa",
            "deploy (à toi)",
            "rien ne part",
        ),
    ] {
        in_lang(l, || {
            let mut a = app();
            a.input(ctrl('k'));
            type_text(&mut a, "skills");
            a.input(key(KeyCode::Enter));
            assert!(matches!(a.overlay, Some(Overlay::Skills(_))));
            assert!(
                a.port.took("read skills a 1"),
                "read for the conversation shown"
            );
            a.handle(Msg::Skills(1, skills(true, Mode::Auto)));
            for (w, h) in [(120, 40), (80, 24)] {
                let (lines, _) = draw(&mut a, w, h);
                show(&format!("{l:?} {w}x{h} skills"), &lines);
                assert!(has(&lines, "Skills"));
                assert!(has(&lines, present), "{lines:?}");
                assert!(has(&lines, yours), "{lines:?}");
                assert!(has(&lines, "Use when the task is about natural-writing."));
                assert!(!has(&lines, unreached));
            }
            a.input(key(KeyCode::Down));
            a.input(key(KeyCode::Left));
            assert!(a.port.took("skill rust Off"));
            assert!(a.port.took("read skills a 2"));
            assert_eq!(a.skills.list[1].mode, Mode::Off);
            // The answer to the first read comes late: it is not the last asked for.
            a.handle(Msg::Skills(1, skills(true, Mode::Auto)));
            assert_eq!(a.skills.list[1].mode, Mode::Off);
            a.handle(Msg::Skills(2, skills(false, Mode::Off)));
            let (lines, _) = draw(&mut a, 120, 40);
            show(&format!("{l:?} 120x40 skills unreached"), &lines);
            assert!(has(&lines, unreached), "{lines:?}");
            a.input(key(KeyCode::Char('o')));
            assert!(a.port.took("open skills folder"));
        });
    }
}
