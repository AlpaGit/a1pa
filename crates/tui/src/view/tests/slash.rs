//! The list of `/` commands above the field while the word is typed: each command by its name
//! and what it does, the one chosen marked.

use alpaa_engine::lang::Lang;

use super::{draw, has, in_lang, show};
use crate::app::tests::{app, type_text};

#[test]
fn the_list_of_commands_shows_above_the_field() {
    for (l, about) in [
        (Lang::Fr, "Renommer la conversation"),
        (Lang::En, "Rename the conversation"),
    ] {
        in_lang(l, || {
            let mut a = app();
            type_text(&mut a, "/r");
            for (w, h) in [(80, 24), (120, 40)] {
                let (lines, _) = draw(&mut a, w, h);
                show(&format!("{l:?} {w}x{h} slash"), &lines);
                assert!(has(&lines, about), "{about}");
            }
        });
    }
}

/// A command of the conversation's CLI is marked with its name, a saved prompt as one; a palette
/// query that starts with `/` lists a1pa's commands by their names.
#[test]
fn the_clis_commands_and_the_palette() {
    for l in [Lang::Fr, Lang::En] {
        in_lang(l, || {
            let mut a = app();
            a.list.iter_mut().find(|m| m.id == "a").unwrap().smart.on = Some(false);
            a.connectors[0].commands = vec![alpaa_engine::slash::OfferedCommand {
                name: "review".into(),
                description: "Review a pull request".into(),
                hint: String::new(),
                aliases: Vec::new(),
            }];
            a.slash.templates = vec![alpaa_engine::slash::Template {
                name: "revue".into(),
                about: "Relire la branche en cours".into(),
                model: None,
                body: "Relis la branche.".into(),
            }];
            type_text(&mut a, "/re");
            for (w, h) in [(80, 24), (120, 40)] {
                let (lines, _) = draw(&mut a, w, h);
                show(&format!("{l:?} {w}x{h} slash-cli"), &lines);
                assert!(has(&lines, "Claude Code"));
                assert!(has(&lines, alpaa_engine::slash::said::saved_prompt()));
            }
            a.drafts.get_mut("a").unwrap().take();
            a.input(crate::app::tests::ctrl('k'));
            type_text(&mut a, "/the");
            for (w, h) in [(80, 24), (120, 40)] {
                let (lines, _) = draw(&mut a, w, h);
                show(&format!("{l:?} {w}x{h} slash-palette"), &lines);
                assert!(has(&lines, "/theme"));
            }
        });
    }
}
