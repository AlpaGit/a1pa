//! Dictation in the terminal: Alt+D listens, Enter writes what was said at the cursor (and sends
//! it once it is in when pressed again meanwhile), Escape drops it; with no model here the status
//! line offers one, and Alt+D again fetches it. Recorded sound and a set sentence, never the
//! microphone nor the network.

use std::sync::Arc;

use alpaa_engine::dictation::{
    Dictation, DictationConfig, Failure, Heard, Seams, catalog, mic, run, store,
};
use crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers};

use super::App;
use super::tests::{FakePort, app, key, type_text};
use crate::port::Msg;

pub(crate) fn alt(c: char) -> Event {
    Event::Key(KeyEvent::new(KeyCode::Char(c), KeyModifiers::ALT))
}

/// The smallest model that speaks French, as the settings' choice.
pub(crate) fn model() -> &'static catalog::Model {
    catalog::all()
        .iter()
        .filter(|m| m.speaks("fr"))
        .min_by_key(|m| m.size)
        .unwrap()
}

/// The test app with a dictation; its model here or not.
pub(crate) fn dictating(here: bool, dir: &std::path::Path) -> App<FakePort> {
    // A test's process: a dictation dropped ends its tasks before the test's folder goes.
    alpaa_engine::tests_without_disk_flush();
    let mut app = app();
    let seams = Seams {
        mic: Box::new(mic::Recorded(vec![0.2; 1_600])),
        ear: Arc::new(run::Scripted("bonjour".into())),
        source: Arc::new(store::Slow),
        chosen_here: here,
    };
    let settings = || DictationConfig {
        model: Some(model().id.clone()),
        language: Some("fr".into()),
        ..DictationConfig::default()
    };
    let (d, _rx) = Dictation::standalone(dir, settings, seams).unwrap();
    app.port.dictation = Some(d);
    app
}

fn line(app: &App<FakePort>) -> Option<String> {
    app.dictation_line()
        .map(|(_, l)| l)
        .or_else(|| app.dictation_note())
}

#[test]
fn what_is_said_is_written_at_the_cursor_and_sent_when_asked() {
    // The lines compared are in English, whatever another test draws in.
    crate::view::tests::in_english(said_and_written);
}

fn said_and_written() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = dictating(true, dir.path());
    type_text(&mut app, "Pour la revue :");
    app.input(alt('d'));
    assert!(app.listening());
    assert_eq!(app.dictation_line().map(|(on, _)| on), Some(true));
    // Enter writes what was said; nothing is sent.
    app.input(key(KeyCode::Enter));
    assert!(!app.listening());
    assert_eq!(line(&app).as_deref(), Some(texts_writing()));
    // Enter again while it is written: the message goes once the words are in.
    app.input(key(KeyCode::Enter));
    assert_eq!(app.port.count("send"), 0);
    app.handle(Msg::Heard(Heard::Text(1, "bonjour tout le monde".into())));
    assert!(
        app.port
            .took("send a Pour la revue : bonjour tout le monde"),
        "{:?}",
        app.port.calls.borrow()
    );
    // Escape drops a dictation: nothing is written, the field keeps what was typed.
    type_text(&mut app, "Encore");
    app.input(alt('d'));
    assert!(app.listening());
    app.input(key(KeyCode::Esc));
    assert!(!app.listening());
    assert_eq!(app.composer().unwrap().text, "Encore");
    // Nothing heard: said, and the field is left as it is.
    app.input(alt('d'));
    app.input(alt('d'));
    app.handle(Msg::Heard(Heard::Text(3, String::new())));
    assert_eq!(app.composer().unwrap().text, "Encore");
    assert_eq!(
        line(&app).as_deref(),
        Some(alpaa_engine::dictation::said::dictation_heard_nothing())
    );
    // Listening goes on in another conversation, said there too; its words go where the user
    // is when asked for.
    app.input(alt('d'));
    app.current = Some("b".into());
    assert_eq!(app.dictation_line().map(|(on, _)| on), Some(true));
    app.input(key(KeyCode::Enter));
    app.handle(Msg::Heard(Heard::Text(4, "ailleurs".into())));
    assert_eq!(app.composer().unwrap().text, "ailleurs");
    app.current = Some("a".into());
    assert_eq!(app.composer().unwrap().text, "Encore");
    // A dictation that fails says why, in its conversation.
    app.input(alt('d'));
    app.handle(Msg::Heard(Heard::Failed(5, Failure::NoMicrophone)));
    assert!(!app.listening());
    assert_eq!(
        line(&app).as_deref(),
        Some(alpaa_engine::dictation::said::dictation_no_mic())
    );
}

fn texts_writing() -> &'static str {
    alpaa_engine::dictation::said::dictation_writing()
}

#[test]
fn with_no_model_here_the_line_offers_one_and_the_same_key_fetches_it() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = dictating(false, dir.path());
    app.input(alt('d'));
    assert!(!app.listening());
    let offer = line(&app).unwrap();
    assert!(offer.contains(&model().name), "{offer}");
    assert!(offer.contains("Alt+D"), "{offer}");
    // Escape drops the offer.
    app.input(key(KeyCode::Esc));
    assert_eq!(line(&app), None);
    // Alt+D twice: offered, then fetched; its progress is said.
    app.input(alt('d'));
    app.input(alt('d'));
    assert!(
        line(&app).is_some_and(|l| l.contains('0')),
        "{:?}",
        line(&app)
    );
    app.handle(Msg::Heard(Heard::Model {
        id: model().id.clone(),
        state: alpaa_engine::dictation::ModelState::Fetching {
            got: model().size / 2,
            of: model().size,
        },
    }));
    assert!(line(&app).unwrap().contains("50"), "{:?}", line(&app));
}
