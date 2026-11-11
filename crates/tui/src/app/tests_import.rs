//! "Import conversations" in the terminal: the list asked when the dialog opens and as it is
//! read, Space ticks, Enter imports what is ticked (else the cursor's row), the trash's row left
//! out; once imported, one conversation opens and Ctrl+Z puts it in the trash.

use alpaa_engine::import::{Found, Imported, Listing, Origin, State};
use crossterm::event::KeyCode;

use super::overlay::{Action, Overlay};
use super::tests::{app, ctrl, key, meta, type_text};
use crate::port::Msg;

fn row(key: &str, title: &str, when: i64, state: State) -> Found {
    Found {
        origin: Origin::ClaudeCode,
        key: key.into(),
        path: format!("{key}.jsonl").into(),
        title: Some(title.into()),
        folder: Some("D:\\work\\garden".into()),
        last: Some(when),
        when,
        messages: None,
        state,
        read: true,
    }
}

fn listing() -> Listing {
    Listing {
        rows: vec![
            row("cc:a", "Garden plans", 30, State::New),
            row("cc:b", "Old build fix", 20, State::Trashed),
            row("cc:c", "RAM check", 10, State::Imported("conv-c".into())),
        ],
        scanned: true,
        done: true,
        ..Listing::default()
    }
}

#[test]
fn picked_conversations_are_imported_and_the_one_made_opens_with_an_undo() {
    let mut app = app();
    app.run(Action::Import);
    assert!(app.port.took("import_list"), "the sources looked at again");
    app.handle(Msg::Listing(Box::new(listing())));

    // The trash's row takes no tick; Space ticks the others, Enter imports what is ticked.
    app.handle(Msg::Term(key(KeyCode::Down)));
    app.handle(Msg::Term(key(KeyCode::Char(' '))));
    app.handle(Msg::Term(key(KeyCode::Down)));
    app.handle(Msg::Term(key(KeyCode::Char(' '))));
    app.handle(Msg::Term(key(KeyCode::Up)));
    app.handle(Msg::Term(key(KeyCode::Up)));
    app.handle(Msg::Term(key(KeyCode::Char(' '))));
    app.handle(Msg::Term(key(KeyCode::Enter)));
    assert!(
        app.port.took("import_chosen cc:a,cc:c"),
        "{:?}",
        app.port.calls
    );
    // Asked once: Enter again while it runs does nothing more.
    app.handle(Msg::Term(key(KeyCode::Enter)));
    assert_eq!(app.port.count("import_chosen"), 1);

    // Another interface's import, ended first, is not this one's.
    let mut other = listing();
    other.imported = Some(Imported {
        n: 1,
        keys: vec!["cc:a".into()],
        ids: vec!["conv-a".into()],
        created: vec!["conv-a".into()],
        messages: 3,
        problem: None,
    });
    app.handle(Msg::Listing(Box::new(other)));
    assert!(app.overlay.is_some(), "the dialog waits for its own");

    let mut done = listing();
    done.imported = Some(Imported {
        n: 2,
        keys: vec!["cc:a".into(), "cc:c".into()],
        ids: vec!["conv-a".into(), "conv-c".into()],
        created: vec!["conv-a".into()],
        messages: 3,
        problem: None,
    });
    app.list.push(meta("conv-a", "Garden plans", 30));
    app.list.push(meta("conv-c", "RAM check", 10));
    app.handle(Msg::Listing(Box::new(done)));
    assert!(app.overlay.is_none(), "the dialog closes");
    assert!(app.port.took("import_list_stop"));
    assert_eq!(app.current.as_deref(), Some("conv-a"), "the first opens");
    assert!(app.list_shown, "the others show in the list");

    app.handle(Msg::Term(ctrl('z')));
    assert!(app.port.took("trash conv-a"), "{:?}", app.port.calls);
}

#[test]
fn the_filter_finds_by_name_or_project_and_enter_imports_the_cursors_row() {
    let mut app = app();
    app.run(Action::Import);
    app.handle(Msg::Listing(Box::new(listing())));
    type_text(&mut app, "ram");
    let Some(Overlay::Import(p)) = &app.overlay else {
        panic!("the dialog shows");
    };
    assert_eq!(p.shown, [2]);
    for _ in 0..3 {
        app.handle(Msg::Term(key(KeyCode::Backspace)));
    }
    type_text(&mut app, "garden");
    let Some(Overlay::Import(p)) = &app.overlay else {
        panic!("the dialog shows");
    };
    assert_eq!(p.shown.len(), 3, "every row's project is the garden");
    app.handle(Msg::Term(key(KeyCode::Enter)));
    assert!(app.port.took("import_chosen cc:a"));
    app.handle(Msg::Term(key(KeyCode::Esc)));
    assert!(app.overlay.is_none());
}

/// The terminal has no file picker: a path typed in the filter adds that export with Enter, and
/// the filter empties for its chats.
#[test]
fn an_export_is_added_by_its_path_typed() {
    let dir = tempfile::tempdir().unwrap();
    // A space in its name: typed as a space, not a tick.
    let file = dir.path().join("my export.zip");
    std::fs::write(&file, b"PK").unwrap();
    let mut app = app();
    app.run(Action::Import);
    app.handle(Msg::Listing(Box::new(listing())));
    type_text(&mut app, &file.display().to_string());
    app.handle(Msg::Term(key(KeyCode::Enter)));
    assert!(
        app.port
            .took(&format!("import_list_file {}", file.display())),
        "{:?}",
        app.port.calls
    );
    assert_eq!(app.port.count("import_chosen"), 0, "nothing imported");
    let Some(Overlay::Import(p)) = &app.overlay else {
        panic!("the dialog stays");
    };
    assert!(p.filter.text.is_empty());
}

/// The list grows as it is read: the cursor stays on its row; and a path pasted (or a file
/// dropped) goes to the filter, never to the composer behind.
#[test]
fn the_cursor_keeps_its_row_and_a_paste_goes_to_the_filter() {
    let mut app = app();
    app.run(Action::Import);
    app.handle(Msg::Listing(Box::new(listing())));
    app.handle(Msg::Term(key(KeyCode::Down)));
    app.handle(Msg::Term(key(KeyCode::Down)));
    let mut more = listing();
    more.rows
        .insert(0, row("codex:z", "Newest", 40, State::New));
    app.handle(Msg::Listing(Box::new(more)));
    app.handle(Msg::Term(key(KeyCode::Enter)));
    assert!(app.port.took("import_chosen cc:c"), "{:?}", app.port.calls);

    let mut app = super::tests::app();
    app.run(Action::Import);
    app.handle(Msg::Listing(Box::new(listing())));
    app.input(crossterm::event::Event::Paste(
        "C:/exports/chat.zip\n".into(),
    ));
    let Some(Overlay::Import(p)) = &app.overlay else {
        panic!("the dialog stays");
    };
    assert_eq!(p.filter.text, "C:/exports/chat.zip ");
    assert_eq!(p.typed_name(), Some("chat.zip"));
}
