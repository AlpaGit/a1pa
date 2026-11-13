//! The work a coding agent left running in the background (`alpaa_engine::jobs`): one quiet line
//! each in the dock, more than three counted in one line, the end of a job's output opened from
//! the palette just above its line (counted or not), and stopped from the palette.

use std::time::Instant;

use alpaa_core::{Job, JobKind};
use alpaa_engine::lang::Lang;
use crossterm::event::KeyCode;

use super::{ctrl, draw, has, in_lang, key, show};
use crate::app::tests::{app, type_text};
use crate::port::Msg;

/// A job begun 12 minutes before `now`.
fn job(id: &str, kind: JobKind, what: &str, now: i64) -> Job {
    Job {
        id: id.into(),
        kind,
        what: what.into(),
        since: now - 12 * 60_000,
        agent: None,
    }
}

#[test]
fn background_work_shows_opens_its_output_and_stops() {
    in_lang(Lang::Fr, || {
        let mut a = app();
        let now = a.now_ms;
        a.apply(alpaa_engine::EngineEvent::Jobs {
            id: "a".into(),
            jobs: vec![
                job("dev", JobKind::Command, "npm run dev", now),
                job("tests", JobKind::Monitor, "npx vitest --watch", now),
            ],
        });
        let (lines, _) = draw(&mut a, 80, 24);
        show("fr 80x24 background work over the field", &lines);
        let dev = "Commande en arrière-plan : npm run dev";
        assert!(has(&lines, &format!("{dev}, depuis 12 min")), "{lines:#?}");

        a.input(ctrl('k'));
        type_text(&mut a, "Sortie : npm run dev");
        a.input(key(KeyCode::Enter));
        a.tick(Instant::now());
        assert!(
            a.port.took("job output a dev"),
            "{:?}",
            a.port.calls.borrow()
        );
        a.handle(Msg::JobOutput {
            id: "a".into(),
            job: "dev".into(),
            out: Some(
                "\n\n  VITE v6.4.1  ready in 412 ms\n\n  Local: http://localhost:5173/".into(),
            ),
        });
        let (lines, _) = draw(&mut a, 80, 24);
        show("fr 80x24 a job's output", &lines);
        let at = |text: &str| lines.iter().position(|l| l.contains(text));
        // Above its line, which stays where it was.
        assert!(at("VITE v6.4.1").unwrap() < at(dev).unwrap(), "{lines:#?}");

        // Five run: one line counts them, the open one still shows above it.
        a.apply(alpaa_engine::EngineEvent::Jobs {
            id: "a".into(),
            jobs: ["dev", "api", "web", "docs", "db"]
                .iter()
                .map(|n| job(n, JobKind::Command, &format!("npm run {n}"), now))
                .collect(),
        });
        let (lines, _) = draw(&mut a, 80, 24);
        show("fr 80x24 five jobs, one open", &lines);
        let at = |text: &str| lines.iter().position(|l| l.contains(text));
        let (line, counted) = (at(dev).unwrap(), at("5 commandes en arrière-plan").unwrap());
        assert!(
            at("VITE v6.4.1").unwrap() < line && line < counted,
            "{lines:#?}"
        );
        assert!(at("npm run api").is_none(), "{lines:#?}");

        a.input(ctrl('k'));
        type_text(&mut a, "Arrêter : npm run web");
        a.input(key(KeyCode::Enter));
        assert!(
            a.port.took("stop jobs a web"),
            "{:?}",
            a.port.calls.borrow()
        );
        a.input(ctrl('k'));
        type_text(&mut a, "Tout arrêter en arrière-plan");
        a.input(key(KeyCode::Enter));
        assert!(
            a.port.took("stop jobs a all"),
            "{:?}",
            a.port.calls.borrow()
        );
    });
}
