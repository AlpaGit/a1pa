//! The rules a project keeps in one tool only, in the terminal's palette: all at once, each found
//! by its words; what came of adding them in the status line, offered back a moment (Ctrl+Z).

use alpaa_core::Mode;
use alpaa_engine::lang::Lang;
use alpaa_engine::optimize::Instructions;
use alpaa_engine::tool_rules::{Source, ToolRule, add::Added};
use crossterm::event::KeyCode;

use super::agent::coding;
use super::{ctrl, draw, has, in_lang, key, show};
use crate::port::Msg;

fn rule(title: &str, text: &str) -> ToolRule {
    ToolRule {
        source: Source::ClaudeMemory,
        title: title.into(),
        about: String::new(),
        text: text.into(),
        path: format!("C:/claude/{title}.md").into(),
        folder: "C:/work".into(),
    }
}

#[test]
fn the_rules_kept_in_one_tool_are_offered_added_and_taken_back() {
    for (l, all, one, added) in [
        (
            Lang::Fr,
            "Ajouter les 2 règles à AGENTS.md",
            "Ajouter à AGENTS.md : pnpm",
            "2 règles ajoutées à AGENTS.md",
        ),
        (
            Lang::En,
            "Add the 2 rules to AGENTS.md",
            "Add to AGENTS.md: pnpm",
            "2 rules added to AGENTS.md",
        ),
    ] {
        in_lang(l, || {
            let mut a = coding(Mode::Full);
            a.input(ctrl('k'));
            a.handle(Msg::Instructions {
                id: "a".into(),
                found: Instructions {
                    rules: vec![rule("tests", "Run the tests."), rule("pnpm", "Use pnpm.")],
                    ..Instructions::default()
                },
            });
            for c in "AGENTS".chars() {
                a.input(key(KeyCode::Char(c)));
            }
            for (w, h) in [(80, 24), (120, 40)] {
                let (lines, _) = draw(&mut a, w, h);
                show(&format!("{l:?} {w}x{h} rules-palette"), &lines);
                assert!(
                    has(&lines, all) && has(&lines, one),
                    "all at once, and each"
                );
            }
            for _ in 0.."AGENTS".len() {
                a.input(key(KeyCode::Backspace));
            }
            for c in "pnpm".chars() {
                a.input(key(KeyCode::Char(c)));
            }
            let (lines, _) = draw(&mut a, 120, 40);
            show(&format!("{l:?} 120x40 rules-found"), &lines);
            assert!(has(&lines, one));
            a.input(key(KeyCode::Enter));
            assert!(a.port.took("add rules 1"));
            a.handle(Msg::RulesAdded(Ok(vec![Added {
                path: "C:/work/AGENTS.md".into(),
                before: Some("# Rules\n".into()),
                after: "# Rules\n\n## tests\n\nRun the tests.\n\n## pnpm\n\nUse pnpm.\n".into(),
                rules: 2,
            }])));
            for (w, h) in [(80, 24), (120, 40)] {
                let (lines, _) = draw(&mut a, w, h);
                show(&format!("{l:?} {w}x{h} rules-added"), &lines);
                assert!(has(&lines, added), "offered back a moment");
            }
            a.input(ctrl('z'));
            assert!(a.port.took("rules undo 1"));
        });
    }
}
