//! The screens, drawn into a test terminal at 80×24 and 120×40, in French and in English: the
//! drawings are printed (`cargo test --workspace --lib view::tests -- --nocapture`) to be looked at, and checked for
//! what each state must say and where. `tools/tui-shots.ps1` paints them, colors included.

use alpaa_core::Kind;
use alpaa_engine::config::ConnectorKind;
use alpaa_engine::lang::{self, Lang};
use alpaa_engine::{EngineEvent, Failure, FailureKind, TurnState};
use crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers};
use ratatui::Terminal;
use ratatui::backend::TestBackend;

use super::{Cache, render};
use crate::app::tests::{FakePort, LOCKED, app, at, connector, meta, queued, root, type_text};
use crate::app::{App, Overlay};
use crate::port::{Msg, Port};
use alpaa_engine::host::LinkState;

mod acp;
mod adds;
mod agent;
mod bang;
mod bench;
mod browser;
mod copies;
mod cutover;
mod decisions;
mod dialogs;
mod dictation;
mod editor;
mod export;
mod folds;
mod fork;
mod fresh;
mod goal;
mod goto;
mod images;
mod imports;
mod inline;
mod jobs;
mod links;
mod list;
mod machine;
mod marks;
mod mcp;
mod optimize;
mod phone;
mod presets;
mod providers;
mod python;
mod ready;
mod recall;
mod recent;
mod redirects;
mod rooms;
mod rules;
mod scripts;
mod select;
mod sent;
mod server;
mod settings;
mod side;
mod skills;
mod slash;
mod speeds;
mod spread;
mod steps;
mod subagent_limits;
mod subagents;
mod subchats;
mod switch;
mod synced;
mod tab;
mod tasks;
mod todos;
mod unfinished;
mod usage;
mod waiting;
mod wake;
mod worklists;

/// This thread's language until dropped, then the one it said before (a panic included).
struct Here(Option<Lang>);

impl Here {
    fn say(l: Lang) -> Here {
        Here(lang::tests_here(Some(l)))
    }
}

impl Drop for Here {
    fn drop(&mut self) {
        lang::tests_here(self.0);
    }
}

/// Runs `f` with the interface in English on this thread, whatever another test draws in.
pub(crate) fn in_english<T>(f: impl FnOnce() -> T) -> T {
    let _here = Here::say(Lang::En);
    f()
}

/// Runs `f` with the interface in `l` on this thread (the language is the process's in the
/// app: each test thread says its own, and the tests that draw run side by side).
fn in_lang<T>(l: Lang, f: impl FnOnce() -> T) -> T {
    let _here = Here::say(l);
    crate::theme::set(super::shots::theme());
    f()
}

/// The screen as text, its trailing spaces cut; and where the cursor is.
fn draw<P: Port>(app: &mut App<P>, w: u16, h: u16) -> (Vec<String>, Option<(u16, u16)>) {
    let Ok(mut terminal) = Terminal::new(TestBackend::new(w, h));
    let mut cache = Cache::default();
    // Twice: what the first drawing settles (the scroll's place) shows in the second.
    for _ in 0..2 {
        let Ok(_) = terminal.draw(|f| render(f, app, &mut cache));
    }
    let backend = terminal.backend();
    let cursor = backend
        .cursor_visible()
        .then(|| (backend.cursor_position().x, backend.cursor_position().y));
    let buf = backend.buffer();
    super::shots::keep(buf, cursor);
    let lines = (0..h)
        .map(|y| {
            let mut s = String::new();
            for x in 0..w {
                s.push_str(buf[(x, y)].symbol());
            }
            s.trim_end().to_string()
        })
        .collect();
    (lines, cursor)
}

fn show(name: &str, lines: &[String]) {
    super::shots::save(name);
    let w = lines.iter().map(|l| l.chars().count()).max().unwrap_or(0);
    println!("\n=== {name} ===");
    for l in lines {
        println!("|{l}{}|", " ".repeat(w.saturating_sub(l.chars().count())));
    }
}

fn has(lines: &[String], text: &str) -> bool {
    lines.iter().any(|l| l.contains(text))
}

fn row_of(lines: &[String], text: &str) -> Option<usize> {
    lines.iter().position(|l| l.contains(text))
}

fn ctrl(c: char) -> Event {
    Event::Key(KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL))
}

fn key(code: KeyCode) -> Event {
    Event::Key(KeyEvent::new(code, KeyModifiers::NONE))
}

/// Whether `line` ends with the mark of a turn at work (a step of its turn of dots).
fn ends_at_work(line: &str) -> bool {
    line.chars()
        .next_back()
        .is_some_and(|c| ('\u{2801}'..='\u{28FF}').contains(&c))
}

#[test]
fn a_conversation_wide_with_its_list_and_narrow_without() {
    in_lang(Lang::Fr, || {
        let mut a = app();
        let (lines, cursor) = draw(&mut a, 120, 40);
        show("fr 120x40 conversation", &lines);
        // The list beside: the name, the groups by date, the conversation shown with its bar.
        assert!(lines[1].contains("a1pa"));
        assert!(has(&lines, "Aujourd'hui"));
        let shown = row_of(&lines, "Architecture du").expect("its row");
        assert!(lines[shown].starts_with('┃'));
        assert!(has(&lines, "Hier"));
        // The user's message on its card, the reply lined up with its text.
        assert!(has(&lines, "┃  Comment éviter que l'interface se fige"));
        assert!(has(&lines, "   L'idée"));
        assert!(has(&lines, " fn spawn_worker(rx: Receiver<Job>) {"));
        assert!(has(&lines, "   - Le fil UI ne fait que dessiner."));
        assert!(has(&lines, "│ Le plus important"));
        // The composer's card: its text, what it runs on, its edge; the status line last.
        let composer = row_of(&lines, "┃  Écrire un message…").expect("composer");
        assert_eq!(composer, 35);
        assert!(lines[37].contains("Opus 5.5"));
        assert!(lines[37].contains("Claude Perso"));
        assert!(lines[37].contains("━━━─────"));
        assert!(lines[37].contains("42 %, réinitialisé dans 2 h 10"));
        assert!(lines[38].contains('╹'));
        assert!(lines[39].ends_with("Ctrl+K commandes"));
        assert_eq!(cursor.map(|c| c.1), Some(35));

        let (lines, _) = draw(&mut a, 80, 24);
        show("fr 80x24 conversation (the end)", &lines);
        // No list: the title over the thread, which follows its end.
        assert!(lines[1].contains("Architecture du flux d'événements"));
        assert!(!has(&lines, "Aujourd'hui"));
        assert!(has(
            &lines,
            "Tu veux que je l'applique au module de synchronisation ?"
        ));
        assert!(lines[23].ends_with("Ctrl+K commandes"));
        for l in &lines {
            assert!(l.chars().count() <= 80, "too wide: {l}");
        }
    });
}

#[test]
fn empty_states() {
    for (l, title) in [
        (Lang::Fr, "Connecte un modèle pour commencer"),
        (Lang::En, "Connect a model to start"),
    ] {
        in_lang(l, || {
            let mut a = App::new(FakePort::default(), Vec::new(), Vec::new());
            let (lines, _) = draw(&mut a, 80, 24);
            show(&format!("{l:?} 80x24 first start, no connector"), &lines);
            assert!(has(&lines, title));
            assert!(has(&lines, "a1pa"));
            assert!(has(&lines, "Claude Code…"), "looked for, in its place");
            let (lines, _) = draw(&mut a, 120, 40);
            show(&format!("{l:?} 120x40 first start, no connector"), &lines);
            assert!(has(&lines, title));
            // The mark, when there is room for it.
            assert!(has(&lines, "▄█▄"));
        });
    }
    // The CLIs found: the palette's action that adds one, the command that installs the other.
    in_lang(Lang::Fr, || {
        use alpaa_engine::detect::{Cli, Found};
        let mut a = App::new(FakePort::default(), Vec::new(), Vec::new());
        a.handle(crate::port::Msg::Clis(vec![
            Cli {
                kind: ConnectorKind::AnthropicAccount,
                found: Found::SignedIn,
            },
            Cli {
                kind: ConnectorKind::ChatgptAccount,
                found: Found::Missing,
            },
        ]));
        let (lines, _) = draw(&mut a, 80, 24);
        show("fr 80x24 CLIs found, no connector", &lines);
        assert!(has(&lines, "Claude Code est connecté sur cet ordinateur."));
        assert!(has(&lines, "Ctrl+K Utiliser le compte Claude Code"));
        assert!(has(&lines, "npm install -g @openai/codex"));
        assert!(matches!(
            a.actions().first(),
            Some(crate::app::Action::UseAccount(
                ConnectorKind::AnthropicAccount
            ))
        ));
    });
    in_lang(Lang::En, || {
        let port = FakePort::default();
        let connectors = vec![connector("demo", ConnectorKind::Demo, "Demo", None)];
        let mut a = App::new(port, vec![meta("x", "", at(10))], connectors);
        a.apply(EngineEvent::Opened {
            id: "x".into(),
            count: 0,
        });
        let (lines, _) = draw(&mut a, 120, 40);
        show("en 120x40 new conversation", &lines);
        assert!(has(&lines, "What do you want to talk about?"));
        assert!(has(&lines, "▄█▄"));
        assert!(has(&lines, "┃ New conversation"));
        // Too low for the mark: the sentences alone.
        let (lines, _) = draw(&mut a, 80, 16);
        assert!(has(&lines, "What do you want to talk about?"));
        assert!(!has(&lines, "▄█▄"));
        // Nothing opened yet: nothing on screen, no spinner (a local read).
        let mut b = App::new(
            FakePort::default(),
            vec![meta("y", "Later", at(10))],
            Vec::new(),
        );
        let (lines, _) = draw(&mut b, 80, 24);
        assert!(!has(&lines, "What do you want"));
    });
}

#[test]
fn streaming_shows_whole_words_and_says_how_to_stop() {
    for (l, running, stop) in [
        (Lang::Fr, "Réponse en cours", "Échap arrêter"),
        (Lang::En, "Answering", "Esc stop"),
    ] {
        in_lang(l, || {
            let mut a = app();
            a.apply(EngineEvent::Logged {
                id: "a".into(),
                roots: vec![root(2, Kind::User, "Et pour les tests ?")],
            });
            a.apply(EngineEvent::Turn {
                id: "a".into(),
                state: TurnState::Running,
                began: None,
            });
            a.apply(EngineEvent::Delta {
                id: "a".into(),
                thought: false,
                text: "On teste chaque **vue** à part.\n\n- un test par état\n- un test par cl"
                    .into(),
            });
            let (lines, _) = draw(&mut a, 80, 24);
            show(&format!("{l:?} 80x24 streaming"), &lines);
            assert!(has(&lines, "On teste chaque vue à part."));
            assert!(has(&lines, "- un test par état"));
            // The word being written waits for its end.
            assert!(!has(&lines, "par cl"));
            assert!(lines[23].contains(running));
            assert!(lines[23].contains(stop));
            assert!(ends_at_work(
                lines[23].trim_start().split(' ').next().unwrap_or("")
            ));
            // The list marks the conversation at work.
            let (wide, _) = draw(&mut a, 120, 40);
            show(&format!("{l:?} 120x40 streaming"), &wide);
            let row = row_of(&wide, "Architecture du flux").expect("row");
            let list_part: String = wide[row].chars().take(34).collect();
            assert!(ends_at_work(list_part.trim_end()), "{}", wide[row]);
        });
    }
}

#[test]
fn a_failure_in_place_with_what_to_do() {
    for (l, text, hint, other) in [
        (
            Lang::Fr,
            "Ce compte n'est plus connecté.",
            "Ctrl+R se reconnecter",
            "Ctrl+P utiliser un autre compte",
        ),
        (
            Lang::En,
            "This account is no longer signed in.",
            "Ctrl+R sign in again",
            "Ctrl+P use another account",
        ),
    ] {
        in_lang(l, || {
            let mut a = app();
            a.apply(EngineEvent::Failure {
                id: "a".into(),
                failure: Failure {
                    kind: FailureKind::Auth,
                    text: format!("Invalid API key {} Please run /login", char::from(0xB7_u8)),
                    connector: Some("claude".into()),
                },
            });
            let (lines, _) = draw(&mut a, 80, 24);
            show(&format!("{l:?} 80x24 failure"), &lines);
            assert!(has(&lines, &format!("┃  {text}")));
            assert!(has(&lines, "┃  Invalid API key. Please run /login"));
            assert!(has(&lines, &format!("┃  {hint}")));
            // Another account at once, beside the sign-in (docs/CONNECTORS.md §5.3).
            assert!(has(&lines, other), "{lines:#?}");
            a.input(ctrl('r'));
            assert!(a.port.took("login claude"));
        });
    }
}

#[test]
fn a_reply_stopped_by_the_output_limit_says_it_stands() {
    in_lang(Lang::Fr, || {
        let mut a = app();
        a.apply(EngineEvent::Failure {
            id: "a".into(),
            failure: Failure {
                kind: FailureKind::Cut,
                text: "stopped: max_tokens".into(),
                connector: Some("claude".into()),
            },
        });
        let (lines, _) = draw(&mut a, 80, 24);
        show("fr 80x24 failure cut", &lines);
        assert!(has(&lines, "limite de sortie"), "{lines:#?}");
        assert!(
            !has(&lines, "Le fournisseur n'a pas pris"),
            "never a refusal"
        );
    });
}

#[test]
fn the_queue_above_the_composer() {
    in_lang(Lang::Fr, || {
        let mut a = app();
        a.apply(EngineEvent::Turn {
            id: "a".into(),
            state: TurnState::Running,
            began: None,
        });
        let mut list = a.list.clone();
        list[0].queue = vec![
            queued(1, "Oui, et garde la même API publique."),
            queued(2, "Ajoute aussi un test de charge\navec mille vues"),
            queued(3, "Et documente-le"),
            queued(4, "Merci"),
        ];
        a.apply(EngineEvent::Conversations(list));
        type_text(&mut a, "Une dernière chose");
        let (lines, cursor) = draw(&mut a, 80, 24);
        show("fr 80x24 queue during a turn", &lines);
        let q = row_of(&lines, "┃  › Oui, et garde la même API publique.").expect("queue");
        assert!(lines[q + 1].contains("› Ajoute aussi un test de charge"));
        assert!(lines[q + 3].contains("et 1 de plus"));
        assert!(lines[q + 6].contains("┃  Une dernière chose"));
        assert!(lines[23].ends_with("Entrée mettre en file"));
        let (wide, _) = draw(&mut a, 150, 40);
        show("fr 150x40 queue during a turn", &wide);
        assert!(wide[39].ends_with("Entrée mettre en file   Ctrl+S envoyer maintenant"));
        // After the column's margin and the card's bar and air.
        assert_eq!(cursor, Some((2 + 3 + 18, (q + 6) as u16)));
    });
}

/// The files joined to the draft, on a line of the composer's card above its text.
#[test]
fn files_joined_above_the_field() {
    in_lang(Lang::Fr, || {
        let mut a = app();
        let mut list = a.list.clone();
        list[0].files = ["capture.png", "notes.md"]
            .map(|n| alpaa_engine::conversations::Attachment {
                id: n.into(),
                name: n.into(),
            })
            .to_vec();
        a.apply(EngineEvent::Conversations(list));
        type_text(&mut a, "Que montre cette capture ?");
        let (lines, _) = draw(&mut a, 80, 24);
        show("fr 80x24 files", &lines);
        let row = row_of(&lines, "┃  Joints : capture.png, notes.md").expect("files");
        assert!(lines[row + 1].contains("┃  Que montre cette capture ?"));
        // Sent while a file is still being added: it waits for it, said on the same line.
        let dir = tempfile::tempdir().unwrap();
        let plan = dir.path().join("plan.png");
        std::fs::write(&plan, b"x").unwrap();
        a.input(Event::Paste(plan.display().to_string()));
        a.input(Event::Key(KeyEvent::new(
            KeyCode::Enter,
            KeyModifiers::NONE,
        )));
        let (lines, _) = draw(&mut a, 80, 24);
        show("fr 80x24 files held", &lines);
        assert!(has(&lines, "part dès que ses fichiers sont joints"));
        assert!(
            has(&lines, "┃  Que montre cette capture ?"),
            "the text stays"
        );
    });
}

#[test]
fn a_conversation_open_in_the_window() {
    for (l, line) in [
        (Lang::Fr, "Ouverte dans un autre a1pa"),
        (Lang::En, "Open in another a1pa"),
    ] {
        in_lang(l, || {
            let mut a = app();
            a.input(Event::Key(KeyEvent::new(KeyCode::Down, KeyModifiers::ALT)));
            a.apply(EngineEvent::Failure {
                id: "b".into(),
                failure: Failure {
                    kind: FailureKind::Disk,
                    text: LOCKED.into(),
                    connector: None,
                },
            });
            // Sent meanwhile: the engine queued it, on disk.
            let mut list = a.list.clone();
            list[1].queue = vec![queued(1, "On part sur Postgres 17")];
            a.apply(EngineEvent::Conversations(list));
            let (lines, _) = draw(&mut a, 120, 40);
            show(&format!("{l:?} 120x40 open in the window"), &lines);
            assert!(has(&lines, line));
            assert!(has(&lines, "› On part sur Postgres 17"));
            // Nothing alarming: no failure card.
            assert!(!has(&lines, LOCKED));
        });
    }
}

/// A client of the window that joins while a reply is written: what it showed before the link
/// is void, and the host's catch-up shows the reply from its start, running.
#[test]
fn a_client_joining_mid_stream_shows_the_reply_so_far() {
    for (l, running) in [(Lang::Fr, "Réponse en cours"), (Lang::En, "Answering")] {
        in_lang(l, || {
            let mut a = app();
            a.apply(EngineEvent::Delta {
                id: "a".into(),
                thought: false,
                text: "Ancienne réponse.\n\n".into(),
            });
            a.handle(Msg::Link(LinkState::Connected));
            let list = a.list.clone();
            a.apply(EngineEvent::Conversations(list));
            a.apply(EngineEvent::Logged {
                id: "a".into(),
                roots: vec![root(2, Kind::User, "Et pour les tests ?")],
            });
            a.apply(EngineEvent::Turn {
                id: "a".into(),
                state: TurnState::Running,
                began: None,
            });
            a.apply(EngineEvent::Delta {
                id: "a".into(),
                thought: false,
                text: "On teste chaque **vue** à part.\n\n- un test par état\n- un test par cl"
                    .into(),
            });
            for (w, h) in [(80, 24), (120, 40)] {
                let (lines, _) = draw(&mut a, w, h);
                show(&format!("{l:?} {w}x{h} client mid-stream"), &lines);
                assert!(has(&lines, "On teste chaque vue à part."));
                assert!(has(&lines, "- un test par état"));
                assert!(!has(&lines, "Ancienne réponse."));
                assert!(has(&lines, running));
            }
        });
    }
}

/// The engine's host is another build: one calm line, nothing else to do.
#[test]
fn a_host_of_another_build_is_said_in_one_line() {
    for (l, line) in [
        (Lang::Fr, "Un autre a1pa, d'une autre version"),
        (Lang::En, "Another a1pa, of another version"),
    ] {
        in_lang(l, || {
            let mut a = app();
            a.handle(Msg::Link(LinkState::OtherBuild {
                theirs: "0.1.0+other".into(),
            }));
            for (w, h) in [(80, 24), (120, 40)] {
                let (lines, _) = draw(&mut a, w, h);
                show(&format!("{l:?} {w}x{h} another build"), &lines);
                assert!(has(&lines, line));
            }
        });
    }
}

#[test]
fn a_newer_version_in_place_is_said_in_one_line() {
    for (l, host, client) in [
        (
            Lang::Fr,
            "Nouvelle version prête : relance a1pa pour l'utiliser.",
            "Nouvelle version prête : redémarre la fenêtre, puis ce terminal.",
        ),
        (
            Lang::En,
            "New version ready: start a1pa again to use it.",
            "New version ready: restart the window, then this terminal.",
        ),
    ] {
        in_lang(l, || {
            let mut a = app();
            a.apply(alpaa_engine::EngineEvent::Update(
                alpaa_engine::update::Update::Fetching {
                    version: "0.1.0-dev.12".into(),
                },
            ));
            assert!(!has(&draw(&mut a, 120, 40).0, client));
            a.apply(alpaa_engine::EngineEvent::Update(
                alpaa_engine::update::Update::Ready { version: None },
            ));
            // A client of the window: the window restarts first.
            for (w, h) in [(80, 24), (120, 40)] {
                let (lines, _) = draw(&mut a, w, h);
                show(&format!("{l:?} {w}x{h} update ready"), &lines);
                assert!(has(&lines, client));
            }
            // The host: this terminal starts again.
            a.hosting = true;
            assert!(has(&draw(&mut a, 80, 24).0, host));
        });
    }
}

#[test]
fn scrolled_up_the_reader_stays_put_while_the_reply_grows() {
    in_lang(Lang::En, || {
        let mut a = app();
        let (end, _) = draw(&mut a, 80, 24);
        a.input(key(KeyCode::PageUp));
        let (up, _) = draw(&mut a, 80, 24);
        show("en 80x24 scrolled up", &up);
        assert_ne!(end, up);
        assert!(has(&up, "Jump to bottom (Ctrl+End)"));
        // A reply streams in below: what the reader sees does not move.
        a.apply(EngineEvent::Turn {
            id: "a".into(),
            state: TurnState::Running,
            began: None,
        });
        a.apply(EngineEvent::Delta {
            id: "a".into(),
            thought: false,
            text: "Une ligne.\nUne autre.\n\n".into(),
        });
        let (still, _) = draw(&mut a, 80, 24);
        assert_eq!(still[3..12], up[3..12]);
        // Back at the end, it follows again.
        a.input(Event::Key(KeyEvent::new(
            KeyCode::End,
            KeyModifiers::CONTROL,
        )));
        let (bottom, _) = draw(&mut a, 80, 24);
        assert!(has(&bottom, "Une ligne."));
        assert!(!has(&bottom, "Jump to bottom"));
    });
}

/// A turn sent from here shows from its message down, the reply written under it, until the
/// reply fills the screen; then the end is followed.
#[test]
fn a_new_turn_starts_at_the_top() {
    in_lang(Lang::En, || {
        let mut a = app();
        type_text(&mut a, "Et pour les tests ?");
        a.input(key(KeyCode::Enter));
        a.apply(EngineEvent::Logged {
            id: "a".into(),
            roots: vec![root(2, Kind::User, "Et pour les tests ?")],
        });
        a.apply(EngineEvent::Turn {
            id: "a".into(),
            state: TurnState::Running,
            began: None,
        });
        a.apply(EngineEvent::Delta {
            id: "a".into(),
            thought: false,
            text: "On teste chaque vue à part, et chaque état de chaque vue.\n\n".into(),
        });
        let (lines, _) = draw(&mut a, 80, 24);
        show("en 80x24 new turn at the top", &lines);
        let sent = row_of(&lines, "┃  Et pour les tests ?").expect("the message");
        assert_eq!(sent, 5, "under the title, a line of air, its card's air");
        assert!(has(&lines, "On teste chaque vue à part"));
        assert!(!has(&lines, "module de synchronisation"));
        // A gesture up moves from what is on screen, line by line; down, back to the turn.
        a.input(Event::Key(KeyEvent::new(KeyCode::Up, KeyModifiers::SHIFT)));
        let (up, _) = draw(&mut a, 80, 24);
        assert_eq!(row_of(&up, "┃  Et pour les tests ?"), Some(sent + 3));
        a.input(Event::Key(KeyEvent::new(
            KeyCode::Down,
            KeyModifiers::SHIFT,
        )));
        let (back, _) = draw(&mut a, 80, 24);
        assert_eq!(row_of(&back, "┃  Et pour les tests ?"), Some(sent));
        assert!(!has(&back, "Jump to bottom"));
        // The reply grows past the screen: its end is followed.
        let long: String = (0..30).map(|k| format!("Ligne numéro {k}.\n\n")).collect();
        a.apply(EngineEvent::Delta {
            id: "a".into(),
            thought: false,
            text: long,
        });
        let (lines, _) = draw(&mut a, 80, 24);
        assert!(has(&lines, "Ligne numéro 29."));
        assert!(!has(&lines, "Et pour les tests ?"));
        // Scrolled up by the user: the view is theirs.
        a.input(key(KeyCode::PageUp));
        let (up, _) = draw(&mut a, 80, 24);
        assert!(has(&up, "Jump to bottom"));
    });
}

#[test]
fn the_list_alone_on_a_narrow_screen() {
    in_lang(Lang::En, || {
        let mut a = app();
        a.input(key(KeyCode::Tab));
        let (lines, _) = draw(&mut a, 80, 24);
        show("en 80x24 list", &lines);
        assert!(lines[1].contains("a1pa"));
        assert!(lines[3].contains("Today"));
        assert!(has(&lines, "Architecture du flux d'événements"));
        assert!(has(&lines, "Yesterday"));
        assert!(!has(&lines, "Write a message"));
    });
}

/// Any size, any state: nothing drawn outside the screen, nothing panics.
#[test]
fn every_state_draws_at_any_size() {
    in_lang(Lang::Fr, || {
        let mut a = app();
        let mut list = a.list.clone();
        list[0].queue = (0..6).map(|k| queued(k, "en file")).collect();
        list[0].folders = vec!["D:\\work\\a1pa".into()];
        a.apply(EngineEvent::Conversations(list));
        a.apply(EngineEvent::Turn {
            id: "a".into(),
            state: TurnState::Running,
            began: None,
        });
        a.apply(EngineEvent::Approval {
            id: "a".into(),
            approval: agent::approval("p1", alpaa_core::Need::Command, "cargo test"),
        });
        type_text(&mut a, &"long message ".repeat(40));
        for (w, h) in [
            (20, 6),
            (24, 8),
            (33, 11),
            (80, 24),
            (99, 30),
            (100, 30),
            (250, 70),
        ] {
            for overlay in 0..5 {
                a.overlay = match overlay {
                    1 => Some(Overlay::Picker(crate::app::Picker::new(
                        &a.connectors,
                        None,
                        &a.order,
                    ))),
                    2 => Some(Overlay::Palette(crate::app::Palette::new())),
                    3 => Some(Overlay::Help(0)),
                    4 => Some(Overlay::Modes(crate::app::Modes::new(
                        a.mode(),
                        a.modes(),
                        a.mode_picked(),
                    ))),
                    _ => None,
                };
                let (lines, cursor) = draw(&mut a, w, h);
                assert_eq!(lines.len(), h as usize);
                if let Some((x, y)) = cursor {
                    assert!(x < w && y < h, "cursor off screen at {w}x{h}");
                }
            }
        }
        a.overlay = None;
        let (lines, _) = draw(&mut a, 40, 12);
        show("fr 40x12 everything at once", &lines);
        // The status line and a row of the composer are always there.
        assert!(has(&lines, "L'agent attend ta réponse"));
        assert!(has(&lines, "long message"));
    });
}
