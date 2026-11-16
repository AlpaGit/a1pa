use alpaa_core::Mode;
use alpaa_engine::config::ConnectorKind;
use alpaa_engine::lang::Lang;
use crossterm::event::KeyCode;

use super::{draw, has, in_lang, key, show};
use crate::app::tests::{app, meta};
use crate::app::{Action, Overlay};
use crate::port::Msg;

#[test]
fn python_continuation_waits_for_the_actual_branch_and_deduplicates_requests() {
    let mut a = app();
    a.run(Action::ContinueWithPython(true));
    a.run(Action::ContinueWithPython(true));
    assert_eq!(a.port.count("python a true"), 1);
    assert_eq!(a.current.as_deref(), Some("a"));
    let mut made = meta("python-branch", "Python", 1);
    made.python_only = true;
    a.handle(Msg::PythonContinued {
        from: "a".into(),
        made: Some(Box::new(made)),
    });
    assert_eq!(a.current.as_deref(), Some("python-branch"));
    assert!(a.python_only());
    a.run(Action::ContinueWithPython(false));
    a.handle(Msg::PythonContinued {
        from: "python-branch".into(),
        made: None,
    });
    assert!(a.said_line.is_some());
    a.run(Action::ContinueWithPython(false));
    assert_eq!(a.port.count("python python-branch false"), 2);
}

#[test]
fn python_agent_menu_shows_actual_full_access_and_memory_in_both_languages() {
    for lang in [Lang::Fr, Lang::En] {
        in_lang(lang, || {
            let mut a = app();
            a.list.iter_mut().find(|m| m.id == "a").unwrap().python_only = true;
            a.connectors[0].config.kind = ConnectorKind::ChatgptAccount;
            a.set_mode(Some(Mode::Plan));
            a.set_compact(Some(false));
            assert_eq!(a.mode(), Mode::Full);
            assert_eq!(a.smart(), Some((true, true)));
            assert_eq!(a.port.count("mode a"), 0);
            a.run(Action::Mode);
            assert!(
                matches!(&a.overlay, Some(Overlay::Modes(menu)) if menu.python_only && !menu.agent)
            );
            let (permissions, _) = draw(&mut a, 80, 24);
            show(&format!("python-permissions-{lang:?}-80x24"), &permissions);
            assert!(has(&permissions, crate::texts::mode_full()));
            assert!(!has(&permissions, crate::texts::mode_plan()));
            assert!(!has(&permissions, alpaa_engine::python::said::leave()));
            let (permissions, _) = draw(&mut a, 120, 40);
            show(&format!("python-permissions-{lang:?}-120x40"), &permissions);
            a.input(key(KeyCode::Enter));
            assert_eq!(a.port.count("python a false"), 0);
            a.run(Action::AgentOptions);
            for (w, h) in [(80, 24), (120, 40)] {
                let (lines, _) = draw(&mut a, w, h);
                show(&format!("python-agent-{lang:?}-{w}x{h}"), &lines);
                assert!(has(&lines, alpaa_engine::python::said::leave()));
                assert!(has(&lines, "exec"));
            }
            a.input(key(KeyCode::Enter));
            assert_eq!(a.port.count("python a false"), 1);
        });
    }
}
