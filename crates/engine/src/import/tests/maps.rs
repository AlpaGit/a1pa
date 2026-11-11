//! Each source's lines and chats, into messages and what is known of their conversation.

use alpaa_core::Kind;
use serde_json::json;

use super::super::logs::LineMap;
use super::super::map::Msg;
use super::super::{Origin, Problem, claude_code, codex, export};
use super::{cc_lines, chatgpt_chat, claude_chat, codex_lines, zip};

fn feed(map: &mut dyn LineMap, text: &str) -> Vec<Msg> {
    let mut out = Vec::new();
    for l in text.split_inclusive('\n') {
        map.line(l.as_bytes(), &mut out);
    }
    out
}

fn kinds(msgs: &[Msg]) -> Vec<(Kind, &str)> {
    msgs.iter().map(|m| (m.kind, m.text.as_str())).collect()
}

#[test]
fn claude_code_keeps_the_users_words_and_claudes_replies() {
    let mut map = claude_code::ClaudeCode::new(false, 0);
    let msgs = feed(&mut map, &cc_lines());
    assert_eq!(
        kinds(&msgs),
        vec![
            (Kind::User, "Fix the build, please."),
            (Kind::Ai, "I will run the tests."),
            (Kind::User, "Here is the screen:\n[image]"),
            (Kind::User, "also the docs"),
        ]
    );
    assert_eq!(msgs[0].date, 1_790_848_801_000);
    let about = map.about();
    assert_eq!(about.title(), "My build");
    assert_eq!(about.cwd.as_deref(), Some("D:\\work"));
    assert_eq!(about.first, Some(1_790_848_801_000));

    // With the tool steps: the call as `tool`, its output as `echo`.
    let mut map = claude_code::ClaudeCode::new(true, 0);
    let msgs = feed(&mut map, &cc_lines());
    let k = kinds(&msgs);
    assert_eq!(k[2], (Kind::Tool, r#"Bash {"command":"cargo test"}"#));
    assert_eq!(k[3], (Kind::Echo, "test result: ok"));
    assert_eq!(k.len(), 6);
}

#[test]
fn codex_keeps_the_users_words_and_its_replies() {
    let mut map = codex::Codex::new(false, 0, Some("RAM check"));
    let msgs = feed(&mut map, &codex_lines(false));
    assert_eq!(
        kinds(&msgs),
        vec![
            (Kind::User, "Where is my RAM going?"),
            (Kind::Ai, "Let me look."),
            (Kind::Ai, "Node uses 22 GB."),
        ]
    );
    assert_eq!(map.about().title(), "RAM check");
    assert_eq!(map.about().cwd.as_deref(), Some("C:\\Users\\me"));

    let mut map = codex::Codex::new(true, 0, None);
    let msgs = feed(&mut map, &codex_lines(false));
    assert_eq!(kinds(&msgs)[2], (Kind::Tool, "shell {\"cmd\":\"ps\"}"));
    assert_eq!(kinds(&msgs)[3], (Kind::Echo, "node 22 GB"));
    assert_eq!(map.about().title(), "Where is my RAM going?");

    // A subagent's session is not the user's: nothing of it.
    let mut map = codex::Codex::new(true, 0, None);
    assert!(feed(&mut map, &codex_lines(true)).is_empty());
    assert!(map.about().foreign);
}

#[test]
fn chatgpt_follows_the_thread_shown() {
    let chat = export::chat(&chatgpt_chat(), false).expect("a ChatGPT chat");
    assert_eq!(chat.origin, Origin::ChatGpt);
    assert_eq!(chat.id, "c-1");
    assert_eq!(
        kinds(&chat.msgs),
        vec![
            (Kind::User, "Plan a day in Lyon"),
            (Kind::Ai, "Morning: Fourvière. \n[image]"),
        ]
    );
    assert_eq!(chat.msgs[0].date, 1_700_000_001_000);
    assert_eq!(chat.about.title(), "Trip to Lyon");
    let chat = export::chat(&chatgpt_chat(), true).expect("a ChatGPT chat");
    assert_eq!(
        kinds(&chat.msgs)[1..3],
        [
            (Kind::Tool, "browser search('Lyon')"),
            (Kind::Echo, "Lyon: museums, food")
        ]
    );
}

#[test]
fn claude_keeps_files_names_never_thinking() {
    let chat = export::chat(&claude_chat(), false).expect("a Claude chat");
    assert_eq!(chat.origin, Origin::Claude);
    assert_eq!(
        kinds(&chat.msgs),
        vec![
            (Kind::User, "Read this\n[file cv.pdf]"),
            (Kind::Ai, "It reads well."),
        ]
    );
    let chat = export::chat(&claude_chat(), true).expect("a Claude chat");
    assert_eq!(chat.msgs.len(), 4);
    assert_eq!(chat.msgs[2].kind, Kind::Tool);
    assert!(export::chat(&json!({ "hello": 1 }), false).is_none());
}

#[test]
fn exports_stream_from_a_zip_or_their_file() {
    let tmp = tempfile::tempdir().unwrap();
    let list = serde_json::to_vec(&json!([chatgpt_chat(), claude_chat()])).unwrap();
    let mut seen = Vec::new();
    let mut each = |c: export::Chat| -> Result<bool, Problem> {
        seen.push((c.origin, c.msgs.len()));
        Ok(true)
    };

    let file = tmp.path().join("conversations.json");
    std::fs::write(&file, &list).unwrap();
    assert_eq!(export::read(&file, false, &mut each), Ok(2));

    let z = tmp.path().join("export.zip");
    zip(
        &z,
        &[("chat.html", b"<html/>"), ("conversations.json", &list)],
    );
    assert_eq!(export::read(&z, false, &mut each), Ok(2));
    assert_eq!(seen, [(Origin::ChatGpt, 2), (Origin::Claude, 2)].repeat(2));

    // Neither a list of chats, nor a zip holding one.
    let other = tmp.path().join("notes.json");
    std::fs::write(&other, br#"{"notes": []}"#).unwrap();
    assert_eq!(
        export::read(&other, false, &mut |_| Ok(true)),
        Err(Problem::NotExport)
    );
    // Stopped after the first chat: not an error.
    assert_eq!(export::read(&file, false, &mut |_| Ok(false)), Ok(1));
    let odd = tmp.path().join("odd.json");
    std::fs::write(&odd, br#"[{"x": 1}]"#).unwrap();
    assert_eq!(
        export::read(&odd, false, &mut |_| Ok(true)),
        Err(Problem::NotExport)
    );
    let empty_zip = tmp.path().join("photos.zip");
    zip(&empty_zip, &[("a.txt", b"hi")]);
    assert_eq!(
        export::read(&empty_zip, false, &mut |_| Ok(true)),
        Err(Problem::NotExport)
    );
}
