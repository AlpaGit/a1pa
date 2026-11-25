//! The terminal follows the shared browser's metadata, including empty, waiting and offline.

use super::{draw, has, in_lang, show};
use crate::app::{Action, tests::app};
use crate::port::Msg;
use alpaa_engine::browser::interface::WireTab;
use alpaa_engine::lang::Lang;

#[test]
fn browser_metadata_follows_the_host_and_says_when_it_is_unavailable() {
    for lang in [Lang::Fr, Lang::En] {
        in_lang(lang, || {
            let mut app = app();
            app.run(Action::Browser);
            for state in 0..4 {
                if state > 0 {
                    let tabs = match state {
                        1 => Some(Vec::new()),
                        2 => Some(vec![WireTab {
                            number: 1,
                            title: "Local preview".into(),
                            url: "http://127.0.0.1:5173/".into(),
                            loading: false,
                            controlled: true,
                            recording: false,
                            zoom: 1.,
                            appearance: 0,
                            serial: 1,
                            width: 800.,
                            height: 600.,
                            jpeg: None,
                        }]),
                        _ => None,
                    };
                    use alpaa_engine::browser::{Installed, Serving};
                    app.handle(Msg::BrowserState {
                        owner: "a".into(),
                        tabs,
                        installing: None,
                        serving: match state {
                            1 => Serving::Asking(Installed::Brave),
                            2 => Serving::User(Installed::Brave),
                            _ => Serving::Idle,
                        },
                    });
                }
                for (width, height) in [(120, 40), (80, 24)] {
                    let (lines, _) = draw(&mut app, width, height);
                    show(
                        &format!("{lang:?} {width}x{height} browser {state}"),
                        &lines,
                    );
                    assert!(has(&lines, alpaa_engine::browser::said::browser_title()));
                    match state {
                        0 => assert!(has(&lines, alpaa_engine::browser::said::browser_loading())),
                        1 => assert!(
                            (has(&lines, "adresse") || has(&lines, "address"))
                                && (has(&lines, "Brave demande") || has(&lines, "Brave asks"))
                        ),
                        2 => assert!(
                            has(&lines, "Local preview")
                                && has(&lines, "127.0.0.1:5173")
                                && (has(&lines, "Tu as la main")
                                    || has(&lines, "You have control"))
                                && (has(&lines, "Ton Brave") || has(&lines, "Your Brave"))
                        ),
                        _ => assert!(has(&lines, "PC")),
                    }
                }
            }
        });
    }
}

#[test]
fn browser_profiles_are_chosen_by_keyboard_and_the_import_result_stays_readable() {
    use alpaa_engine::browser::profiles::{ImportReport, Profile};
    use crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers};
    for lang in [Lang::Fr, Lang::En] {
        in_lang(lang, || {
            let mut app = app();
            app.run(Action::Browser);
            app.handle(Msg::BrowserProfiles {
                owner: "a".into(),
                profiles: Some(vec![
                    Profile {
                        id: "fixture-one".into(),
                        label: "Browser: Personal".into(),
                    },
                    Profile {
                        id: "fixture-two".into(),
                        label: "Firefox: Work".into(),
                    },
                ]),
            });
            let (lines, _) = draw(&mut app, 80, 24);
            assert!(has(&lines, "Browser: Personal") && has(&lines, "Firefox: Work"));
            app.handle(Msg::Term(Event::Key(KeyEvent::new(
                KeyCode::Down,
                KeyModifiers::NONE,
            ))));
            app.handle(Msg::Term(Event::Key(KeyEvent::new(
                KeyCode::Enter,
                KeyModifiers::NONE,
            ))));
            let (lines, _) = draw(&mut app, 80, 24);
            assert!(has(
                &lines,
                alpaa_engine::browser::said::browser_import_wait()
            ));
            app.handle(Msg::BrowserImported {
                owner: "a".into(),
                report: Some(Ok(ImportReport {
                    imported: 2,
                    protected: 1,
                    partitioned: 1,
                    rejected: 0,
                    expired: 0,
                })),
            });
            for (width, height) in [(80, 24), (120, 40)] {
                let (lines, _) = draw(&mut app, width, height);
                show(
                    &format!("{lang:?} {width}x{height} browser profiles"),
                    &lines,
                );
                assert!(has(&lines, alpaa_engine::browser::said::browser_imported()));
                assert!(has(&lines, "2."));
            }
        });
    }
}
