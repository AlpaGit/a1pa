//! The list's sections (pinned, projects, snoozed, settled) with the undo of an unpinning and of
//! a snooze, and a failed turn whose CLI is at a version a1pa cannot work with.

use super::*;

/// The pinned first under their heading, the inactive ones folded at the bottom; unpinned, the
/// status line offers to undo it a moment.
#[test]
fn the_pinned_first_the_inactive_folded_and_an_unpinning_undone() {
    for (l, pinned, away, undo) in [
        (
            Lang::Fr,
            "Épinglées",
            "Rangées (1)",
            "Conversation désépinglée   Ctrl+Z annuler",
        ),
        (
            Lang::En,
            "Pinned",
            "Settled (1)",
            "Conversation unpinned   Ctrl+Z undo",
        ),
    ] {
        in_lang(l, || {
            let mut a = app();
            let mut list = a.list.clone();
            list[1].pinned = Some(at(8));
            list.push(meta(
                "d",
                "Recette du pain au levain",
                at(9) - 40 * 86_400_000,
            ));
            a.apply(EngineEvent::Conversations(list));
            let (lines, _) = draw(&mut a, 120, 40);
            show(&format!("{l:?} 120x40 pinned and inactive"), &lines);
            let head = row_of(&lines, pinned).expect("the pinned heading");
            assert!(lines[head + 1].contains("Plan de migration"), "{lines:?}");
            assert!(has(&lines, away));
            assert!(!has(&lines, "Recette du pain"), "folded");
            a.select("b");
            a.run(crate::app::Action::Unpin);
            let (lines, _) = draw(&mut a, 80, 24);
            show(&format!("{l:?} 80x24 unpinned, undo offered"), &lines);
            assert!(lines[23].contains(undo), "{}", lines[23]);
        });
    }
}

/// Conversations tied to folders go under their project, set in; a closed project says how many
/// it holds, one whose conversation waits on the user says so; snoozed from the palette, a
/// conversation leaves for the folded snoozed section, and the status line offers to undo it.
#[test]
fn projects_hold_their_conversations_and_a_snooze_is_undone() {
    for (l, projects, waits, snoozed, undo) in [
        (
            Lang::Fr,
            "Projets",
            "△",
            "En veille (1)",
            "Conversation en veille   Ctrl+Z annuler",
        ),
        (
            Lang::En,
            "Projects",
            "△",
            "Snoozed (1)",
            "Conversation snoozed   Ctrl+Z undo",
        ),
    ] {
        in_lang(l, || {
            let mut a = app();
            let mut list = a.list.clone();
            list[0].folders = vec!["C:/work/a1pa".into()];
            list[1].folders = vec!["C:/work/a1pa/crates".into()];
            list.push({
                // Made after the a1pa project, which comes first.
                let mut m = meta("d", "Refonte du site", at(10));
                m.folders = vec!["C:/work/site".into()];
                m
            });
            a.apply(EngineEvent::Conversations(list));
            let mut projects_known = alpaa_engine::projects::Projects::default();
            projects_known
                .keys
                .insert("C:/work/a1pa/crates".into(), "C:/work/a1pa".into());
            projects_known.states.insert(
                "C:/work/site".into(),
                alpaa_engine::projects::ProjectState {
                    closed: true,
                    ..Default::default()
                },
            );
            a.apply(EngineEvent::Projects(projects_known));
            a.apply(EngineEvent::Approval {
                id: "b".into(),
                approval: super::agent::approval("p1", alpaa_core::Need::Command, "cargo test"),
            });
            let (lines, _) = draw(&mut a, 120, 40);
            show(&format!("{l:?} 120x40 projects"), &lines);
            let head = row_of(&lines, projects).expect("the projects' heading");
            // The project, its initial first; the conversation that waits under it, its mark at
            // its end.
            assert!(lines[head + 1].contains("A a1pa"), "{lines:?}");
            assert!(
                lines[head + 2..].iter().take(2).any(|l| l.contains(waits)),
                "{lines:?}"
            );
            assert!(has(&lines, "site"), "the closed project");
            assert!(
                !has(&lines, "Refonte du site"),
                "closed: its conversation hidden"
            );
            a.select("c");
            a.run(crate::app::Action::Snooze(
                alpaa_engine::sections::Snooze::Hour,
            ));
            let (lines, _) = draw(&mut a, 120, 40);
            show(&format!("{l:?} 120x40 snoozed, undo offered"), &lines);
            assert!(has(&lines, snoozed), "{lines:?}");
            assert!(lines[39].contains(undo), "{}", lines[39]);
        });
    }
}

/// A turn failed on a connector whose CLI is at a version a1pa cannot work with: the card says
/// so, and its update is the action.
#[test]
fn a_failed_turn_says_its_cli_needs_an_update() {
    for (l, said, hint) in [
        (
            Lang::Fr,
            "Claude Code 2.1.319 ne marche pas avec a1pa : mets-le à jour.",
            "Ctrl+K Mettre à jour Claude Code",
        ),
        (
            Lang::En,
            "Claude Code 2.1.319 does not work with a1pa: update it.",
            "Ctrl+K Update Claude Code",
        ),
    ] {
        in_lang(l, || {
            let mut a = app();
            let mut connectors = a.connectors.clone();
            connectors[0].cli = Some(alpaa_engine::clis::CliView {
                name: "Claude Code".into(),
                version: "2.1.319".into(),
                update: Some("claude update".into()),
                state: alpaa_engine::clis::CliState::Broken,
            });
            a.apply(EngineEvent::Connectors(connectors));
            a.apply(EngineEvent::Failure {
                id: "a".into(),
                failure: Failure {
                    kind: FailureKind::Down,
                    text: "the CLI ended without an answer".into(),
                    connector: Some("claude".into()),
                    folder: None,
                },
            });
            let (lines, _) = draw(&mut a, 80, 24);
            show(&format!("{l:?} 80x24 failure, CLI to update"), &lines);
            assert!(has(&lines, said), "{lines:?}");
            assert!(has(&lines, hint), "{lines:?}");
            assert_eq!(a.actions().first(), Some(&crate::app::Action::UpdateCli));
            a.run(crate::app::Action::UpdateCli);
            assert!(a.port.took("update cli claude"));
        });
    }
}
