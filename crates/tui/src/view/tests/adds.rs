//! What the window's "+" menu adds, in the terminal's palette: another conversation's context
//! (found by its words, then its two forms, joined as a text file once read), the folders the
//! conversation works in (its own, recent ones, a path typed, one untied), and Plan mode.

use alpaa_core::Mode;
use alpaa_engine::conversations::Attachment;
use alpaa_engine::lang::Lang;
use alpaa_engine::plus::context::Taken;
use alpaa_engine::plus::files::Offered;
use crossterm::event::KeyCode;

use super::agent::{coding, work_folder};
use super::{ctrl, draw, has, in_lang, key, row_of, show};
use crate::app::Overlay;
use crate::port::Msg;

fn type_text(a: &mut crate::app::App<crate::app::tests::FakePort>, text: &str) {
    for c in text.chars() {
        a.input(key(KeyCode::Char(c)));
    }
}

/// From the palette: a conversation found by its words, its forms, the one picked read for the
/// conversation shown; once read, joined as any file; nothing summarized says so.
#[test]
fn another_conversations_context_is_picked_then_joined() {
    for (l, points, empty) in [
        (Lang::Fr, "Points clés", "Rien de résumé"),
        (Lang::En, "Key points", "Nothing summarized"),
    ] {
        in_lang(l, || {
            let mut a = coding(Mode::Full);
            a.input(ctrl('k'));
            type_text(&mut a, alpaa_engine::plus::plus_context());
            a.input(key(KeyCode::Enter));
            assert!(matches!(a.overlay, Some(Overlay::Context(_))));
            type_text(&mut a, "postgres");
            for (w, h) in [(80, 24), (120, 40)] {
                let (lines, _) = draw(&mut a, w, h);
                show(&format!("{l:?} {w}x{h} context-list"), &lines);
                assert!(has(&lines, "Plan de migration vers Postgres"));
                // Found by its words: the dialog lists that one alone.
                if let Some(Overlay::Context(p)) = &a.overlay {
                    assert_eq!(a.context_rows(p).len(), 1);
                }
            }
            a.input(key(KeyCode::Enter));
            for (w, h) in [(80, 24), (120, 40)] {
                let (lines, _) = draw(&mut a, w, h);
                show(&format!("{l:?} {w}x{h} context-forms"), &lines);
                assert!(has(&lines, points));
            }
            a.input(key(KeyCode::Enter));
            assert!(a.overlay.is_none());
            assert!(a.port.took("context a b Points"));
            a.handle(Msg::Context {
                id: "a".into(),
                taken: Some(Taken {
                    name: "Plan, points clés.md".into(),
                    text: "lines".into(),
                }),
            });
            assert_eq!(a.port.count("join a"), 1, "joined as a file");
            a.handle(Msg::Context {
                id: "a".into(),
                taken: None,
            });
            let (lines, _) = draw(&mut a, 120, 40);
            show(&format!("{l:?} 120x40 context-empty"), &lines);
            assert!(has(&lines, empty));
        });
    }
}

/// `@` in the field lists the other conversations found by what follows it, in place of the
/// queue; Enter names the one chosen in the field and reads its key points for the draft.
#[test]
fn an_at_names_another_conversation_and_joins_its_key_points() {
    for l in [Lang::Fr, Lang::En] {
        in_lang(l, || {
            let mut a = coding(Mode::Full);
            type_text(&mut a, "Reprends @");
            for (w, h) in [(80, 24), (120, 40)] {
                let (lines, _) = draw(&mut a, w, h);
                show(&format!("{l:?} {w}x{h} mention"), &lines);
                assert!(has(&lines, "@Plan de migration vers Postgres"));
            }
            type_text(&mut a, "postg");
            a.input(key(KeyCode::Enter));
            assert_eq!(
                a.composer().map(|c| c.text.as_str()),
                Some("Reprends @Plan de migration vers Postgres ")
            );
            assert!(a.port.took("context a b Points"));
            assert!(a.mention_list().is_none(), "named whole");
            assert_eq!(a.port.count("send"), 0, "nothing sent");
        });
    }
}

/// In a conversation tied to folders, `@` asks the host for the files its words find and shows
/// them over the conversations; a file picked is named with the range typed and asked of the
/// host, which joins it (a send waits for it), or only notes it when a coding agent reads it.
#[test]
fn an_at_names_a_file_of_the_folders() {
    for l in [Lang::Fr, Lang::En] {
        in_lang(l, || {
            let mut a = coding(Mode::Full);
            type_text(&mut a, "Lis @sy#2-3");
            assert!(
                a.port.took("files in a \"sy\""),
                "the path, its range left out"
            );
            let found = |agent| {
                let rows: Vec<String> = vec!["crates/engine/src/sync.rs".into(), "sync.md".into()];
                Msg::FilesIn {
                    id: "a".into(),
                    query: "sy".into(),
                    offered: Offered {
                        written: rows.clone(),
                        rows,
                        agent,
                    },
                }
            };
            // An answer for another path is dropped.
            a.handle(Msg::FilesIn {
                id: "a".into(),
                query: "s".into(),
                offered: Offered {
                    rows: vec!["stale.rs".into()],
                    written: vec!["stale.rs".into()],
                    agent: false,
                },
            });
            assert!(a.mention_list().is_none_or(|f| f.files.is_empty()));
            a.handle(found(false));
            for (w, h) in [(80, 24), (120, 40)] {
                let (lines, _) = draw(&mut a, w, h);
                show(&format!("{l:?} {w}x{h} mention-files"), &lines);
                assert!(has(&lines, "sync.rs"));
            }
            a.input(key(KeyCode::Enter));
            assert_eq!(
                a.composer().map(|c| c.text.as_str()),
                Some("Lis @crates/engine/src/sync.rs#2-3 ")
            );
            assert!(
                a.port
                    .took("file picked a crates/engine/src/sync.rs Some((2, 3)) true")
            );
            assert!(a.mention_list().is_none(), "named");
            a.input(key(KeyCode::Enter));
            assert_eq!(a.port.count("send"), 0, "the send waits for the file");
            a.handle(Msg::Joined {
                id: "a".into(),
                files: vec![Attachment {
                    id: "x".into(),
                    name: "crates/engine/src/sync.rs:2-3".into(),
                }],
                failed: 0,
            });
            assert!(a.port.took("add_files a +crates/engine/src/sync.rs:2-3"));
            assert_eq!(a.port.count("send"), 1, "then it goes");
            // A coding agent reads the file itself: the pick is only noted.
            type_text(&mut a, "@sy#2-3");
            a.handle(found(true));
            a.input(key(KeyCode::Down));
            a.input(key(KeyCode::Tab));
            assert!(a.port.took("file picked a sync.md Some((2, 3)) false"));
        });
    }
}

/// The folders' dialog: the conversation's own (the first marked), a path typed added once it
/// is a folder of this PC, one untied and offered back; Plan from the palette where the agent
/// works in it, and off again to the mode before it.
#[test]
fn the_folders_dialog_and_plan_mode() {
    in_lang(Lang::En, || {
        let mut a = coding(Mode::Full);
        // A folder a CLI worked in on this machine: offered among the recent ones.
        a.handle(Msg::Engine(Box::new(alpaa_engine::EngineEvent::Worked(
            vec![work_folder("scraper").into()],
        ))));
        a.input(ctrl('d'));
        assert!(matches!(a.overlay, Some(Overlay::Folders(_))));
        for (w, h) in [(80, 24), (120, 40)] {
            let (lines, _) = draw(&mut a, w, h);
            show(&format!("En {w}x{h} folders"), &lines);
            let own = row_of(&lines, "* a1pa").expect("its folder, marked");
            assert!(lines[own].contains(&work_folder("a1pa")));
            assert!(has(&lines, "Remove a1pa"));
            assert!(has(&lines, "scraper"));
        }
        // No such folder: the dialog stays and says why.
        type_text(&mut a, "no such folder here");
        a.input(key(KeyCode::Enter));
        assert!(matches!(a.overlay, Some(Overlay::Folders(_))));
        let (lines, _) = draw(&mut a, 120, 40);
        assert!(has(&lines, "is not a folder on this PC"));
        assert_eq!(a.port.count("add_folder"), 0);
        // A folder of this PC: added.
        a.overlay = None;
        a.input(ctrl('d'));
        let there = std::env::temp_dir();
        type_text(&mut a, &there.display().to_string());
        a.input(key(KeyCode::Enter));
        assert!(a.overlay.is_none());
        assert!(a.port.took(&format!("add_folder a {}", there.display())));
        // Untied: the last row, then offered back in the list as it is.
        a.input(ctrl('d'));
        for _ in 0..5 {
            a.input(key(KeyCode::Down));
        }
        a.input(key(KeyCode::Enter));
        assert!(a.port.took(&format!("remove_folder a {}", there.display())));
        a.input(ctrl('z'));
        assert_eq!(a.meta("a").map(|m| m.folders.len()), Some(2), "back");
        // Plan, a shortcut to the mode, there where the agent works in it; off, the mode before.
        a.input(ctrl('k'));
        type_text(&mut a, alpaa_engine::plus::plus_plan());
        a.input(key(KeyCode::Enter));
        assert!(a.port.took("mode a Some(Plan)"));
        a.input(ctrl('k'));
        type_text(&mut a, alpaa_engine::plus::plus_plan());
        a.input(key(KeyCode::Enter));
        assert!(a.port.took("mode a Some(Full)"));
    });
}

/// A plan a turn in Plan answered (the engine says so in the conversation's meta): the dock says
/// it is ready and the palette offers first to carry it out, which the engine does; the draft
/// typed meanwhile stays where it is. A message after it takes it away.
#[test]
fn a_plan_answered_is_offered_and_carried_out() {
    use alpaa_engine::plus::plan::PlanWait;
    use alpaa_engine::plus::{plan_run, plus_plan};
    use alpaa_engine::{EngineEvent, TurnState};
    for (l, ready) in [
        (Lang::Fr, "Le plan est prêt"),
        (Lang::En, "The plan is ready"),
    ] {
        in_lang(l, || {
            let mut a = coding(Mode::Edits);
            a.input(ctrl('k'));
            type_text(&mut a, plus_plan());
            a.input(key(KeyCode::Enter));
            assert!(a.port.took("mode a Some(Plan)"));
            assert!(!a.plan_offered(), "no plan yet");
            // The engine logs a turn in Plan and says its reply is the plan.
            a.apply(EngineEvent::Logged {
                id: "a".into(),
                roots: vec![
                    crate::app::tests::root(2, alpaa_core::Kind::User, "Plan the worker"),
                    crate::app::tests::root(3, alpaa_core::Kind::Agent, "1. Move the job queue."),
                ],
            });
            let mut list = a.list.clone();
            list[0].mode = Some(Mode::Plan);
            list[0].plan = Some(PlanWait {
                back: Some(Mode::Edits),
                ready: Some(3),
            });
            a.apply(EngineEvent::Conversations(list));
            for (w, h) in [(80, 24), (120, 40)] {
                let (lines, _) = draw(&mut a, w, h);
                show(&format!("{l:?} {w}x{h} plan-ready"), &lines);
                assert!(has(&lines, ready), "{lines:#?}");
            }
            assert_eq!(a.actions().first(), Some(&crate::app::Action::RunPlan));
            // Then in the other modes its agent works in: never Plan, nor the mode it runs in.
            let others: Vec<Mode> = a
                .actions()
                .into_iter()
                .filter_map(|x| match x {
                    crate::app::Action::RunPlanIn(m) => Some(m),
                    _ => None,
                })
                .collect();
            assert!(
                others.contains(&Mode::Full)
                    && !others.contains(&Mode::Plan)
                    && !others.contains(&Mode::Edits),
                "{others:?}"
            );
            a.input(ctrl('k'));
            let (lines, _) = draw(&mut a, 120, 40);
            show(&format!("{l:?} 120x40 plan-palette"), &lines);
            a.input(key(KeyCode::Esc));
            a.run(crate::app::Action::RunPlanIn(Mode::Full));
            assert!(a.port.took(&format!(
                "run_plan a {} in Full",
                alpaa_engine::plus::plan_run_message()
            )));
            // Not while a turn works.
            let turn = |state| EngineEvent::Turn {
                id: "a".into(),
                state,
                began: None,
            };
            a.apply(turn(TurnState::Running));
            assert!(!a.plan_offered());
            a.apply(turn(TurnState::Idle));
            type_text(&mut a, "puis les tests");
            a.input(ctrl('k'));
            type_text(&mut a, plan_run());
            a.input(key(KeyCode::Enter));
            assert!(a.port.took(&format!(
                "run_plan a {}",
                alpaa_engine::plus::plan_run_message()
            )));
            assert_eq!(
                a.composer().map(|c| c.text.as_str()),
                Some("puis les tests"),
                "the draft left as it is"
            );
            assert_eq!(a.port.count("send a"), 0);
            // A message after the plan: no plan to run any more.
            a.apply(EngineEvent::Logged {
                id: "a".into(),
                roots: vec![crate::app::tests::root(4, alpaa_core::Kind::User, "Go")],
            });
            assert!(!a.plan_offered());
            let (lines, _) = draw(&mut a, 120, 40);
            assert!(!has(&lines, ready));
        });
    }
}

/// `/issue 12` reads issue 12 of the first folder's forge for the draft, joined as any file once
/// read; a forge whose CLI is signed out says how to sign it in on the status line.
#[test]
fn an_issue_is_joined_by_its_number() {
    in_lang(Lang::Fr, || {
        let mut a = coding(Mode::Full);
        type_text(&mut a, "/issue 12");
        a.input(key(KeyCode::Enter));
        assert!(
            a.port
                .took(&format!("forge_item a {} 12", work_folder("a1pa"))),
            "asked"
        );
        a.handle(Msg::ForgeItem {
            id: "a".into(),
            read: Some(Ok(("Issue 12, Crash.md".into(), "Issue #12".into()))),
        });
        assert_eq!(a.port.count("join a"), 1, "joined as a file");
        a.handle(Msg::ForgeItem {
            id: "a".into(),
            read: Some(Err(alpaa_engine::forge::ForgeError::SignedOut(
                alpaa_engine::forge::ForgeKind::Github,
            ))),
        });
        let (lines, _) = draw(&mut a, 120, 40);
        show("fr 120x40 issue-signed-out", &lines);
        assert!(has(&lines, "gh auth login"), "{lines:#?}");
    });
}
