//! A reply's links: their text and their address where the terminal does not open links, and
//! each of their cells between the link's sequences where it does (`look::links`).

use alpaa_core::Kind;
use alpaa_engine::EngineEvent;
use alpaa_engine::lang::Lang;
use crossterm::event::{Event, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use ratatui::Terminal;
use ratatui::backend::TestBackend;
use ratatui::buffer::CellDiffOption;

use super::{Cache, draw, has, in_lang, render, show};
use crate::app::tests::{app, root};

const LONG: &str = "https://example.com/a/very/long/path/that/goes/on/past/the/end/of/a/line";

#[test]
fn a_replys_links_open_where_the_terminal_can() {
    let reply = format!(
        "The notes are in [the guide](https://example.com/guide), and the long one is {LONG}."
    );
    for l in [Lang::Fr, Lang::En] {
        in_lang(l, || {
            let mut a = app();
            a.apply(EngineEvent::Logged {
                id: "a".into(),
                roots: vec![
                    root(2, Kind::User, "Where are the notes?"),
                    root(3, Kind::Agent, &reply),
                ],
            });
            for (w, h) in [(80, 24), (120, 40)] {
                let (lines, _) = draw(&mut a, w, h);
                show(&format!("{l:?} {w}x{h} links"), &lines);
                assert!(has(&lines, "the guide (https://example.com/guide)"));
                assert!(
                    !has(&lines, "\x1b]8"),
                    "no sequence where links do not open"
                );
            }
            a.setup.links = true;
            let Ok(mut terminal) = Terminal::new(TestBackend::new(80, 24));
            let mut cache = Cache::default();
            let Ok(_) = terminal.draw(|f| render(f, &mut a, &mut cache));
            let guide = "https://example.com/guide";
            assert_eq!(
                opening(&terminal, guide),
                format!("the guide ({guide})").len()
            );
            assert_eq!(opening(&terminal, LONG), LONG.len(), "the long one, whole");
            // Ctrl and a click on it opens it, whatever the terminal.
            let (at, _) = a
                .areas
                .links
                .iter()
                .find(|(_, u)| &**u == guide)
                .unwrap()
                .clone();
            a.input(Event::Mouse(MouseEvent {
                kind: MouseEventKind::Down(MouseButton::Left),
                column: at.x,
                row: at.y,
                modifiers: KeyModifiers::CONTROL,
            }));
            assert!(a.port.took(&format!("open link {guide}")));
        });
    }
}

/// The settings' `[tui] links` goes over what the terminal announced, as soon as the settings
/// are read (a terminal started before it reached its host reads them later); none, the
/// terminal's word stands.
#[test]
fn the_settings_say_whether_links_open() {
    let mut a = app();
    let now = std::time::Instant::now();
    a.setup.terminal_links = Some(true);
    a.port.links.set(Some(false));
    a.tick(now + std::time::Duration::from_secs(2));
    assert!(!a.setup.links);
    a.port.links.set(None);
    a.tick(now + std::time::Duration::from_secs(4));
    assert!(a.setup.links);
}

/// Whether a cell of `terminal`'s screen holds exactly `symbol`.
fn drawn(terminal: &Terminal<TestBackend>, symbol: &str) -> bool {
    let cells = terminal.backend().buffer().content();
    cells.iter().any(|c| c.symbol() == symbol)
}

/// The cells of `terminal`'s screen that open `url`, each piece counted by its width.
fn opening(terminal: &Terminal<TestBackend>, url: &str) -> usize {
    terminal
        .backend()
        .buffer()
        .content()
        .iter()
        .filter(|c| c.symbol().starts_with("\x1b]8;id=") && c.symbol().contains(url))
        .map(|c| match c.diff_option {
            CellDiffOption::ForcedWidth(w) => usize::from(w.get()),
            _ => 0,
        })
        .sum()
}

/// The user's own words keep their addresses as typed and open them; so do a side question and
/// its answer, in their dialog, where the thread's links are out of reach.
#[test]
fn the_users_words_and_side_answers_open_their_links() {
    use alpaa_engine::side::{Aside, SideUpdate};
    let mine = "https://example.com/mine";
    let user = format!("See {mine}, then [the doc](https://x.y/doc).");
    let side = SideUpdate::Kept(vec![Aside {
        q: "Where, as https://example.com/q says?".into(),
        a: "In [the guide](https://example.com/guide).".into(),
        at: 1,
    }]);
    let thread = vec![root(2, Kind::User, &user), root(3, Kind::Agent, "Read.")];
    // As the screen shows them where links do not open: the words as typed, the address
    // underlined; in a side question too.
    for l in [Lang::Fr, Lang::En] {
        in_lang(l, || {
            let mut a = app();
            a.apply(EngineEvent::Logged {
                id: "a".into(),
                roots: thread.clone(),
            });
            let (lines, _) = draw(&mut a, 80, 24);
            show(&format!("{l:?} 80x24 user-links"), &lines);
            assert!(has(&lines, &user));
            a.run(crate::app::Action::SideChat);
            a.apply(EngineEvent::Side {
                id: "a".into(),
                update: side.clone(),
            });
            for (w, h) in [(80, 24), (120, 40)] {
                let (lines, _) = draw(&mut a, w, h);
                show(&format!("{l:?} {w}x{h} side-links"), &lines);
                assert!(has(&lines, "In the guide (https://example.com/guide)."));
            }
        });
    }

    let mut a = app();
    a.apply(EngineEvent::Logged {
        id: "a".into(),
        roots: thread,
    });
    a.setup.links = true;
    let Ok(mut terminal) = Terminal::new(TestBackend::new(80, 24));
    let mut cache = Cache::default();
    let Ok(_) = terminal.draw(|f| render(f, &mut a, &mut cache));
    // The address's own cells, under the user's message's key: one piece, where it shows.
    assert!(drawn(
        &terminal,
        &format!("\x1b]8;id=2.0;{mine}\x1b\\{mine}\x1b]8;;\x1b\\")
    ));
    let (was, _) = a
        .areas
        .links
        .iter()
        .find(|(_, u)| &**u == mine)
        .unwrap()
        .clone();
    // Written in Markdown, the address alone opens: the user's words are not read as Markdown.
    assert_eq!(
        opening(&terminal, "https://x.y/doc"),
        "https://x.y/doc".len()
    );

    a.run(crate::app::Action::SideChat);
    a.apply(EngineEvent::Side {
        id: "a".into(),
        update: side,
    });
    let Ok(_) = terminal.draw(|f| render(f, &mut a, &mut cache));
    let q = "https://example.com/q";
    let side_key = crate::view::links::SIDE_KEY;
    assert!(drawn(
        &terminal,
        &format!("\x1b]8;id={side_key}.0;{q}\x1b\\{q}\x1b]8;;\x1b\\")
    ));
    let guide = "https://example.com/guide";
    assert_eq!(
        opening(&terminal, guide),
        format!("the guide ({guide})").len()
    );
    assert_eq!(
        opening(&terminal, mine),
        0,
        "the thread's, under the dialog, stay text"
    );
    assert!(a.areas.links.iter().all(|(_, u)| &**u != mine));
    let (at, _) = a
        .areas
        .links
        .iter()
        .find(|(_, u)| &**u == guide)
        .unwrap()
        .clone();
    a.input(Event::Mouse(MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: at.x,
        row: at.y,
        modifiers: KeyModifiers::CONTROL,
    }));
    assert!(a.port.took(&format!("open link {guide}")));
    assert!(a.overlay.is_some(), "the dialog stays");

    // A screen that draws no thread leaves no link to open where one was.
    a.input(super::key(crossterm::event::KeyCode::Esc));
    a.input(super::ctrl('n'));
    let Ok(_) = terminal.draw(|f| render(f, &mut a, &mut cache));
    a.input(Event::Mouse(MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: was.x,
        row: was.y,
        modifiers: KeyModifiers::CONTROL,
    }));
    assert!(!a.port.took(&format!("open link {mine}")));
}

/// The links the thread shows open from the keyboard too: the palette offers them, a dialog
/// lists them in their order on screen, each once, and Enter opens the one highlighted; with a
/// single link, it opens at once.
#[test]
fn the_links_shown_open_from_the_keyboard() {
    use crossterm::event::KeyCode;

    use super::key;
    use crate::app::{Action, Overlay};
    let guide = "https://example.com/guide";
    let reply = format!("See [the guide]({guide}), then {LONG}, and [again]({guide}).");
    for l in [Lang::Fr, Lang::En] {
        in_lang(l, || {
            let mut a = app();
            a.apply(EngineEvent::Logged {
                id: "a".into(),
                roots: vec![
                    root(2, Kind::User, "Where are the notes?"),
                    root(3, Kind::Agent, &reply),
                ],
            });
            draw(&mut a, 80, 24);
            assert!(a.actions().contains(&Action::OpenLinks));
            a.run(Action::OpenLinks);
            let Some(Overlay::Links(d)) = &a.overlay else {
                panic!("the links' dialog")
            };
            let urls: Vec<&str> = d.urls.iter().map(|u| &**u).collect();
            assert_eq!(urls, [guide, LONG]);
            let (lines, _) = draw(&mut a, 80, 24);
            show(&format!("{l:?} 80x24 links dialog"), &lines);
            // The long one on its own row, cut to the dialog: the thread under it shows it whole.
            assert!(
                lines
                    .iter()
                    .any(|r| r.contains("https://example.com/a/very") && r.contains("of/a…")),
                "{lines:?}"
            );
            a.input(key(KeyCode::Down));
            a.input(key(KeyCode::Enter));
            assert!(a.port.took(&format!("open link {LONG}")));
            assert!(a.overlay.is_none());
        });
    }
    // No link shown: nothing offered. One link: it opens at once.
    let mut a = app();
    a.apply(EngineEvent::Logged {
        id: "b".into(),
        roots: vec![root(3, Kind::Agent, "No address here.")],
    });
    draw(&mut a, 80, 24);
    assert!(!a.actions().contains(&Action::OpenLinks));
    let mut a = app();
    a.apply(EngineEvent::Logged {
        id: "a".into(),
        roots: vec![root(3, Kind::Agent, &format!("See [the guide]({guide})."))],
    });
    draw(&mut a, 80, 24);
    a.run(Action::OpenLinks);
    assert!(a.port.took(&format!("open link {guide}")));
    assert!(a.overlay.is_none());
}
