//! The terminal in its own scrollback, played in a small terminal (`inline::vt`): the thread is
//! written there once, piece by piece as it becomes final, the foot under it is all that is
//! drawn again; a resize writes again what fits, another conversation writes its own under it.

use alpaa_core::Kind;
use alpaa_engine::{EngineEvent, TurnState};
use crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers};

use super::{in_lang, root, show};
use crate::app::App;
use crate::app::tests::{FakePort, app};
use crate::inline::Inline;
use crate::inline::vt::Vt;
use crate::view::Cache;
use alpaa_engine::lang::Lang;

/// One frame drawn and played; the screen kept as a shot.
fn frame(screen: &mut Inline, vt: &mut Vt, a: &mut App<FakePort>, cache: &mut Cache) {
    drawn(screen, vt, a, cache, false);
}

/// One frame drawn after the terminal said it changed size (`resized`).
fn drawn(
    screen: &mut Inline,
    vt: &mut Vt,
    a: &mut App<FakePort>,
    cache: &mut Cache,
    resized: bool,
) {
    let mut out = Vec::new();
    let Ok(()) = screen.draw(&mut out, a, cache, (vt.w, vt.h), resized) else {
        panic!("a Vec takes every write");
    };
    vt.feed(&out);
    let cursor = vt.cursor_shown.then_some((vt.x, vt.y));
    crate::view::shots::keep(&vt.buffer(), cursor);
}

fn count(all: &[String], text: &str) -> usize {
    all.iter().filter(|l| l.contains(text)).count()
}

fn delta(a: &mut App<FakePort>, text: &str) {
    a.apply(EngineEvent::Delta {
        id: "a".into(),
        thought: false,
        text: text.into(),
    });
}

fn turn(a: &mut App<FakePort>, state: TurnState) {
    a.apply(EngineEvent::Turn {
        id: "a".into(),
        state,
        began: None,
    });
}

#[test]
fn the_thread_is_written_once_and_only_the_foot_is_drawn_again() {
    in_lang(Lang::Fr, || {
        let mut a = app();
        let (mut screen, mut cache) = (Inline::new(), Cache::default());
        let mut vt = Vt::new(80, 24);
        vt.feed(b"$ a1pa-tui --inline\r\n");
        frame(&mut screen, &mut vt, &mut a, &mut cache);
        let lines = vt.lines();
        show("inline fr 80x24 conversation", &lines);
        // Under the shell's line: the title, the user's message, the reply; the composer last.
        let all = vt.all();
        assert_eq!(all[0], "$ a1pa-tui --inline");
        assert_eq!(count(&all, "Architecture du flux d'événements"), 1);
        assert_eq!(count(&all, "Comment éviter que l'interface se fige"), 1);
        assert_eq!(count(&all, "fn spawn_worker(rx: Receiver<Job>) {"), 1);
        assert!(lines[23].ends_with("Ctrl+K commandes"));
        assert!(lines.iter().any(|l| l.contains("Écrire un message…")));

        // A message sent: it shows at once in the foot, under what is written.
        a.apply(EngineEvent::Logged {
            id: "a".into(),
            roots: vec![root(2, Kind::User, "Et pour les erreurs réseau ?")],
        });
        turn(&mut a, TurnState::Running);
        frame(&mut screen, &mut vt, &mut a, &mut cache);
        assert_eq!(count(&vt.all(), "Et pour les erreurs réseau ?"), 1);
        // The reply's first block, complete once the next one starts: written for good.
        delta(
            &mut a,
            "On réessaie avec un délai qui grandit.\n\nEnsuite, on garde ",
        );
        frame(&mut screen, &mut vt, &mut a, &mut cache);
        show("inline fr 80x24 reply being written", &vt.lines());
        let all = vt.all();
        assert_eq!(count(&all, "On réessaie avec un délai qui grandit."), 1);
        assert_eq!(count(&all, "Et pour les erreurs réseau ?"), 1);
        delta(&mut a, "la file telle quelle.\n");
        frame(&mut screen, &mut vt, &mut a, &mut cache);
        // Logged, then over: the reply whole, each of its lines once, the user's once.
        let reply =
            "On réessaie avec un délai qui grandit.\n\nEnsuite, on garde la file telle quelle.";
        a.apply(EngineEvent::Logged {
            id: "a".into(),
            roots: vec![root(3, Kind::Agent, reply)],
        });
        turn(&mut a, TurnState::Idle);
        frame(&mut screen, &mut vt, &mut a, &mut cache);
        show("inline fr 80x24 turn over", &vt.lines());
        let all = vt.all();
        assert_eq!(count(&all, "On réessaie avec un délai qui grandit."), 1);
        assert_eq!(count(&all, "Ensuite, on garde la file telle quelle."), 1);
        assert_eq!(count(&all, "Et pour les erreurs réseau ?"), 1);
        assert_eq!(count(&all, "Écrire un message…"), 1);
        // In their order, the composer under them.
        let at = |t: &str| all.iter().position(|l| l.contains(t)).expect(t);
        assert!(at("Et pour les erreurs") < at("On réessaie"));
        assert!(at("On réessaie") < at("Ensuite, on garde"));
        assert!(at("Ensuite, on garde") < at("Écrire un message…"));

        // The palette opens in the foot, over the composer; closed, the thread is as it was.
        a.input(Event::Key(KeyEvent::new(
            KeyCode::Char('k'),
            KeyModifiers::CONTROL,
        )));
        frame(&mut screen, &mut vt, &mut a, &mut cache);
        show("inline fr 80x24 palette", &vt.lines());
        let lines = vt.lines();
        let palette = lines
            .iter()
            .position(|l| l.contains("Commandes"))
            .expect("palette");
        let composer = lines.iter().position(|l| l.contains("Écrire un message…"));
        assert!(
            composer.is_some_and(|c| c > palette),
            "the dialog sits above the composer"
        );
        a.input(Event::Key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE)));
        frame(&mut screen, &mut vt, &mut a, &mut cache);
        let all = vt.all();
        assert_eq!(count(&all, "Ensuite, on garde la file telle quelle."), 1);
        assert!(!vt.lines().iter().any(|l| l.contains("Commandes")));

        // Another width: the screen wiped, what fits written again, the composer under it.
        vt.resize(60, 20);
        drawn(&mut screen, &mut vt, &mut a, &mut cache, true);
        let lines = vt.lines();
        show("inline fr 60x20 resized", &lines);
        assert!(
            lines
                .iter()
                .any(|l| l.contains("Ensuite, on garde la file telle"))
        );
        assert!(lines[19].ends_with("Ctrl+K commandes"));
        assert!(lines.iter().all(|l| l.chars().count() <= 60));

        // Another conversation: its title and its messages, under the first one's.
        a.select("b");
        a.apply(EngineEvent::Opened {
            id: "b".into(),
            count: 1,
        });
        a.apply(EngineEvent::Messages {
            id: "b".into(),
            from: 0,
            roots: vec![root(0, Kind::User, "Par où commencer la migration ?")],
        });
        frame(&mut screen, &mut vt, &mut a, &mut cache);
        show("inline fr 60x20 another conversation", &vt.lines());
        let all = vt.all();
        let first = all.iter().position(|l| l.contains("Ensuite, on garde"));
        let second = all
            .iter()
            .position(|l| l.contains("Plan de migration vers Postgres"));
        assert!(first < second, "under the first one's thread");
        assert_eq!(count(&all, "Par où commencer la migration ?"), 1);

        // The list takes the foot's place; left, the composer comes back under the thread.
        a.focus = crate::app::Focus::List;
        frame(&mut screen, &mut vt, &mut a, &mut cache);
        show("inline fr 60x20 list", &vt.lines());
        assert!(
            vt.lines()
                .iter()
                .any(|l| l.contains("Idées pour le week-end"))
        );
        a.input(Event::Key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE)));
        frame(&mut screen, &mut vt, &mut a, &mut cache);
        let lines = vt.lines();
        let message = lines.iter().position(|l| l.contains("Par où commencer"));
        let composer = lines.iter().position(|l| l.contains("Écrire un message…"));
        assert!(message < composer && composer.is_some());

        // A conversation with nothing yet: its empty state, the composer under it.
        a.select("c");
        a.apply(EngineEvent::Opened {
            id: "c".into(),
            count: 0,
        });
        frame(&mut screen, &mut vt, &mut a, &mut cache);
        show("inline fr 60x20 empty", &vt.lines());
        assert!(
            vt.lines()
                .iter()
                .any(|l| l.contains("De quoi veux-tu parler ?"))
        );
    });
}

#[test]
fn a_long_conversation_shown_writes_its_latest_lines_and_says_the_rest() {
    in_lang(Lang::En, || {
        let mut a = app();
        let roots: Vec<_> = (0..200u64)
            .map(|i| {
                let text = format!(
                    "Reply {i}.

With a second paragraph, and a third.

End."
                );
                root(i, if i % 2 == 0 { Kind::User } else { Kind::Agent }, &text)
            })
            .collect();
        a.apply(EngineEvent::Opened {
            id: "a".into(),
            count: 200,
        });
        a.apply(EngineEvent::Messages {
            id: "a".into(),
            from: 0,
            roots,
        });
        let (mut screen, mut cache) = (Inline::new(), Cache::default());
        let mut vt = Vt::new(80, 24);
        frame(&mut screen, &mut vt, &mut a, &mut cache);
        let all = vt.all();
        let said = all
            .iter()
            .find(|l| l.contains("earlier messages are not written here"));
        assert!(said.is_some(), "the messages left out are said");
        assert!(all.len() < 1100, "{} rows", all.len());
        assert_eq!(count(&all, "Reply 199."), 1);
        assert_eq!(count(&all, "Reply 0."), 0);
    });
}

#[test]
fn a_reply_told_again_is_not_written_twice_and_one_that_starts_over_says_so() {
    in_lang(Lang::Fr, || {
        let mut a = app();
        let (mut screen, mut cache) = (Inline::new(), Cache::default());
        let mut vt = Vt::new(80, 24);
        frame(&mut screen, &mut vt, &mut a, &mut cache);
        a.apply(EngineEvent::Logged {
            id: "a".into(),
            roots: vec![root(2, Kind::User, "Et pour les erreurs réseau ?")],
        });
        turn(&mut a, TurnState::Running);
        delta(&mut a, "Premier bloc.\n\nSecond bloc ");
        frame(&mut screen, &mut vt, &mut a, &mut cache);
        assert_eq!(count(&vt.all(), "Premier bloc."), 1);
        // Joined again: the reply so far is told once more, from its start.
        a.apply(EngineEvent::Restream { id: "a".into() });
        frame(&mut screen, &mut vt, &mut a, &mut cache);
        delta(
            &mut a,
            "Premier bloc.\n\nSecond bloc qui grandit.\n\nTroisième ",
        );
        frame(&mut screen, &mut vt, &mut a, &mut cache);
        let all = vt.all();
        assert_eq!(count(&all, "Premier bloc."), 1);
        assert_eq!(count(&all, "Second bloc qui grandit."), 1);
        assert_eq!(count(&all, "La réponse repart du début"), 0);
        // A retry that says something else: said once, then written from its start.
        a.apply(EngineEvent::Restream { id: "a".into() });
        delta(&mut a, "Autre début.\n\nSuite ");
        frame(&mut screen, &mut vt, &mut a, &mut cache);
        let all = vt.all();
        assert_eq!(count(&all, "La réponse repart du début"), 1);
        assert_eq!(count(&all, "Autre début."), 1);
        let reply = "Autre début.\n\nSuite et fin.";
        a.apply(EngineEvent::Logged {
            id: "a".into(),
            roots: vec![root(3, Kind::Agent, reply)],
        });
        turn(&mut a, TurnState::Idle);
        frame(&mut screen, &mut vt, &mut a, &mut cache);
        let all = vt.all();
        assert_eq!(count(&all, "Autre début."), 1);
        assert_eq!(count(&all, "Suite et fin."), 1);

        // A message a search brings is written again under the thread, said as such.
        a.reveal("a", 0);
        frame(&mut screen, &mut vt, &mut a, &mut cache);
        let all = vt.all();
        assert_eq!(count(&all, "Trouvé par la recherche"), 1);
        assert_eq!(count(&all, "Comment éviter que l'interface se fige"), 2);
        frame(&mut screen, &mut vt, &mut a, &mut cache);
        assert_eq!(count(&vt.all(), "Trouvé par la recherche"), 1);
    });
}

#[test]
fn the_palette_switches_the_terminal_to_its_scrollback_and_back() {
    in_lang(Lang::En, || {
        let mut a = app();
        assert!(!a.layout.inline());
        let offered = a.actions();
        assert!(offered.contains(&crate::app::Action::Inline));
        a.run(crate::app::Action::Inline);
        assert!(a.layout.inline());
        assert!(a.actions().contains(&crate::app::Action::FullScreen));
        // A launch option wins until the palette chooses.
        a.layout.launched = Some(false);
        assert!(!a.layout.inline());
        a.run(crate::app::Action::Inline);
        assert!(a.layout.inline());
    });
}

/// In the scrollback, a message a search brings from far above the end is asked alone and
/// written once, said as such: the end stays loaded, no window.
#[test]
fn a_far_message_found_in_the_scrollback_is_written_and_the_end_stays() {
    let page = |a: &mut App<FakePort>, from: u64, to: u64| {
        let roots = (from..to)
            .map(|i| root(i, Kind::User, &format!("message {i}")))
            .collect();
        a.apply(EngineEvent::Messages {
            id: "b".into(),
            from,
            roots,
        });
    };
    in_lang(Lang::En, || {
        let mut a = app();
        a.layout.launched = Some(true);
        let (mut screen, mut cache) = (Inline::new(), Cache::default());
        let mut vt = Vt::new(80, 24);
        a.select("b");
        a.apply(EngineEvent::Opened {
            id: "b".into(),
            count: 1000,
        });
        page(&mut a, 800, 1000);
        frame(&mut screen, &mut vt, &mut a, &mut cache);
        a.reveal("b", 100);
        assert!(a.port.took("load b 100..101"), "the message alone");
        page(&mut a, 100, 101);
        frame(&mut screen, &mut vt, &mut a, &mut cache);
        frame(&mut screen, &mut vt, &mut a, &mut cache);
        let all = vt.all();
        assert_eq!(count(&all, "Found by the search"), 1);
        assert_eq!(count(&all, "message 100"), 1);
        let t = a.thread().unwrap();
        assert!(!t.detached() && t.found.is_none() && t.reveal.is_none());
        assert_eq!(t.roots.len(), 200, "the end as it was");
    });
}
