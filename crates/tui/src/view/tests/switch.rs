//! The automatic switch in the terminal: its dialog (on or off, its strategy, its thresholds,
//! its list with each account's own threshold, each changed at once and sent to the engine, a
//! connector moved in the user's order), the palette's entries for the rotation and the
//! project's account, and the Usage page's moves of the day.

use alpaa_engine::config::ConnectorKind;
use alpaa_engine::lang::Lang;
use crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers};

use super::{ctrl, draw, has, in_lang, key, show};
use crate::app::Overlay;
use crate::app::tests::{app, connector, type_text};

fn shift(code: KeyCode) -> Event {
    Event::Key(KeyEvent::new(code, KeyModifiers::SHIFT))
}

/// A second account beside the test's, the switch on.
fn with_switch() -> crate::app::App<crate::app::tests::FakePort> {
    let mut a = app();
    a.connectors.push(connector(
        "work",
        ConnectorKind::ChatgptAccount,
        "ChatGPT travail",
        Some(0.2),
    ));
    a.switch.enabled = true;
    a
}

#[test]
fn the_switch_dialog_changes_at_once() {
    for (l, title, strategy, out, same, own) in [
        (
            Lang::En,
            "Automatic switch",
            "Most room",
            "Out of rotation",
            "Same as 5 hours",
            "threshold 70%",
        ),
        (
            Lang::Fr,
            "Bascule automatique",
            "Le plus de marge",
            "Hors bascule",
            "Comme les 5 heures",
            "seuil 70 %",
        ),
    ] {
        in_lang(l, || {
            let mut a = with_switch();
            a.input(ctrl('k'));
            type_text(&mut a, &title.to_lowercase());
            a.input(key(KeyCode::Enter));
            assert!(matches!(a.overlay, Some(Overlay::Switch(_))));
            for (w, h) in [(120, 40), (80, 24)] {
                let (lines, _) = draw(&mut a, w, h);
                show(&format!("{l:?} {w}x{h} switch"), &lines);
                assert!(has(&lines, title));
                assert!(has(&lines, strategy), "{lines:?}");
                assert!(has(&lines, same), "the week follows the five hours");
                assert!(has(&lines, "ChatGPT travail"));
            }
            // The strategy: the one before, going round to the user's order, shown at once and
            // sent.
            a.input(key(KeyCode::Down));
            a.input(key(KeyCode::Left));
            assert_eq!(a.switch.strategy, alpaa_engine::Strategy::MyOrder);
            assert!(a.port.took("switch change Strategy(MyOrder)"));
            // The second account, out of rotation, with a threshold of its own, then moved up in
            // the user's order. The key, never let in, is none of the switch's: the second
            // account is the last row.
            for _ in 0..4 {
                a.input(key(KeyCode::Down));
            }
            a.input(key(KeyCode::Enter));
            a.input(key(KeyCode::Right));
            assert!(
                a.port
                    .took("switch change Own { connector: \"work\", pct: Some(70) }")
            );
            let (lines, _) = draw(&mut a, 120, 40);
            show(&format!("{l:?} 120x40 switch my order"), &lines);
            assert!(has(&lines, out), "{lines:?}");
            assert!(has(&lines, own), "{lines:?}");
            a.input(shift(KeyCode::Up));
            a.input(shift(KeyCode::Up));
            assert_eq!(a.switch.order, ["work", "claude"]);
            let (lines, _) = draw(&mut a, 120, 40);
            let first = lines.iter().position(|l| l.contains("ChatGPT travail"));
            let second = lines.iter().position(|l| l.contains("Claude Perso"));
            assert!(first < second, "{lines:?}");
            // Off: the dialog is that one row.
            for _ in 0..8 {
                a.input(key(KeyCode::Up));
            }
            a.input(key(KeyCode::Enter));
            assert!(!a.switch.enabled);
            assert!(a.port.took("switch false"));
        });
    }
}

#[test]
fn the_palette_takes_an_account_out_and_ties_a_project() {
    in_lang(Lang::En, || {
        let mut a = with_switch();
        a.input(ctrl('k'));
        type_text(&mut a, "out of the switch");
        let (lines, _) = draw(&mut a, 120, 40);
        show("En 120x40 rotation palette", &lines);
        assert!(
            has(&lines, "Take Claude Perso out of the switch"),
            "{lines:?}"
        );
        a.input(key(KeyCode::Enter));
        assert_eq!(a.switch.out, ["claude"]);
        assert!(
            a.port
                .took("switch change Out { connector: \"claude\", out: true }")
        );
        // The conversation shown works in a folder: its project is tied to an account.
        a.list[0].folders = vec!["/work/app".into()];
        a.input(ctrl('k'));
        type_text(&mut a, "tie the project app to chatgpt");
        let (lines, _) = draw(&mut a, 120, 40);
        show("En 120x40 project palette", &lines);
        assert!(
            has(&lines, "Tie the project app to ChatGPT travail"),
            "{lines:?}"
        );
        a.input(key(KeyCode::Enter));
        assert!(
            a.port.took("project /work/app tied work"),
            "{:?}",
            a.port.calls
        );
    });
}

#[test]
fn usage_says_the_moves_of_the_day() {
    for (l, line) in [
        (
            Lang::En,
            "from Claude Perso to ChatGPT travail: 93% of the week used",
        ),
        (
            Lang::Fr,
            "de Claude Perso à ChatGPT travail : 93 % de la semaine utilisés",
        ),
    ] {
        in_lang(l, || {
            let mut a = with_switch();
            a.connectors[0].usage.day = alpaa_engine::usage::today();
            a.connectors[0].usage.today_moves = vec![alpaa_engine::usage::Moved(
                crate::app::tests::at(10),
                "work".into(),
                "over:week:93".into(),
            )];
            a.overlay = Some(Overlay::Usage(crate::app::UsageDialog::default()));
            let (lines, _) = draw(&mut a, 120, 40);
            show(&format!("{l:?} 120x40 usage moves"), &lines);
            assert!(has(&lines, line), "{lines:?}");
        });
    }
}
