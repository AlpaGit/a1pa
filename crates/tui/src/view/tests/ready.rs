//! The ready-made agents (`alpaa_engine::ready`), as the window's settings show them: their
//! dialog from the settings' Agents section lists the four with what each takes now; one opened
//! changes its model, its mode, its note and whether the agents see it, and goes back to default
//! with an undo.

use alpaa_engine::lang::Lang;
use alpaa_engine::setting_list::Section;
use crossterm::event::KeyCode;

use super::{ctrl, draw, has, in_lang, key, row_of, show};
use crate::app::Overlay;
use crate::app::tests::{app, pick, type_text};

#[test]
fn the_ready_agents_say_what_each_takes_from_the_settings_agents_section() {
    in_lang(Lang::Fr, || {
        let mut a = app();
        a.input(ctrl('k'));
        type_text(&mut a, "Réglages");
        a.input(key(KeyCode::Enter));
        let agents = a
            .settings_sections()
            .iter()
            .position(|s| *s == Section::Agents);
        for _ in 0..agents.expect("the Agents section") {
            a.input(key(KeyCode::Down));
        }
        a.input(key(KeyCode::Enter));
        show("fr 120x40 the settings' agents", &draw(&mut a, 120, 40).0);
        let (lines, _) = draw(&mut a, 80, 24);
        show("fr 80x24 the settings' agents", &lines);
        let target = a
            .settings_lines(Section::Agents)
            .iter()
            .position(|line| line.title == alpaa_engine::ready::said::ready_title())
            .expect("the ready-made agents setting");
        assert!(matches!(&a.overlay, Some(Overlay::Settings(d))
            if d.section == Some(Section::Agents) && d.sel == 0));
        // Follow the settings' real order, including bench and limits rows before coding agents.
        for _ in 0..target {
            a.input(key(KeyCode::Down));
        }
        let (lines, _) = draw(&mut a, 80, 24);
        assert!(
            has(&lines, alpaa_engine::ready::said::ready_title()),
            "{lines:#?}"
        );
        assert!(matches!(&a.overlay, Some(Overlay::Settings(d)) if d.sel == target));
        a.input(key(KeyCode::Enter));
        assert!(matches!(&a.overlay, Some(Overlay::Ready(d)) if d.agent.is_none()));
        for (w, h) in [(80, 24), (120, 40)] {
            let (lines, _) = draw(&mut a, w, h);
            show(&format!("fr {w}x{h} the ready-made agents"), &lines);
            assert!(has(&lines, "suit tes connecteurs"), "{lines:#?}");
            // Each one by what it takes for a new conversation: the Reviewer on another provider.
            let reviewer = row_of(&lines, "Relecteur").expect("its row");
            assert!(
                lines[reviewer].contains("Automatique\u{a0}: GPT"),
                "{lines:#?}"
            );
            let explorer = row_of(&lines, "Explorateur").expect("its row");
            assert!(
                lines[explorer].contains("Automatique\u{a0}: Haiku"),
                "{lines:#?}"
            );
            assert!(
                has(&lines, "Trouver dans le code ou les docs"),
                "{lines:#?}"
            );
        }
        // One opened: its lines; back to default in its place, inert while it changed nothing.
        a.input(key(KeyCode::Down));
        a.input(key(KeyCode::Down));
        a.input(key(KeyCode::Enter));
        for (w, h) in [(80, 24), (120, 40)] {
            let (lines, _) = draw(&mut a, w, h);
            show(&format!("fr {w}x{h} the reviewer"), &lines);
            assert!(has(&lines, "Proposé aux agents"), "{lines:#?}");
            assert!(has(&lines, "Plan"), "{lines:#?}");
            assert!(has(&lines, "Revenir au défaut"), "{lines:#?}");
        }
        a.input(key(KeyCode::End));
        a.input(key(KeyCode::Enter));
        assert_eq!(a.port.count("ready "), 0, "{:?}", a.port.calls);
        // Escape: the four, on the one left; then the settings' section it came from.
        a.input(key(KeyCode::Esc));
        assert!(matches!(&a.overlay, Some(Overlay::Ready(d)) if d.agent.is_none() && d.sel == 2));
        a.input(key(KeyCode::Esc));
        assert!(matches!(&a.overlay, Some(Overlay::Settings(d)) if d.section.is_some()));
    });
}

/// From its palette entry: a model fixed among the connectors' (found by the words typed), the
/// mode, its note and hidden from the agents, each sent to the host; then back to default, which
/// Ctrl+Z undoes.
#[test]
fn an_agent_changed_goes_back_to_default_and_ctrl_z_puts_it_back() {
    in_lang(Lang::En, || {
        let mut a = app();
        a.input(ctrl('k'));
        type_text(&mut a, "Ready-made agent: Explorer");
        a.input(key(KeyCode::Enter));
        a.input(key(KeyCode::Enter));
        let (lines, _) = draw(&mut a, 80, 24);
        show("en 80x24 the explorer's models", &lines);
        assert!(has(&lines, "* Automatic"), "{lines:#?}");
        assert!(
            has(&lines, "The light model of the conversation's connector"),
            "{lines:#?}"
        );
        assert!(has(&lines, "OpenAI"), "{lines:#?}");
        type_text(&mut a, "gpt");
        a.input(key(KeyCode::Enter));
        assert_eq!(
            a.port.count("ready explorer Some(\"openai\")"),
            1,
            "{:?}",
            a.port.calls
        );
        // Its effort: the levels the model takes, its own (low) in force.
        a.input(key(KeyCode::Down));
        a.input(key(KeyCode::Enter));
        let (lines, _) = draw(&mut a, 80, 24);
        show("en 80x24 the explorer's efforts", &lines);
        assert!(has(&lines, "* Low"), "{lines:#?}");
        a.input(key(KeyCode::Esc));
        // Its mode: Plan by default; Supervised taken.
        a.input(key(KeyCode::Down));
        a.input(key(KeyCode::Enter));
        a.input(key(KeyCode::Down));
        a.input(key(KeyCode::Enter));
        assert!(
            a.port
                .calls
                .borrow()
                .last()
                .is_some_and(|c| c.contains("Some(Supervised)"))
        );
        // Its note, then hidden from the agents.
        a.input(key(KeyCode::Down));
        a.input(key(KeyCode::Enter));
        type_text(&mut a, "For long searches");
        a.input(key(KeyCode::Enter));
        a.input(key(KeyCode::Down));
        a.input(key(KeyCode::Enter));
        let (lines, _) = draw(&mut a, 80, 24);
        show("en 80x24 the explorer changed", &lines);
        assert!(has(&lines, "For long searches"), "{lines:#?}");
        assert!(has(&lines, "Back to default"), "{lines:#?}");
        let last = a.port.calls.borrow().last().cloned().unwrap_or_default();
        assert!(last.contains("Some(\"For long searches\") true"), "{last}");
        a.input(key(KeyCode::Esc));
        let (lines, _) = draw(&mut a, 80, 24);
        let explorer = row_of(&lines, "Explorer").expect("its row");
        assert!(
            lines[explorer].contains("Hidden from the agents"),
            "{lines:#?}"
        );
        // Back to default: nothing left of it, offered to undo; Ctrl+Z puts it all back.
        a.input(key(KeyCode::Enter));
        a.input(key(KeyCode::End));
        a.input(key(KeyCode::Enter));
        assert!(
            a.port.took("ready explorer None None None None None false"),
            "{:?}",
            a.port.calls
        );
        let (lines, _) = draw(&mut a, 80, 24);
        show("en 80x24 the explorer back to default", &lines);
        assert!(has(&lines, "\"Explorer\" back to default"), "{lines:#?}");
        // Back to default again: nothing left to put back, nothing sent.
        let sent = a.port.count("ready ");
        a.input(key(KeyCode::Enter));
        assert_eq!(a.port.count("ready "), sent, "{:?}", a.port.calls);
        a.input(ctrl('z'));
        let last = a.port.calls.borrow().last().cloned().unwrap_or_default();
        assert!(
            last.starts_with("ready explorer Some(\"openai\")") && last.ends_with("true"),
            "{last}"
        );
        assert!(a.order.agents.first().is_some_and(|c| c.hidden));
    });
}

/// The Worker's own effort is the conversation's: what a new conversation starts on is not
/// shown as its own, and "Its own" stays the one in force.
#[test]
fn the_workers_own_effort_is_the_conversations_whatever_a_new_one_takes() {
    in_lang(Lang::En, || {
        let mut a = app();
        a.order.default_pick = Some(alpaa_core::Pick {
            effort: Some("high".into()),
            ..pick("claude", "opus")
        });
        a.input(ctrl('k'));
        type_text(&mut a, "Ready-made agent: Worker");
        a.input(key(KeyCode::Enter));
        for (w, h) in [(80, 24), (120, 40)] {
            let (lines, _) = draw(&mut a, w, h);
            show(&format!("en {w}x{h} the worker"), &lines);
            let effort = row_of(&lines, "Effort").expect("its effort");
            assert!(lines[effort].contains("Its own"), "{lines:#?}");
        }
        a.input(key(KeyCode::Down));
        a.input(key(KeyCode::Enter));
        let (lines, _) = draw(&mut a, 80, 24);
        show("en 80x24 the worker's efforts", &lines);
        assert!(has(&lines, "* Its own"), "{lines:#?}");
    });
}
