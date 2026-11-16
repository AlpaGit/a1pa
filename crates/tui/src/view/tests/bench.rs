use super::{draw, has, in_lang, key, show};
use crate::{
    app::{Action, tests::app},
    port::Msg,
};
use alpaa_engine::{
    bench::{Command, Snapshot, Window, said},
    lang::Lang,
};
use crossterm::event::{Event, KeyCode};
use std::time::Duration;

#[test]
fn bench_polls_only_metadata_and_serializes_targeted_input() {
    let mut app = app();
    let now = app.now;
    app.tick(now);
    app.tick(now + Duration::from_secs(5));
    assert_eq!(app.port.bench_calls.borrow().len(), 1);
    app.handle(Msg::BenchState {
        owner: "a".into(),
        answer: Ok(Snapshot {
            available: true,
            windows: vec![Window {
                id: 7,
                title: "Fixture".into(),
                width: 600,
                height: 400,
                waiting: true,
            }],
            frame: None,
        }),
    });
    app.run(Action::Bench);
    app.input(key(KeyCode::Char('t')));
    app.input(Event::Paste("hello".into()));
    app.input(key(KeyCode::Enter));
    // Opening requested a list; the text waits until that reply, keeping the command order.
    assert_eq!(app.port.bench_calls.borrow().len(), 2);
    app.handle(Msg::BenchState {
        owner: "a".into(),
        answer: Ok(Snapshot {
            available: true,
            windows: vec![Window {
                id: 7,
                title: "Fixture".into(),
                width: 600,
                height: 400,
                waiting: true,
            }],
            frame: None,
        }),
    });
    assert!(
        matches!(&app.port.bench_calls.borrow()[2],(owner,Command::Text{window:7,text}) if owner=="a" && text=="hello")
    );
    assert!(
        app.port
            .bench_calls
            .borrow()
            .iter()
            .all(|(_, command)| !matches!(command, Command::Capture { .. }))
    );
    app.handle(Msg::BenchState {
        owner: "a".into(),
        answer: Err("Target is waiting".into()),
    });
    assert!(
        matches!(&app.overlay, Some(crate::app::Overlay::Bench(dialog))
        if dialog.field.as_ref().is_some_and(|(_, field)| field.text == "hello"))
    );
    let snapshot = || Snapshot {
        available: true,
        windows: vec![Window {
            id: 7,
            title: "Fixture".into(),
            width: 600,
            height: 400,
            waiting: false,
        }],
        frame: None,
    };
    app.tick(app.now + Duration::from_secs(3));
    app.handle(Msg::BenchState {
        owner: "a".into(),
        answer: Ok(snapshot()),
    });
    assert_eq!(app.bench.error.as_deref(), Some("Target is waiting"));
    app.input(key(KeyCode::Enter));
    app.input(Event::Paste(" later".into()));
    app.handle(Msg::BenchState {
        owner: "a".into(),
        answer: Ok(snapshot()),
    });
    assert!(app.bench.error.is_none());
    assert!(
        matches!(&app.overlay, Some(crate::app::Overlay::Bench(dialog))
        if dialog.field.as_ref().is_some_and(|(_, field)| field.text == "hello later"))
    );
}

#[test]
fn bench_terminal_waiting_and_fields_fit_both_languages() {
    for lang in [Lang::Fr, Lang::En] {
        in_lang(lang, || {
            let mut app = app();
            app.run(Action::Bench);
            app.handle(Msg::BenchState {
                owner: "a".into(),
                answer: Ok(Snapshot {
                    available: true,
                    windows: vec![Window {
                        id: 7,
                        title: "Local fixture".into(),
                        width: 600,
                        height: 400,
                        waiting: true,
                    }],
                    frame: None,
                }),
            });
            for (w, h) in [(80, 24), (120, 40)] {
                let (lines, _) = draw(&mut app, w, h);
                show(&format!("bench-{lang:?}-{w}x{h}"), &lines);
                assert!(has(&lines, said::title()));
                assert!(has(&lines, "Local fixture"));
                assert!(has(&lines, said::waiting()));
            }
            app.input(key(KeyCode::Char('c')));
            app.input(Event::Paste("not a point".into()));
            app.input(key(KeyCode::Enter));
            assert_eq!(
                app.bench.error.as_deref(),
                Some(said::coordinates_invalid())
            );
        });
    }
}
