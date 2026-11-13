//! A sync with no gesture of the conversation's repository, in the terminal's status line: what
//! it came to, in the conversation shown only, until a send.

use alpaa_engine::EngineEvent;
use alpaa_engine::git_sync::SyncSaid;
use alpaa_engine::lang::Lang;

use super::{draw, has, in_lang, show};
use crate::app::tests::app;

#[test]
fn a_sync_says_what_it_came_to_in_the_status_line() {
    for (l, line, held) in [
        (
            Lang::Fr,
            "Intégré et poussé, 2 conflits résolus",
            "Intégration laissée en cours",
        ),
        (
            Lang::En,
            "Integrated and pushed, 2 conflicts resolved",
            "Integration left under way",
        ),
    ] {
        in_lang(l, || {
            let mut a = app();
            a.select("b");
            a.apply(EngineEvent::Synced {
                ids: vec!["b".into()],
                said: SyncSaid::Synced {
                    integrated: true,
                    pushed: true,
                    published: false,
                    resolved: 2,
                    both: Vec::new(),
                    kept: Vec::new(),
                },
            });
            for (w, h) in [(80, 24), (120, 40)] {
                let (lines, _) = draw(&mut a, w, h);
                show(&format!("{l:?} {w}x{h} git-synced"), &lines);
                assert!(has(&lines, line), "{w}x{h}");
            }
            // A longer line, at the narrowest: its start shows.
            a.apply(EngineEvent::Synced {
                ids: vec!["b".into()],
                said: SyncSaid::Halfway,
            });
            let (lines, _) = draw(&mut a, 80, 24);
            show(&format!("{l:?} 80x24 git-synced-halfway"), &lines);
            assert!(has(&lines, held));
            // A file someone wrote while a giving up held it: theirs stayed, the version held
            // beside it, named.
            a.apply(EngineEvent::Synced {
                ids: vec!["b".into()],
                said: SyncSaid::Beside(vec![("notes.md".into(), "notes.kept.md".into())]),
            });
            let (lines, _) = draw(&mut a, 120, 40);
            show(&format!("{l:?} 120x40 git-synced-beside"), &lines);
            assert!(has(&lines, "notes.kept.md"));
            a.apply(EngineEvent::Synced {
                ids: vec!["b".into()],
                said: SyncSaid::Halfway,
            });
            // Another conversation's says nothing here.
            a.select("a");
            let (lines, _) = draw(&mut a, 120, 40);
            assert!(!has(&lines, held));
        });
    }
}

/// The palette turns the sync off in the project of the conversation shown, in a repository of
/// its own, then offers it on.
#[test]
fn the_sync_is_turned_off_and_on_from_the_palette() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join(".git")).unwrap();
    in_lang(Lang::En, || {
        let mut a = app();
        let mut list = a.list.clone();
        list[0].folders = vec![dir.path().to_path_buf()];
        a.list = list;
        assert!(a.actions().contains(&crate::app::Action::SyncOff));
        a.run(crate::app::Action::SyncOff);
        let key = format!("project {}", dir.path().display());
        assert_eq!(a.port.count(&key), 1);
        let now = a.actions();
        assert!(now.contains(&crate::app::Action::SyncOn));
        assert!(!now.contains(&crate::app::Action::SyncOff));
    });
}
