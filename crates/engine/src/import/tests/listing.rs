//! The list of what the import knows of: read without importing anything, then the conversations
//! picked imported, and only them; one imported told so, one grown told what it would bring and
//! bringing only that; the trash's left out; an export's chats listed and picked.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use alpaa_core::Kind;
use serde_json::json;

use super::super::{Listing, Origin, State};
use super::runs::{append, cc_file, journal, meta_of, start, write_file};
use super::{
    ROLLOUT, SESSION, cc_lines, cc_user, chatgpt_chat, claude_chat, codex_lines, line, zip,
};
use crate::Engine;

/// The list once `done` says it is as asked, as the engine tells it.
pub(super) async fn listed(engine: &Engine, done: impl Fn(&Listing) -> bool) -> Listing {
    let mut told = engine.listing_watch();
    tokio::time::timeout(Duration::from_secs(20), told.wait_for(|l| done(l)))
        .await
        .expect("the list comes")
        .expect("the engine runs")
        .as_ref()
        .clone()
}

/// The list once no look runs (the last one told).
pub(super) async fn settled(engine: &Engine) -> Listing {
    let start = Instant::now();
    while !engine.inner.import.listing.idle() {
        assert!(
            start.elapsed() < Duration::from_secs(20),
            "the list is read"
        );
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let l = engine.import_listing();
    assert_eq!(**engine.listing_watch().borrow(), l, "what is told");
    l
}

/// The list looked at again, once read whole.
pub(super) async fn look(engine: &Engine) -> Listing {
    engine.import_list();
    let l = settled(engine).await;
    assert!(l.scanned && l.done);
    l
}

/// The picked conversations imported, and the list once that is told.
pub(super) async fn pick(engine: &Engine, keys: &[&str]) -> Listing {
    let before = engine.import_listing();
    let seen = before.imported.as_ref().map_or(0, |i| i.n);
    let chosen = before
        .rows
        .iter()
        .filter(|r| keys.contains(&r.key.as_str()))
        .map(|r| r.chosen())
        .collect();
    engine.import_chosen(chosen);
    listed(engine, |l| l.imported.as_ref().is_some_and(|i| i.n > seen)).await;
    let l = settled(engine).await;
    assert!(l.done && l.importing.is_none());
    l
}

fn rollout(root: &Path, id: &str) -> PathBuf {
    root.join("home")
        .join(".codex")
        .join("sessions")
        .join("2026")
        .join("10")
        .join("30")
        .join(format!("rollout-2026-10-30T00-05-05-{id}.jsonl"))
}

pub(super) fn row<'a>(l: &'a Listing, key: &str) -> &'a super::super::Found {
    l.rows
        .iter()
        .find(|r| r.key == key)
        .unwrap_or_else(|| panic!("no row {key}: {:?}", l.rows))
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_listing_reads_titles_and_dates_and_imports_nothing() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    write_file(&cc_file(root), &cc_lines());
    write_file(&rollout(root, ROLLOUT), &codex_lines(false));
    // Codex's own subagent, and a session holding no message: neither is listed.
    let sub = "01a189e8-eba9-7f93-8ca1-000000000000";
    write_file(&rollout(root, sub), &codex_lines(true));
    let bare = cc_file(root).with_file_name("1b8f4c2e-1111-4222-8333-944455556666.jsonl");
    write_file(&bare, &line(json!({ "type": "summary", "summary": "old" })));
    write_file(
        &root.join("home").join(".codex").join("session_index.jsonl"),
        &line(json!({ "id": ROLLOUT, "thread_name": "RAM check" })),
    );
    let engine = start(root);
    look(&engine).await;
    // Looked at again: what holds nothing is left out even if a slow first read showed it.
    let l = look(&engine).await;
    let keys: Vec<&str> = l.rows.iter().map(|r| r.key.as_str()).collect();
    assert_eq!(keys.len(), 2, "{keys:?}");
    let cc = row(&l, &format!("cc:{SESSION}"));
    assert_eq!(cc.title.as_deref(), Some("My build"));
    assert_eq!(cc.folder.as_deref(), Some("D:\\work"));
    assert_eq!(cc.last, Some(1_790_848_810_000), "its last message");
    assert_eq!((cc.origin, &cc.state), (Origin::ClaudeCode, &State::New));
    let codex = row(&l, &format!("codex:{ROLLOUT}"));
    assert_eq!(codex.title.as_deref(), Some("RAM check"));
    assert_eq!(codex.folder.as_deref(), Some("C:\\Users\\me"));
    assert!(l.rows.iter().all(|r| r.read));
    // Nothing imported, nothing made.
    assert!(engine.conversations().is_empty());
    engine.shutdown();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn only_the_picked_conversation_is_imported_then_known() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    write_file(&cc_file(root), &cc_lines());
    write_file(&rollout(root, ROLLOUT), &codex_lines(false));
    let engine = start(root);
    look(&engine).await;
    let cc = format!("cc:{SESSION}");
    let l = pick(&engine, &[&cc]).await;
    let done = l.imported.clone().expect("an outcome");
    let meta = meta_of(&engine, &cc);
    assert_eq!(done.ids, [meta.id.as_str()]);
    assert_eq!(done.created, [meta.id.as_str()]);
    assert_eq!(engine.conversations().len(), 1, "the other one stays out");
    assert_eq!(row(&l, &cc).state, State::Imported(meta.id.clone()));
    assert_eq!(row(&l, &cc).title.as_deref(), Some("My build"));
    assert_eq!(row(&l, &format!("codex:{ROLLOUT}")).state, State::New);
    assert_eq!(journal(root, &meta.id).len(), 5);

    // Picked again: nothing new, nothing logged, the same conversation named.
    let l = pick(&engine, &[&cc]).await;
    let again = l.imported.expect("an outcome");
    assert_eq!((again.ids.clone(), again.created.len()), (vec![meta.id], 0));
    engine.shutdown();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_grown_source_says_what_is_new_and_brings_only_that() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let file = cc_file(root);
    write_file(&file, &cc_lines());
    let engine = start(root);
    look(&engine).await;
    let cc = format!("cc:{SESSION}");
    pick(&engine, &[&cc]).await;
    let id = meta_of(&engine, &cc).id;
    append(&file, &cc_user("one more thing", "2026-10-02T09:00:00Z"));
    append(
        &file,
        &line(
            json!({ "type": "assistant", "timestamp": "2026-10-02T09:00:01Z",
            "message": { "content": [{ "type": "text", "text": "Done." }] } }),
        ),
    );
    let l = look(&engine).await;
    assert_eq!(row(&l, &cc).state, State::Grown(id.clone(), Some(2)));
    assert_eq!(row(&l, &cc).last, Some(1_790_931_601_000));
    let l = pick(&engine, &[&cc]).await;
    assert_eq!(row(&l, &cc).state, State::Imported(id.clone()));
    let recs = journal(root, &id);
    let texts: Vec<(Kind, &str)> = recs.iter().map(|r| (r.kind, r.text.as_str())).collect();
    assert_eq!(
        texts[5..],
        [(Kind::User, "one more thing"), (Kind::Ai, "Done.")]
    );

    // In the trash: told so, and picking it brings nothing back.
    engine.trash(&id);
    let l = look(&engine).await;
    assert_eq!(row(&l, &cc).state, State::Trashed);
    append(&file, &cc_user("after the trash", "2026-10-03T09:00:00Z"));
    let l = pick(&engine, &[&cc]).await;
    assert!(l.imported.expect("an outcome").ids.is_empty());
    assert_eq!(journal(root, &id).len(), 7);
    engine.shutdown();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_long_log_is_read_at_its_head_and_its_tail() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let file = cc_file(root);
    let filler = line(json!({ "type": "progress", "data": "x".repeat(60_000) }));
    let mut text = cc_user("Plan the garden", "2026-10-01T10:00:00Z");
    for _ in 0..60 {
        text.push_str(&filler);
    }
    text.push_str(&cc_user("And the shed?", "2026-10-05T18:30:00Z"));
    text.push_str(&line(
        json!({ "type": "ai-title", "aiTitle": "Garden plans" }),
    ));
    write_file(&file, &text);
    let engine = start(root);
    let l = look(&engine).await;
    let r = row(&l, &format!("cc:{SESSION}"));
    assert_eq!(r.title.as_deref(), Some("Garden plans"));
    assert_eq!(r.last, Some(1_791_225_000_000));
    engine.shutdown();
}

/// Read before the list shows, rows are placed by their last message, not by their logs' dates.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn rows_are_placed_by_their_last_message() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let older = cc_file(root);
    let newer = older.with_file_name("1b8f4c2e-1111-4222-8333-944455556666.jsonl");
    write_file(&newer, &cc_user("The newer talk", "2026-10-05T18:30:00Z"));
    write_file(&older, &cc_user("The older talk", "2026-09-01T10:00:00Z"));
    // The newer talk's log was written a day before the older one's.
    let day = Duration::from_secs(86_400);
    let f = std::fs::File::options().write(true).open(&newer).unwrap();
    f.set_modified(std::time::SystemTime::now() - day).unwrap();
    drop(f);
    let engine = start(root);
    let l = look(&engine).await;
    let lasts: Vec<Option<i64>> = l.rows.iter().map(|r| r.last).collect();
    assert_eq!(lasts, [Some(1_791_225_000_000), Some(1_788_256_800_000)]);
    engine.shutdown();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_export_added_lists_its_chats_and_one_is_picked() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let z = root.join("export.zip");
    let list = serde_json::to_vec(&json!([chatgpt_chat(), claude_chat()])).unwrap();
    zip(&z, &[("conversations.json", &list)]);
    let engine = start(root);
    look(&engine).await;
    engine.import_list_file(z.clone());
    listed(&engine, |l| {
        matches!(l.exports[..], [(_, super::super::Shelf::Read(2))])
    })
    .await;
    let l = settled(&engine).await;
    assert_eq!(l.rows.len(), 2);
    let gpt = row(&l, "chatgpt:c-1");
    assert_eq!(gpt.title.as_deref(), Some("Trip to Lyon"));
    assert_eq!(gpt.messages, Some(2));
    assert_eq!(gpt.path, z);
    let l = pick(&engine, &["claude:k-1"]).await;
    let meta = meta_of(&engine, "claude:k-1");
    assert_eq!(
        l.imported.as_ref().expect("an outcome").ids,
        [meta.id.as_str()]
    );
    assert_eq!(row(&l, "claude:k-1").state, State::Imported(meta.id));
    assert_eq!(row(&l, "chatgpt:c-1").state, State::New);
    assert_eq!(engine.conversations().len(), 1);

    let bad = root.join("photo.png");
    std::fs::write(&bad, b"\x89PNG").unwrap();
    engine.import_list_file(bad);
    listed(&engine, |l| {
        l.exports
            .iter()
            .any(|(_, s)| matches!(s, super::super::Shelf::Failed(_)))
    })
    .await;
    let l = settled(&engine).await;
    assert_eq!(
        l.exports[1].1,
        super::super::Shelf::Failed(super::super::Problem::NotExport)
    );
    engine.shutdown();
}
