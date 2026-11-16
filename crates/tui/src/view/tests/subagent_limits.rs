//! Editing actual counts, invalid input, inheritance and the minimum terminal's controls.

use std::num::NonZeroU32;

use alpaa_engine::lang::Lang;
use alpaa_engine::subchats::limits::{Limits, Status};
use crossterm::event::KeyCode;

use super::{ctrl, draw, has, in_lang, key, show};
use crate::app::tests::{app, type_text};
use crate::app::{Action, Overlay};

#[test]
fn subagent_counts_accept_arbitrary_positive_values_and_leave_invalid_input_unapplied() {
    in_lang(Lang::Fr, || {
        let mut a = app();
        a.run(Action::GlobalSubagentLimits);
        a.input(key(KeyCode::Enter));
        type_text(&mut a, "70000");
        a.input(key(KeyCode::Enter));
        assert_eq!(a.port.count("setting Subagents"), 1);
        assert!(
            matches!(&a.overlay, Some(Overlay::SubagentLimits(d)) if d.status.unwrap().limits.total == NonZeroU32::new(70000))
        );
        for (w, h) in [(80, 24), (120, 40)] {
            let (lines, _) = draw(&mut a, w, h);
            show(&format!("subagent-limits-fr-{w}x{h}"), &lines);
            assert!(has(&lines, "70000"));
            assert!(has(&lines, "Par agent"));
        }
        a.input(key(KeyCode::Down));
        a.input(key(KeyCode::Enter));
        type_text(&mut a, "0");
        a.input(key(KeyCode::Enter));
        assert_eq!(a.port.count("setting Subagents"), 1);
        let (lines, _) = draw(&mut a, 80, 24);
        show("subagent-limits-invalid-fr-80x24", &lines);
        assert!(matches!(&a.overlay, Some(Overlay::SubagentLimits(d)) if d.error.is_some()));
        a.input(key(KeyCode::Esc));
        // Empty means unlimited, without a special maximum or a fixed list of presets.
        a.input(key(KeyCode::Up));
        a.input(key(KeyCode::Enter));
        a.input(ctrl('w'));
        a.input(key(KeyCode::Enter));
        assert!(
            matches!(&a.overlay, Some(Overlay::SubagentLimits(d)) if d.status.unwrap().limits.total.is_none())
        );
    });
}

#[test]
fn subagent_controls_show_the_local_choice_beside_the_stricter_inherited_bound() {
    in_lang(Lang::En, || {
        let mut a = app();
        let id = a.current.clone().unwrap();
        a.subagent_limits = Some((
            id,
            Status {
                own: Some(Limits {
                    total: NonZeroU32::new(9),
                    ..Limits::default()
                }),
                limits: Limits {
                    total: NonZeroU32::new(3),
                    ..Limits::default()
                },
                total_active: 2,
                each_active: 1,
            },
        ));
        a.run(Action::SubagentLimits);
        for (w, h) in [(80, 24), (120, 40)] {
            let (lines, _) = draw(&mut a, w, h);
            show(&format!("subagent-limits-inherited-en-{w}x{h}"), &lines);
            assert!(has(&lines, "In total: 9"));
            assert!(has(&lines, "Follow parent"));
        }
    });
}
