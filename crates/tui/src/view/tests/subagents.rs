//! A CLI's own subagents (`alpaa_engine::cli_agents`): the dock's line counts those at work, the
//! track's dialog lists those of the latest turn after the children, Enter opens one's thread read
//! only, which follows what it writes, and Delete stops one at work in the background.

use alpaa_core::Kind;
use alpaa_engine::EngineEvent;
use alpaa_engine::cli_agents::{CliAgent, Thread, ThreadEntry};
use alpaa_engine::lang::Lang;
use crossterm::event::KeyCode;

use super::agent::coding;
use super::{draw, has, in_lang, key, show};
use crate::app::tests::{at, root};
use crate::port::Msg;

fn agent(call: &str, what: &str, kind: &str, ended: Option<i64>, background: bool) -> CliAgent {
    CliAgent {
        call: call.into(),
        what: what.into(),
        kind: kind.into(),
        started: at(10),
        ended,
        ok: ended.is_some(),
        background,
        cli: "Claude Code".into(),
        traffic: Vec::new(),
    }
}

fn entry(kind: Kind, text: &str) -> ThreadEntry {
    ThreadEntry {
        kind,
        date: at(10),
        text: text.into(),
    }
}

/// The track of a turn that started two subagents: the line counts the one at work; the dialog
/// lists both under their CLI's name, its state first; Enter on one opens its thread, read only; an
/// entry told while the thread is read reads it again; Delete stops it by its background work.
#[test]
fn the_track_lists_the_subagents_and_opens_one_read_only() {
    for (lang, size) in [(Lang::Fr, (80, 24)), (Lang::En, (120, 40))] {
        in_lang(lang, || {
            let mut a = coding(alpaa_core::Mode::Full);
            let id = a.current.clone().expect("a conversation shown");
            a.threads
                .entry(id.clone())
                .or_default()
                .roots
                .insert(0, root(0, Kind::User, "Find why the parser fails."));
            for row in [
                agent(
                    "toolu_find",
                    "Trouver la cause",
                    "Explore",
                    Some(at(11)),
                    false,
                ),
                agent(
                    "toolu_tests",
                    "Lancer les tests",
                    "general-purpose",
                    None,
                    true,
                ),
            ] {
                a.apply(EngineEvent::CliAgent {
                    id: id.clone(),
                    agent: row,
                });
            }
            let tag = match lang {
                Lang::Fr => "fr",
                Lang::En => "en",
            };
            let (lines, _) = draw(&mut a, size.0, size.1);
            show(
                &format!(
                    "{tag} {}x{} the track's line with a subagent at work",
                    size.0, size.1
                ),
                &lines,
            );
            let working = match lang {
                Lang::Fr => "1 sous-agent au travail",
                Lang::En => "1 subagent working",
            };
            assert!(has(&lines, working), "{lines:#?}");
            a.open_track();
            let (lines, _) = draw(&mut a, size.0, size.1);
            show(
                &format!(
                    "{tag} {}x{} the track's dialog with subagents",
                    size.0, size.1
                ),
                &lines,
            );
            let title = match lang {
                Lang::Fr => "Sous-agents de Claude Code",
                Lang::En => "Claude Code subagents",
            };
            assert!(
                has(&lines, title)
                    && has(&lines, "Lancer les tests")
                    && has(&lines, "Trouver la cause"),
                "{lines:#?}"
            );
            // D detaches a child only: on a subagent's row, the dialog stays, nothing typed.
            a.input(key(KeyCode::Char('d')));
            assert!(a.overlay.is_some(), "the dialog stays");
            a.input(key(KeyCode::Enter));
            assert!(
                a.port
                    .calls
                    .borrow()
                    .iter()
                    .any(|c| c == &format!("cli agent {id} toolu_tests")),
                "{:?}",
                a.port.calls.borrow()
            );
            let mut entries = vec![
                entry(Kind::User, "Lance `cargo test` et dis-moi ce qui échoue."),
                entry(Kind::Agent, "Je lance toute la suite."),
                entry(Kind::Tool, r#"Bash {"command":"cargo test"}"#),
            ];
            let thread = |entries: &[ThreadEntry]| Thread {
                agent: agent(
                    "toolu_tests",
                    "Lancer les tests",
                    "general-purpose",
                    None,
                    true,
                ),
                entries: entries.to_vec(),
            };
            // Told while the read travels: the read's picture misses it, and is taken again.
            a.apply(EngineEvent::CliAgentEntry {
                id: id.clone(),
                call: "toolu_tests".into(),
                n: 3,
                entry: entry(Kind::Echo, "running 42 tests"),
            });
            for _ in 0..2 {
                a.handle(Msg::CliAgent {
                    id: id.clone(),
                    call: "toolu_tests".into(),
                    thread: Some(thread(&entries)),
                });
                entries.push(entry(Kind::Echo, "running 42 tests"));
            }
            let (lines, _) = draw(&mut a, size.0, size.1);
            show(
                &format!("{tag} {}x{} a subagent's thread, read only", size.0, size.1),
                &lines,
            );
            assert!(
                has(&lines, "Je lance toute la suite.") && has(&lines, "running 42 tests"),
                "{lines:#?}"
            );
            a.apply(EngineEvent::CliAgentEntry {
                id: id.clone(),
                call: "toolu_tests".into(),
                n: 6,
                entry: entry(Kind::Agent, "Done."),
            });
            let asked = a
                .port
                .calls
                .borrow()
                .iter()
                .filter(|c| c.starts_with("cli agent "))
                .count();
            assert_eq!(
                asked, 3,
                "read again for the entry told while read, then the one missed"
            );
            a.threads.get_mut(&id).expect("its thread").jobs = vec![alpaa_core::Job {
                id: "task_9".into(),
                kind: alpaa_core::JobKind::Agent,
                what: "Lancer les tests".into(),
                since: at(10),
                agent: Some("toolu_tests".into()),
            }];
            let (lines, _) = draw(&mut a, size.0, size.1);
            show(
                &format!(
                    "{tag} {}x{} a subagent's thread with its stop key",
                    size.0, size.1
                ),
                &lines,
            );
            assert!(has(&lines, crate::texts::key_delete()), "{lines:#?}");
            a.input(key(KeyCode::Delete));
            assert!(
                a.port
                    .calls
                    .borrow()
                    .iter()
                    .any(|c| c == &format!("stop jobs {id} task_9")),
                "{:?}",
                a.port.calls.borrow()
            );
            a.input(key(KeyCode::Esc));
            assert!(a.overlay.is_none());
        });
    }
}

/// Codex's subagents: under its name, with no kind and never in the background; one titled by
/// its long task keeps its state in view.
#[test]
fn codex_subagents_show_under_its_name_without_kind_or_background() {
    for (lang, size) in [(Lang::Fr, (80, 24)), (Lang::En, (120, 40))] {
        in_lang(lang, || {
            let mut a = coding(alpaa_core::Mode::Full);
            let id = a.current.clone().expect("a conversation shown");
            let task = "Lance cargo test dans tout le dossier demo-app et dis-moi quels tests \
                échouent, et pourquoi";
            for (call, what, ended) in [
                ("th-find", "trouver la cause", Some(at(11))),
                ("th-tests", task, None),
            ] {
                let mut row = agent(call, what, "", ended, false);
                row.cli = "Codex".into();
                a.apply(EngineEvent::CliAgent {
                    id: id.clone(),
                    agent: row,
                });
            }
            a.open_track();
            let tag = match lang {
                Lang::Fr => "fr",
                Lang::En => "en",
            };
            let (lines, _) = draw(&mut a, size.0, size.1);
            show(
                &format!(
                    "{tag} {}x{} the track's dialog with Codex subagents",
                    size.0, size.1
                ),
                &lines,
            );
            let (title, working, background) = match lang {
                Lang::Fr => ("Sous-agents de Codex", "au travail", "arrière-plan"),
                Lang::En => ("Codex subagents", "working", "background"),
            };
            // The long title's row, cut, keeps its state in view.
            let row = lines.iter().find(|l| l.contains("Lance cargo test"));
            assert!(
                has(&lines, title)
                    && row.is_some_and(|l| l.contains(working))
                    && !has(&lines, background),
                "{lines:#?}"
            );
        });
    }
}
