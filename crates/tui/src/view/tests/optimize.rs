//! "Optimize the instructions" in the terminal's palette: offered once the host says what the
//! conversation shown has, on the agent offered first, another found by its name; what came of
//! it in the status line; the files of a work put back.

use alpaa_core::{Mode, Pick};
use alpaa_engine::lang::Lang;
use alpaa_engine::optimize::{Agent, Found, Instructions, Refused};
use crossterm::event::KeyCode;

use super::agent::coding;
use super::{ctrl, draw, has, in_lang, key, show};
use crate::port::Msg;

fn type_text(a: &mut crate::app::App<crate::app::tests::FakePort>, text: &str) {
    for c in text.chars() {
        a.input(key(KeyCode::Char(c)));
    }
}

fn agent(connector: &str, label: &str) -> Agent {
    Agent {
        pick: Pick {
            connector: connector.into(),
            model: "m".into(),
            effort: None,
            speed: None,
        },
        label: label.into(),
        ready: true,
    }
}

#[test]
fn the_instructions_are_offered_started_and_put_back() {
    for (l, action, with, starting) in [
        (
            Lang::Fr,
            "Optimiser les instructions",
            "avec GPT-6.1 Sol",
            "Préparation",
        ),
        (
            Lang::En,
            "Optimize instructions",
            "with GPT-6.1 Sol",
            "Preparing",
        ),
    ] {
        in_lang(l, || {
            let mut a = coding(Mode::Full);
            a.input(ctrl('k'));
            assert!(
                a.port.took("instructions a"),
                "asked when the palette opens"
            );
            a.handle(Msg::Instructions {
                id: "a".into(),
                found: Instructions {
                    files: vec![Found {
                        folder: "C:/work".into(),
                        rel: "AGENTS.md".into(),
                        bytes: 70_000,
                    }],
                    agents: vec![
                        agent("claude", "Opus 5.5 Claude perso"),
                        agent("chatgpt", "GPT-6.1 Sol ChatGPT travail"),
                    ],
                    kept: false,
                    growing: None,
                    settled: Vec::new(),
                    rules: Vec::new(),
                },
            });
            type_text(&mut a, &action[..8]);
            for (w, h) in [(80, 24), (120, 40)] {
                let (lines, _) = draw(&mut a, w, h);
                show(&format!("{l:?} {w}x{h} optimize-palette"), &lines);
                assert!(has(&lines, action));
                assert!(has(&lines, with), "another agent, found by its name");
            }
            a.input(key(KeyCode::Enter));
            assert!(a.port.took("optimize a None"), "on the agent offered first");
            let (lines, _) = draw(&mut a, 120, 40);
            show(&format!("{l:?} 120x40 optimize-starting"), &lines);
            assert!(has(&lines, starting));
            a.handle(Msg::Optimized {
                id: "a".into(),
                started: Err(Refused::NoAgent),
            });
            let (lines, _) = draw(&mut a, 120, 40);
            show(&format!("{l:?} 120x40 optimize-refused"), &lines);
            assert!(!has(&lines, starting));
            // A work whose files are kept: put back from the palette, said in the status line.
            a.handle(Msg::Instructions {
                id: "a".into(),
                found: Instructions {
                    kept: true,
                    ..Instructions::default()
                },
            });
            a.input(ctrl('k'));
            type_text(&mut a, &alpaa_engine::optimize::said::optimize_undo()[..6]);
            a.input(key(KeyCode::Enter));
            assert!(a.port.took("optimize undo a"));
            a.handle(Msg::OptimizeUndone {
                id: "a".into(),
                done: Ok(alpaa_engine::optimize::Undone { put: 3, left: 1 }),
            });
            let (lines, _) = draw(&mut a, 120, 40);
            show(&format!("{l:?} 120x40 optimize-undone"), &lines);
            assert!(has(&lines, "(3)"), "the files put back counted");
            let left = alpaa_engine::optimize::said::optimize_left().replace("{n}", "1");
            assert!(has(&lines, &left), "and those left");
        });
    }
}

/// A file too large, or one that grows fast, offers the action in a quiet status line; a work's
/// own conversation (its files kept) offers nothing.
#[test]
fn a_large_or_growing_file_offers_the_action_in_the_status_line() {
    for (l, palette, grows, grown) in [
        (
            Lang::Fr,
            "Ctrl+K pour l'optimiser",
            "AGENTS.md grossit vite",
            "AGENTS.md a regrossi",
        ),
        (
            Lang::En,
            "Ctrl+K to optimize it",
            "AGENTS.md grows fast",
            "AGENTS.md grew again",
        ),
    ] {
        in_lang(l, || {
            let mut a = coding(Mode::Full);
            let file = |bytes| Found {
                folder: "C:/work".into(),
                rel: "AGENTS.md".into(),
                bytes,
            };
            let mut found = Instructions {
                files: vec![file(70_000)],
                agents: vec![agent("claude", "Opus 5.5 Claude perso")],
                kept: false,
                growing: None,
                settled: Vec::new(),
                rules: Vec::new(),
            };
            a.handle(Msg::Instructions {
                id: "a".into(),
                found: found.clone(),
            });
            let (lines, _) = draw(&mut a, 120, 40);
            show(&format!("{l:?} 120x40 optimize-offer"), &lines);
            assert!(has(&lines, palette) && has(&lines, "AGENTS.md "));
            found.files = vec![file(30_000)];
            found.growing = Some(file(30_000));
            a.handle(Msg::Instructions {
                id: "a".into(),
                found: found.clone(),
            });
            let (lines, _) = draw(&mut a, 80, 24);
            show(&format!("{l:?} 80x24 optimize-growing"), &lines);
            assert!(has(&lines, grows));
            // Optimized before: offered by its growth since, and said so.
            found.settled = vec![file(0).path()];
            a.handle(Msg::Instructions {
                id: "a".into(),
                found: found.clone(),
            });
            let (lines, _) = draw(&mut a, 120, 40);
            show(&format!("{l:?} 120x40 optimize-grown"), &lines);
            assert!(has(&lines, grown), "{lines:#?}");
            found.settled.clear();
            found.kept = true;
            a.handle(Msg::Instructions {
                id: "a".into(),
                found: found.clone(),
            });
            let (lines, _) = draw(&mut a, 120, 40);
            assert!(!has(&lines, palette), "a work's own conversation");
            // Once the palette has been opened there, the line has told where the action is.
            found.kept = false;
            a.input(ctrl('k'));
            a.input(key(KeyCode::Esc));
            a.handle(Msg::Instructions {
                id: "a".into(),
                found,
            });
            let (lines, _) = draw(&mut a, 120, 40);
            assert!(!has(&lines, palette), "the palette opened: the line goes");
        });
    }
}
