use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::{Value, json};
use tungstenite::Message;

use super::*;
use crate::clip::Clip;

/// A fake editor extension on a local port: it takes one client showing `token`, answers MCP's
/// `initialize`, then `getLatestSelection` with `latest`; a client without the token is closed,
/// as the extension does. Answers the port.
// The handshake's callback has the signature tungstenite asks for, its error a whole response.
#[allow(clippy::result_large_err)]
fn fake_ide(token: &'static str, latest: Value) -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        let (stream, _) = listener.accept().unwrap();
        let mut shown = false;
        let mut ws = tungstenite::accept_hdr(
            stream,
            |req: &tungstenite::handshake::server::Request,
             resp: tungstenite::handshake::server::Response| {
                shown = req
                    .headers()
                    .get("x-claude-code-ide-authorization")
                    .is_some_and(|v| v == token);
                Ok(resp)
            },
        )
        .unwrap();
        if !shown {
            let _ = ws.close(None);
            let _ = ws.flush();
            return;
        }
        // `{"push": selection}`: an extension whose tool fails, which says the selection on its own.
        let push = latest.get("push").cloned();
        while let Ok(msg) = ws.read() {
            let Message::Text(text) = msg else { continue };
            let v: Value = serde_json::from_str(&text).unwrap();
            let id = v["id"].clone();
            let answer = match v["method"].as_str() {
                Some("initialize") => json!({"jsonrpc": "2.0", "id": id, "result": {
                    "protocolVersion": "2025-06-18", "capabilities": {"tools": {}},
                    "serverInfo": {"name": "fake", "version": "1"}}}),
                Some("tools/call") if push.is_some() => {
                    json!({"jsonrpc": "2.0", "id": id, "result": {"isError": true, "content": [
                        {"type": "text", "text": "MCP error -32602: Tool getLatestSelection not found"}]}})
                }
                Some("tools/call") if v["params"]["name"] == "getLatestSelection" => {
                    json!({"jsonrpc": "2.0", "id": id, "result": {"content": [
                        {"type": "text", "text": latest.to_string()}]}})
                }
                _ => continue,
            };
            ws.send(Message::text(answer.to_string())).unwrap();
            if let Some(p) = push.as_ref().filter(|_| v["method"] == "tools/call") {
                let said = json!({"jsonrpc": "2.0", "method": "selection_changed", "params": p});
                ws.send(Message::text(said.to_string())).unwrap();
            }
        }
    });
    port
}

pub(super) fn lock_in(dir: &Path, port: u16, token: &str, folders: &[&str]) {
    let file = json!({"pid": 1, "workspaceFolders": folders, "ideName": "Visual Studio Code",
        "transport": "ws", "runningInWindows": cfg!(windows), "authToken": token});
    std::fs::write(dir.join(format!("{port}.lock")), file.to_string()).unwrap();
}

#[test]
fn the_lock_files_of_editors_served_over_a_websocket_are_read() {
    let dir = tempfile::tempdir().unwrap();
    lock_in(dir.path(), 41234, "t", &["/proj"]);
    std::fs::write(
        dir.path().join("41235.lock"),
        json!({"transport": "sse", "authToken": "x"}).to_string(),
    )
    .unwrap();
    std::fs::write(dir.path().join("41236.lock"), "not json").unwrap();
    std::fs::write(dir.path().join("notes.txt"), "{}").unwrap();
    let locks = ide::locks(dir.path());
    assert_eq!(locks.len(), 1);
    assert_eq!(locks[0].port, 41234);
    assert_eq!(locks[0].token.as_deref(), Some("t"));
    assert_eq!(locks[0].roots, vec![PathBuf::from("/proj")]);
    assert_eq!(locks[0].editor, "Visual Studio Code");
}

#[test]
fn an_editor_says_its_latest_selection_to_its_token_only() {
    let latest = json!({"text": "fn main() {}\n", "filePath": "/proj/src/main.rs",
        "fileUrl": "file:///proj/src/main.rs",
        "selection": {"start": {"line": 11, "character": 0},
                      "end": {"line": 13, "character": 0}, "isEmpty": false}});
    let lock = |port, token: &str| ide::Lock {
        port,
        token: Some(token.into()),
        roots: vec![],
        editor: "Cursor".into(),
        at: std::time::SystemTime::UNIX_EPOCH,
    };
    let port = fake_ide("secret", latest.clone());
    let read = ide::read(&lock(port, "secret"), Duration::from_secs(2)).unwrap();
    assert_eq!(
        read,
        Some(Selection {
            file: PathBuf::from("/proj/src/main.rs"),
            ranges: vec![Range {
                first: 12,
                last: 13,
                text: "fn main() {}\n".into()
            }],
        })
    );
    let port = fake_ide("secret", latest.clone());
    assert!(ide::read(&lock(port, "guess"), Duration::from_secs(2)).is_err());
    // A tool that fails: what the extension says on its own is taken.
    let port = fake_ide("secret", json!({"push": latest}));
    let read = ide::read(&lock(port, "secret"), Duration::from_secs(2)).unwrap();
    assert_eq!(read.map(|s| s.ranges.len()), Some(1));
}

#[test]
fn what_an_extension_says_is_open() {
    let said = ide::selection;
    // Lines from 0; a selection that stops at the start of a line ends on the one before.
    let s = said(json!({"text": "a\nb", "filePath": "/f.rs", "selection": {
        "start": {"line": 2, "character": 4}, "end": {"line": 5, "character": 0},
        "isEmpty": false}}))
    .unwrap();
    assert_eq!((s.ranges[0].first, s.ranges[0].last), (3, 5));
    // A caret: the file is open, nothing selected.
    let s = said(json!({"text": "", "filePath": "/f.rs", "selection": {
        "start": {"line": 2, "character": 4}, "end": {"line": 2, "character": 4},
        "isEmpty": true}}))
    .unwrap();
    assert!(s.ranges.is_empty());
    // Nothing open, or nothing shared by the user's settings.
    assert_eq!(
        said(json!({"success": false, "message": "No selection available"})),
        None
    );
    assert_eq!(
        said(json!({"text": "", "filePath": "", "fileUrl": ""})),
        None
    );
}

/// A database shaped as Zed's, the columns a1pa reads, in WAL mode: its journal stays while the
/// connection answered lives, as while Zed runs.
pub(super) fn zed_db(dir: &Path) -> (PathBuf, rusqlite::Connection) {
    let path = dir.join("db.sqlite");
    let conn = rusqlite::Connection::open(&path).unwrap();
    conn.execute_batch(
        "PRAGMA journal_mode=WAL;
         CREATE TABLE workspaces(workspace_id INTEGER PRIMARY KEY, paths TEXT,
             timestamp TEXT DEFAULT CURRENT_TIMESTAMP NOT NULL, session_id TEXT DEFAULT NULL);
         CREATE TABLE panes(pane_id INTEGER PRIMARY KEY, workspace_id INTEGER NOT NULL,
             active INTEGER NOT NULL);
         CREATE TABLE items(item_id INTEGER NOT NULL, workspace_id INTEGER NOT NULL,
             pane_id INTEGER NOT NULL, kind TEXT NOT NULL, position INTEGER NOT NULL,
             active INTEGER NOT NULL, PRIMARY KEY(item_id, workspace_id));
         CREATE TABLE editors(item_id INTEGER NOT NULL, workspace_id INTEGER NOT NULL,
             path BLOB, contents TEXT, buffer_path TEXT, PRIMARY KEY(item_id, workspace_id));
         CREATE TABLE editor_selections(item_id INTEGER PRIMARY KEY, editor_id INTEGER NOT NULL,
             workspace_id INTEGER NOT NULL, start INTEGER NOT NULL, end INTEGER NOT NULL);",
    )
    .unwrap();
    (path, conn)
}

#[test]
fn zed_says_what_the_window_of_the_conversations_folder_shows() {
    let dir = tempfile::tempdir().unwrap();
    let project = dir.path().join("proj");
    std::fs::create_dir_all(project.join("src")).unwrap();
    let file = project.join("src").join("lib.rs");
    // Saved with Windows line ends: Zed's offsets count its own `\n` text.
    std::fs::write(&file, "\u{feff}// x\r\nfn c() {}\r\n").unwrap();
    let (db, conn) = zed_db(dir.path());
    // The latest window shows another folder; the older one shows the conversation's, with an
    // unsaved text kept (offsets are bytes: "é" takes two); a window closed (no session) is
    // left out.
    let text = "// é\nfn a() {}\nfn b() {}\n";
    conn.execute_batch(&format!(
        "INSERT INTO workspaces VALUES (1, '{}', '2026-11-09 08:00:00', 's');
         INSERT INTO workspaces VALUES (2, '/elsewhere', '2026-11-09 09:00:00', 's');
         INSERT INTO workspaces VALUES (3, '/closed', '2026-11-09 10:00:00', NULL);
         INSERT INTO panes VALUES (10, 1, 1); INSERT INTO panes VALUES (20, 2, 1);
         INSERT INTO panes VALUES (30, 3, 1);
         INSERT INTO items VALUES (100, 1, 10, 'Editor', 0, 1);
         INSERT INTO items VALUES (200, 2, 20, 'Terminal', 0, 1);
         INSERT INTO items VALUES (300, 3, 30, 'Editor', 0, 1);
         INSERT INTO editors VALUES (100, 1, NULL, '{text}', '{}');
         INSERT INTO editors VALUES (300, 3, NULL, NULL, '/closed/a.rs');
         INSERT INTO editor_selections VALUES (1, 100, 1, 6, 16);
         INSERT INTO editor_selections VALUES (2, 100, 1, 3, 3);",
        project.display(),
        file.display()
    ))
    .unwrap();
    let folders = std::slice::from_ref(&project);
    let window = zed::window(&db, folders).unwrap();
    assert_eq!(window.roots, vec![project.clone()]);
    let selection = zed::selection(&db, &window).unwrap().unwrap();
    assert_eq!(selection.file, file);
    assert_eq!(
        selection.ranges,
        vec![Range {
            first: 2,
            last: 2,
            text: "fn a() {}\n".into()
        }]
    );
    // Saved since (no text kept): the file on disk, as Zed holds it.
    conn.execute_batch(
        "UPDATE editors SET contents = NULL WHERE item_id = 100;
         UPDATE editor_selections SET start = 5, end = 14 WHERE item_id = 1;",
    )
    .unwrap();
    let selection = zed::selection(&db, &window).unwrap().unwrap();
    assert_eq!(selection.ranges[0].text, "fn c() {}");
    assert_eq!(selection.ranges[0].first, 2);
    // A conversation without a folder reads the open window written last: a terminal, no file.
    let window = zed::window(&db, &[]).unwrap();
    assert!(zed::selection(&db, &window).unwrap().is_none());
    // Zed closed: its journal gone, nothing is read.
    drop(conn);
    assert!(zed::window(&db, folders).is_none());
}

#[test]
fn byte_offsets_become_pieces_and_lines() {
    assert_eq!(zed::as_zed_holds("\u{feff}a\r\nb\r\n".into()), "a\nb\n");
    let text = "ab\nçd\nef";
    // Inside "ç" (bytes 3 and 4) the offset steps back to the character's start; past the end,
    // to the end; a caret is left out.
    let pieces = zed::cut(text, &[(4, 99), (1, 1), (0, 3)]);
    assert_eq!(pieces.len(), 2);
    assert_eq!((pieces[0].first, pieces[0].last), (2, 3));
    assert_eq!(pieces[0].text, "çd\nef");
    assert_eq!(
        (pieces[1].first, pieces[1].last, pieces[1].text.as_str()),
        (1, 1, "ab\n")
    );
}

#[test]
fn a_gesture_joins_the_selection_under_where_it_was_taken_from() {
    let dir = tempfile::tempdir().unwrap();
    let locks = dir.path().join("ide");
    std::fs::create_dir_all(&locks).unwrap();
    let project = dir.path().join("proj");
    let file = project.join("src").join("main.rs");
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(&file, "fn main() {}\n").unwrap();
    let selected = |text: &str| {
        json!({"text": text, "filePath": file, "selection": {
            "start": {"line": 0, "character": 0}, "end": {"line": 0, "character": 12},
            "isEmpty": text.is_empty()}})
    };
    let folders = std::slice::from_ref(&project);

    // A selection: a text file named from the conversation's folder.
    let port = fake_ide("t", selected("fn main() {}"));
    lock_in(&locks, port, "t", &[project.to_str().unwrap()]);
    let clips = pick_in(folders, None, std::slice::from_ref(&locks), None, &|_| {
        false
    })
    .unwrap();
    assert_eq!(
        clips,
        vec![Clip::Excerpt {
            name: "src/main.rs:1".into(),
            text: "fn main() {}".into()
        }]
    );

    // Nothing selected: the file itself.
    std::fs::remove_file(locks.join(format!("{port}.lock"))).unwrap();
    let port = fake_ide("t", selected(""));
    lock_in(&locks, port, "t", &[project.to_str().unwrap()]);
    let clips = pick_in(folders, None, std::slice::from_ref(&locks), None, &|_| {
        false
    })
    .unwrap();
    assert_eq!(clips, vec![Clip::Files(vec![file.clone()])]);

    // Nothing shared, then no editor at all.
    std::fs::remove_file(locks.join(format!("{port}.lock"))).unwrap();
    let port = fake_ide("t", json!({"success": false}));
    lock_in(&locks, port, "t", &[]);
    assert_eq!(
        pick_in(folders, None, std::slice::from_ref(&locks), None, &|_| {
            false
        }),
        Err(Miss::NothingOpen {
            editor: "Visual Studio Code".into()
        })
    );
    std::fs::remove_file(locks.join(format!("{port}.lock"))).unwrap();
    assert_eq!(
        pick_in(folders, None, std::slice::from_ref(&locks), None, &|_| {
            false
        }),
        Err(Miss::NoEditor)
    );
}

#[test]
fn a_file_is_named_from_the_deepest_folder_that_holds_it() {
    let at = |s: &str| PathBuf::from(s);
    let file = at("/w/proj/crates/app/src/main.rs");
    assert_eq!(
        place(&file, &[at("/w/proj"), at("/w/proj/crates/app")], &[]),
        "src/main.rs"
    );
    // Outside the conversation's folders: from the editor's; else its name alone.
    assert_eq!(
        place(&file, &[at("/other")], &[at("/w")]),
        "proj/crates/app/src/main.rs"
    );
    assert_eq!(place(&file, &[], &[]), "main.rs");
    // The deeper the folders meet, the higher an editor ranks.
    assert!(
        score(&[at("/w/proj")], &[at("/w/proj/crates")]) > score(&[at("/w")], &[at("/w/proj")])
    );
    assert_eq!(score(&[at("/w/a")], &[at("/w/b")]), 0);
}

#[cfg(windows)]
#[test]
fn on_windows_folders_meet_whatever_their_case() {
    let file = PathBuf::from(r"D:\Proj\src\main.rs");
    assert_eq!(
        place(&file, &[PathBuf::from(r"d:\proj")], &[]),
        "src/main.rs"
    );
}
