//! Imports through the engine: conversations made at their dates, once, then only what is new;
//! steps cut short; undo; resume; search.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use alpaa_core::{Kind, Part};
use alpaa_memory::prompt::Features;
use alpaa_memory::store::{MsgRecord, Store};
use serde_json::json;

use super::super::map::Msg;
use super::super::{ImportView, Origin, Problem, What};
use super::{
    ROLLOUT, SESSION, cc_lines, cc_user, chatgpt_chat, claude_chat, codex_lines, line, zip,
};
use crate::config::Paths;
use crate::conversations::Meta;
use crate::{Engine, Options};

pub(super) fn start(root: &Path) -> Engine {
    let paths = Paths::in_dir(&root.join("app"));
    // Before the engine starts: an import it resumes reads this home, never the machine's.
    super::super::tests_home(&paths.data, Some(root.join("home")));
    let (engine, _rx) = Engine::start_on(
        tokio::runtime::Handle::current(),
        Options {
            paths,
            factory: Arc::new(|_, _| None),
            pricer: Arc::new(|_, _| 0),
            features: Features::default(),
        },
    );
    engine
}

pub(super) fn cc_file(root: &Path) -> PathBuf {
    root.join("home")
        .join(".claude")
        .join("projects")
        .join("D--work")
        .join(format!("{SESSION}.jsonl"))
}

pub(super) fn write_file(path: &Path, text: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

pub(super) fn append(path: &Path, text: &str) {
    let mut f = std::fs::OpenOptions::new().append(true).open(path).unwrap();
    f.write_all(text.as_bytes()).unwrap();
}

/// The view once the import running and what waits are done, as the engine tells it. Its last
/// word comes once it has looked at the sources again: the view read directly says "done" a
/// moment before that, with the sources as they were before the import.
async fn imported(engine: &Engine) -> ImportView {
    let mut told = engine.import_watch();
    let done = |v: &ImportView| {
        v.running.is_none() && v.queued.is_empty() && v.last.is_some() && v.scanned
    };
    tokio::time::timeout(Duration::from_secs(20), told.wait_for(done))
        .await
        .expect("the import ends")
        .expect("the engine runs")
        .clone()
}

/// Imports `what`, and answers the view once it is done (its outcome may be the same as the
/// last one's: what changes is seen through the engine's updates).
pub(super) async fn run(engine: &Engine, what: What) -> ImportView {
    let mut told = engine.import_watch();
    told.borrow_and_update();
    engine.import(what);
    // Asked: the view changes (queued or running) before it can be done again.
    tokio::time::timeout(Duration::from_secs(20), told.changed())
        .await
        .expect("the import was asked")
        .expect("the engine runs");
    imported(engine).await
}

pub(super) fn meta_of(engine: &Engine, key: &str) -> Meta {
    engine
        .conversations()
        .into_iter()
        .find(|m| m.src.as_ref().is_some_and(|s| s.key == key))
        .unwrap_or_else(|| panic!("no conversation from {key}"))
}

/// A conversation's folder, opened on disk (the search may read it a moment: waited for).
fn open(dir: &Path) -> (Store, Option<alpaa_memory::store::Saved>) {
    let start = Instant::now();
    loop {
        match Store::open(dir) {
            Ok((s, saved, _)) => return (s, saved),
            Err(e) => {
                assert!(start.elapsed() < Duration::from_secs(20), "{e}");
                std::thread::sleep(Duration::from_millis(20));
            }
        }
    }
}

/// A conversation's journal, read on disk (it is not open in the engine).
pub(super) fn journal(root: &Path, id: &str) -> Vec<MsgRecord> {
    let dir = root.join("app").join("data").join("conversations").join(id);
    let (store, _) = open(&dir);
    (0..store.logged())
        .map(|i| store.message(i).unwrap().unwrap())
        .collect()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_claude_code_session_imports_once_then_only_what_is_new() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let file = cc_file(root);
    // The last line is still being written: it waits for the next import.
    write_file(
        &file,
        &format!(
            "{}{}",
            cc_lines(),
            r#"{"type":"user","timestamp":"2026-10-01T11:00:00Z","message":{"content":"half"#
        ),
    );
    let engine = start(root);
    engine.import_scan();
    let v = imported_or_scanned(&engine).await;
    let cc = v
        .sources
        .iter()
        .find(|s| s.origin == Origin::ClaudeCode)
        .expect("found");
    assert_eq!((cc.found, cc.done), (1, 0));

    let v = run(&engine, What::Local(Origin::ClaudeCode)).await;
    let last = v.last.expect("an outcome");
    assert_eq!(last.created.len(), 1);
    assert_eq!(last.problem, None);
    let key = format!("cc:{SESSION}");
    let meta = meta_of(&engine, &key);
    assert_eq!(meta.title, "My build");
    assert_eq!(meta.created, 1_790_848_801_000, "the session's own date");
    assert_eq!(meta.updated, 1_790_848_810_000);
    let recs = journal(root, &meta.id);
    let got: Vec<(Kind, &str)> = recs.iter().map(|r| (r.kind, r.text.as_str())).collect();
    assert_eq!(got[0].0, Kind::Note);
    assert!(
        got[0]
            .1
            .starts_with("Claude Code session in D:\\work, from 2026-10-01")
    );
    assert_eq!(
        got[1..],
        [
            (Kind::User, "Fix the build, please."),
            (Kind::Ai, "I will run the tests."),
            (Kind::User, "Here is the screen:\n[image]"),
            (Kind::User, "also the docs"),
        ]
    );
    assert!(recs.iter().all(|r| r.imported && !r.more));
    let src = meta.src.clone().expect("its source");
    assert_eq!(src.end, 5);
    assert!(
        src.at < std::fs::metadata(&file).unwrap().len(),
        "the half line waits"
    );

    // Nothing new: nothing logged, nothing made.
    let v = run(&engine, What::Local(Origin::ClaudeCode)).await;
    let last = v.last.expect("an outcome");
    assert!(last.created.is_empty());
    assert_eq!(last.messages, 0);

    // The half line ends, and a long reply comes: only they are logged, the reply in pages.
    let cap = alpaa_memory::text::CAP;
    let long = format!("{}\n{}", "x".repeat(cap - 1), "y".repeat(50));
    append(&file, "\"}}\n");
    append(
        &file,
        &line(
            json!({ "type": "assistant", "timestamp": "2026-10-02T09:00:00Z",
            "message": { "content": [{ "type": "text", "text": long }] } }),
        ),
    );
    let v = run(&engine, What::Local(Origin::ClaudeCode)).await;
    let last = v.last.expect("an outcome");
    assert_eq!((last.created.len(), last.updated, last.messages), (0, 1, 3));
    let meta = meta_of(&engine, &key);
    assert_eq!(meta.updated, 1_790_931_600_000);
    let recs = journal(root, &meta.id);
    assert_eq!(recs.len(), 8);
    assert_eq!((recs[5].kind, recs[5].text.as_str()), (Kind::User, "half"));
    assert!(recs[6].more && !recs[7].more);
    assert_eq!(format!("{}{}", recs[6].text, recs[7].text), long);
    assert_eq!(recs.iter().filter(|r| r.kind == Kind::Note).count(), 1);

    let v = engine.import_view();
    let cc = v
        .sources
        .iter()
        .find(|s| s.origin == Origin::ClaudeCode)
        .expect("found");
    assert_eq!((cc.found, cc.done), (1, 1));
    engine.shutdown();
}

/// The view once the computer was looked at.
async fn imported_or_scanned(engine: &Engine) -> ImportView {
    let start = Instant::now();
    loop {
        let v = engine.import_view();
        if v.scanned {
            return v;
        }
        assert!(start.elapsed() < Duration::from_secs(20));
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_step_cut_short_is_never_logged_twice() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let file = cc_file(root);
    write_file(&file, &cc_user("first", "2026-10-01T10:00:00Z"));
    let engine = start(root);
    run(&engine, What::Local(Origin::ClaudeCode)).await;
    let key = format!("cc:{SESSION}");
    let meta = meta_of(&engine, &key);
    assert_eq!(journal(root, &meta.id).len(), 2);
    engine.shutdown();
    drop(engine);

    // The next lines' records reached the journal, but a crash kept them from the meta.
    append(&file, &cc_user("second", "2026-10-01T10:01:00Z"));
    append(&file, &cc_user("third", "2026-10-01T10:02:00Z"));
    {
        let dir = root
            .join("app")
            .join("data")
            .join("conversations")
            .join(&meta.id);
        let (mut store, _) = open(&dir);
        let second = Msg::new(Kind::User, "second".into(), 1).unwrap();
        store.append_messages(&second.records()).unwrap();
        store.close();
    }
    let engine = start(root);
    run(&engine, What::Local(Origin::ClaudeCode)).await;
    let recs = journal(root, &meta_of(&engine, &key).id);
    let texts: Vec<&str> = recs.iter().map(|r| r.text.as_str()).collect();
    assert_eq!(texts[1..], ["first", "second", "third"]);
    engine.shutdown();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_import_is_undone_into_the_trash_and_left_out_after() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    write_file(&cc_file(root), &cc_lines());
    let rollout = root
        .join("home")
        .join(".codex")
        .join("sessions")
        .join("2026")
        .join("10")
        .join("30")
        .join(format!("rollout-2026-10-30T00-05-05-{ROLLOUT}.jsonl"));
    write_file(&rollout, &codex_lines(false));
    let sub = rollout
        .with_file_name("rollout-2026-10-30T00-06-00-01a189e8-eba9-7f93-8ca1-000000000000.jsonl");
    write_file(&sub, &codex_lines(true));
    write_file(
        &root.join("home").join(".codex").join("session_index.jsonl"),
        &line(json!({ "id": ROLLOUT, "thread_name": "RAM check" })),
    );
    let engine = start(root);
    let v = run(&engine, What::Local(Origin::Codex)).await;
    let last = v.last.clone().expect("an outcome");
    assert_eq!(
        last.created.len(),
        1,
        "the subagent's session is not imported"
    );
    let codex = v
        .sources
        .iter()
        .find(|s| s.origin == Origin::Codex)
        .expect("found");
    assert_eq!(
        (codex.found, codex.done),
        (2, 2),
        "the empty one counts as looked at"
    );
    assert_eq!(
        meta_of(&engine, &format!("codex:{ROLLOUT}")).title,
        "RAM check"
    );

    let gone = engine.import_undo();
    assert_eq!(gone, last.created);
    assert_eq!(engine.import_view().last, None, "undone: no longer told");
    let meta = meta_of(&engine, &format!("codex:{ROLLOUT}"));
    assert!(meta.trashed.is_some());

    // Imported again: what the user put in the trash stays there, nothing made anew.
    let v = run(&engine, What::Local(Origin::Codex)).await;
    let last = v.last.expect("an outcome");
    assert_eq!((last.created.len(), last.updated, last.messages), (0, 0, 0));
    let meta = meta_of(&engine, &format!("codex:{ROLLOUT}"));
    assert!(meta.trashed.is_some());
    assert_eq!(journal(root, &meta.id).len(), 4);
    let codex = v.sources.iter().find(|s| s.origin == Origin::Codex);
    assert_eq!(codex.map(|s| s.pending()), Some(0));
    engine.shutdown();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn exports_import_each_chat_once_and_say_what_is_no_export() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let z = root.join("export.zip");
    let list = serde_json::to_vec(&json!([chatgpt_chat(), claude_chat()])).unwrap();
    zip(&z, &[("conversations.json", &list)]);
    let engine = start(root);
    let v = run(&engine, What::File(z.clone())).await;
    let last = v.last.expect("an outcome");
    assert_eq!((last.created.len(), last.messages), (2, 6));
    let gpt = meta_of(&engine, "chatgpt:c-1");
    assert_eq!(gpt.title, "Trip to Lyon");
    assert_eq!(gpt.created, 1_700_000_001_000);
    let recs = journal(root, &gpt.id);
    assert!(
        recs[0]
            .text
            .starts_with("ChatGPT chat \"Trip to Lyon\", from ")
    );
    assert_eq!(recs.len(), 3);

    let v = run(&engine, What::File(z.clone())).await;
    assert_eq!(v.last.expect("an outcome").messages, 0);

    // With tool steps now: what was imported is not imported again, tools or not.
    engine.set_import_tools(true);
    let v = run(&engine, What::File(z.clone())).await;
    assert_eq!(v.last.expect("an outcome").messages, 0);

    // The chat went on (an answer asked again, then a question): only what came since.
    let mut chat = chatgpt_chat();
    chat["mapping"]["a2"]["children"] = json!(["a3"]);
    chat["mapping"]["a3"] = json!({ "id": "a3", "parent": "a2", "children": ["u4"], "message": {
        "author": { "role": "assistant" }, "recipient": "all", "create_time": 1_700_000_010.0,
        "content": { "content_type": "text", "parts": ["Afternoon: the old town."] } } });
    chat["mapping"]["u4"] = json!({ "id": "u4", "parent": "a3", "children": [], "message": {
        "author": { "role": "user" }, "create_time": 1_700_000_011.0,
        "content": { "content_type": "text", "parts": ["And dinner?"] } } });
    chat["current_node"] = json!("u4");
    let list = serde_json::to_vec(&json!([chat, claude_chat()])).unwrap();
    zip(&z, &[("conversations.json", &list)]);
    let v = run(&engine, What::File(z)).await;
    let last = v.last.expect("an outcome");
    assert_eq!((last.created.len(), last.updated, last.messages), (0, 1, 2));
    let texts: Vec<String> = journal(root, &gpt.id).into_iter().map(|r| r.text).collect();
    assert_eq!(texts[3..], ["Afternoon: the old town.", "And dinner?"]);

    let bad = root.join("photo.png");
    std::fs::write(&bad, b"\x89PNG").unwrap();
    let v = run(&engine, What::File(bad)).await;
    assert_eq!(
        v.last.expect("an outcome").problem,
        Some(Problem::NotExport)
    );
    engine.shutdown();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_jsonl_memory_comes_whole_with_its_tree_and_views() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let dir = root
        .join("home")
        .join(".unii")
        .join("projects")
        .join("garden-0123456789ab")
        .join("users")
        .join("1");
    let msgs = [
        json!({ "kind": "user", "text": "hello", "i": 0, "size": 11, "date": "2026-10-19T20:54:16Z" }),
        json!({ "kind": "agentname", "text": "hi there", "i": 1, "size": 18, "date": "2026-10-19T20:54:17Z",
            "line": "agentname: greets" }),
        json!({ "kind": "tool", "text": "ls {}", "i": 2, "size": 11, "date": "2026-10-19T20:54:18Z", "more": true }),
        json!({ "kind": "tool", "text": " more", "i": 3, "size": 11, "date": "2026-10-19T20:54:18Z" }),
    ];
    write_file(
        &dir.join("main").join("2026-10-19.jsonl"),
        &msgs.iter().map(|m| line(m.clone())).collect::<String>(),
    );
    write_file(
        &dir.join("tree").join("2026-10-19.jsonl"),
        &[
            json!({ "l": 0, "i": 0, "text": "user: hello", "size": 11 }),
            json!({ "l": 0, "i": 1, "text": "agentname: hi there", "size": 18 }),
            json!({ "l": 1, "i": 0, "text": "user: hello\nagentname: hi there", "size": 30 }),
            json!({ "l": 3, "i": 0, "text": "beyond the messages", "size": 19 }),
        ]
        .iter()
        .map(|m| line(m.clone()))
        .collect::<String>(),
    );
    std::fs::write(dir.join("main.index"), vec![0u8; 16 * 4]).unwrap();
    std::fs::write(
        dir.join("view.json"),
        serde_json::to_vec(&json!({ "parts": [[1, 0], [0, 2], [0, 3]], "batch": false,
            "seen": { "parts": [[1, 0], [0, 2], [0, 3]], "batch": false } }))
        .unwrap(),
    )
    .unwrap();
    let engine = start(root);
    let v = run(&engine, What::Local(Origin::Jsonl)).await;
    assert_eq!(v.last.expect("an outcome").messages, 4);
    let meta = meta_of(&engine, "jsonl:garden-0123456789ab/1");
    assert_eq!(meta.title, "garden");
    let recs = journal(root, &meta.id);
    let got: Vec<(Kind, bool, bool)> = recs.iter().map(|r| (r.kind, r.imported, r.more)).collect();
    assert_eq!(
        got,
        vec![
            (Kind::User, true, false),
            (Kind::Ai, true, false),
            (Kind::Tool, true, true),
            (Kind::Tool, true, false),
        ]
    );
    assert_eq!(recs[1].line.as_deref(), Some("agentname: greets"));
    let conv = root
        .join("app")
        .join("data")
        .join("conversations")
        .join(&meta.id);
    let (store, saved) = open(&conv);
    assert_eq!(
        store.node(Part::new(1, 0)).unwrap().as_deref(),
        Some("user: hello\nagentname: hi there")
    );
    assert_eq!(
        store.node(Part::new(3, 0)).unwrap(),
        None,
        "past its messages"
    );
    let saved = saved.expect("its views");
    assert_eq!(
        saved.view.parts,
        vec![Part::new(1, 0), Part::new(0, 2), Part::new(0, 3)]
    );
    drop(store);
    engine.shutdown();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_import_asked_before_a_crash_goes_on_at_the_next_start() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    write_file(&cc_file(root), &cc_lines());
    // What a run cut short left: the import asked, and not done.
    write_file(
        &root.join("app").join("data").join("import.json"),
        r#"{"tools":false,"queue":[{"local":"claude-code"}],"empty":{}}"#,
    );
    let engine = start(root);
    let v = imported(&engine).await;
    assert_eq!(v.last.expect("an outcome").created.len(), 1);
    meta_of(&engine, &format!("cc:{SESSION}"));
    // Done: the next start has nothing to go on with.
    let start_at = Instant::now();
    loop {
        let kept = std::fs::read_to_string(root.join("app").join("data").join("import.json"))
            .unwrap_or_default();
        if kept.contains(r#""queue":[]"#) {
            break;
        }
        assert!(start_at.elapsed() < Duration::from_secs(20), "{kept}");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    engine.shutdown();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn what_is_asked_after_a_stop_still_goes() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    write_file(&cc_file(root), &cc_lines());
    let rollout = root
        .join("home")
        .join(".codex")
        .join("sessions")
        .join("2026")
        .join("10")
        .join("30")
        .join(format!("rollout-2026-10-30T00-05-05-{ROLLOUT}.jsonl"));
    write_file(&rollout, &codex_lines(false));
    let engine = start(root);
    engine.import(What::Local(Origin::ClaudeCode));
    engine.import_stop();
    engine.import(What::Local(Origin::Codex));
    let started = Instant::now();
    loop {
        let v = engine.import_view();
        if v.running.is_none()
            && v.queued.is_empty()
            && v.last
                .as_ref()
                .is_some_and(|o| o.what == What::Local(Origin::Codex))
        {
            break;
        }
        assert!(started.elapsed() < Duration::from_secs(20), "{v:?}");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    meta_of(&engine, &format!("codex:{ROLLOUT}"));
    engine.shutdown();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_whole_last_line_without_its_newline_is_read() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let text = cc_user("the very last words", "2026-10-01T10:00:00Z");
    write_file(&cc_file(root), text.trim_end());
    let engine = start(root);
    let v = run(&engine, What::Local(Origin::ClaudeCode)).await;
    assert_eq!(v.last.expect("an outcome").messages, 2);
    let cc = v.sources.iter().find(|s| s.origin == Origin::ClaudeCode);
    assert_eq!(cc.map(|s| s.pending()), Some(0), "nothing left waiting");
    engine.shutdown();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn imported_replies_are_found_by_the_search() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    write_file(&cc_file(root), &cc_lines());
    let engine = start(root);
    run(&engine, What::Local(Origin::ClaudeCode)).await;
    let start = Instant::now();
    loop {
        let found = engine.search("tests run", 10).await;
        if let Some(hit) = found.hits.first() {
            assert_eq!(hit.kind, Kind::Ai);
            break;
        }
        assert!(start.elapsed() < Duration::from_secs(20), "never found");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    engine.shutdown();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_session_log_picked_as_a_file_imports_like_a_found_one() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let picked = root.join("somewhere").join(format!("{SESSION}.jsonl"));
    write_file(&picked, &cc_lines());
    let engine = start(root);
    let v = run(&engine, What::File(picked.clone())).await;
    assert_eq!(v.last.expect("an outcome").created.len(), 1);
    let meta = meta_of(&engine, &format!("cc:{SESSION}"));
    assert_eq!(meta.title, "My build");
    // The same session, found later where Claude Code keeps it: already imported.
    write_file(&cc_file(root), &cc_lines());
    let v = run(&engine, What::Local(Origin::ClaudeCode)).await;
    let last = v.last.expect("an outcome");
    assert!(last.created.is_empty() && last.messages == 0);
    engine.shutdown();
}
