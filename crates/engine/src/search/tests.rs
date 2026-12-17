//! The search index on temporary data folders: no network, no provider.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use alpaa_core::Kind;
use alpaa_memory::NewMsg;
use alpaa_memory::store::{MsgRecord, Store};
use serde_json::json;

use super::Found;
use super::db::FILE;
use super::index::call;
use crate::config::Paths;
use crate::{Engine, Options};

fn start(root: &Path) -> Engine {
    let (engine, _rx) = Engine::start_on(
        tokio::runtime::Handle::current(),
        Options {
            paths: Paths::in_dir(root),
            factory: Arc::new(|_, _| None),
            pricer: Arc::new(|_, _| 0),
        },
    );
    engine
}

fn conv_dir(root: &Path, id: &str) -> PathBuf {
    root.join("data").join("conversations").join(id)
}

/// A conversation's meta, as the engine reads it at start.
fn meta(root: &Path, id: &str, updated: i64, parent: Option<(&str, u64)>) {
    let dir = conv_dir(root, id);
    std::fs::create_dir_all(&dir).unwrap();
    let mut m = json!({ "id": id, "title": id, "created": updated, "updated": updated });
    if let Some((p, at)) = parent {
        m["parent"] = json!({ "id": p, "at": at });
    }
    std::fs::write(dir.join("meta.json"), serde_json::to_vec(&m).unwrap()).unwrap();
}

/// Messages logged straight into a conversation's journal, no engine running (it waits for a
/// lock an engine that just stopped may still hold a moment).
fn log(root: &Path, id: &str, msgs: &[(Kind, &str)]) {
    let dir = conv_dir(root, id);
    let start = Instant::now();
    let mut store = loop {
        match Store::open(&dir) {
            Ok((store, _, _)) => break store,
            Err(e) => {
                assert!(start.elapsed() < Duration::from_secs(20), "{e}");
                std::thread::sleep(Duration::from_millis(20));
            }
        }
    };
    let recs: Vec<MsgRecord> = msgs
        .iter()
        .map(|(kind, text)| MsgRecord {
            kind: *kind,
            date: chrono::Utc::now().timestamp_millis(),
            text: text.to_string(),
            images: vec![],
            imported: false,
            more: false,
        })
        .collect();
    store.append_messages(&recs).unwrap();
}

/// The answer once the index caught up and `query` finds `n` hits (or the last one, at the
/// deadline).
async fn found(engine: &Engine, query: &str, n: usize) -> Found {
    let start = Instant::now();
    loop {
        let f = engine.search(query, 20).await;
        if (!f.partial && f.hits.len() == n) || start.elapsed() > Duration::from_secs(20) {
            return f;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

/// Rows of the index holding `word` whole.
async fn rows(engine: &Engine, word: &str) -> usize {
    let expr = format!("\"{word}\"");
    call(&engine.inner.search, move |db| db.matches(&expr, 1000))
        .await
        .ok()
        .map_or(0, |r| r.len())
}

/// Once the index caught up with every journal (a query of nothing reads no journal).
async fn caught_up(engine: &Engine) {
    let start = Instant::now();
    while engine.search("zzzzqqq", 1).await.partial {
        assert!(start.elapsed() < Duration::from_secs(20), "never caught up");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

async fn stop(engine: Engine) {
    engine.shutdown();
    drop(engine);
    // The index is closed already (a test's closes at once); its indexer and the memories let
    // go of the journals a moment later.
    tokio::time::sleep(Duration::from_millis(100)).await;
}

/// Writes or removes a file a closing engine may still hold a moment.
fn retry(what: impl Fn() -> std::io::Result<()>) {
    let start = Instant::now();
    while let Err(e) = what() {
        assert!(start.elapsed() < Duration::from_secs(20), "{e}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn messages_are_found_as_they_are_logged_accents_or_not() {
    let dir = tempfile::tempdir().unwrap();
    let engine = start(dir.path());
    let meta = engine.create();
    engine.seed(
        &meta.id,
        vec![
            NewMsg::new(Kind::User, "Quelle décision prendre pour le serveur ?"),
            NewMsg::new(Kind::Tool, "zoom {\"décision\": \"outilunique\"}"),
            NewMsg::new(
                Kind::Agent,
                "La **décision** est prise : on déploie le worker.",
            ),
        ],
    );
    let f = found(&engine, "decision", 2).await;
    assert_eq!(f.hits.len(), 2, "{f:?}");
    assert!(f.hits.iter().all(|h| h.conversation == meta.id));
    let mut kinds: Vec<Kind> = f.hits.iter().map(|h| h.kind).collect();
    kinds.sort_by_key(|k| k.code());
    assert_eq!(kinds, [Kind::User, Kind::Agent]);
    let agent = f.hits.iter().find(|h| h.kind == Kind::Agent).unwrap();
    assert_eq!(agent.index, 2);
    assert_eq!(
        agent.snippet,
        "La décision est prise : on déploie le worker."
    );
    assert_eq!(&agent.snippet[agent.found[0].clone()], "décision");
    for q in ["DÉCISION", "déci", "decision serveur"] {
        let n = if q.contains("serveur") { 1 } else { 2 };
        assert_eq!(found(&engine, q, n).await.hits.len(), n, "{q}");
    }
    // Tool calls and results are not indexed; words of no message find nothing.
    assert!(found(&engine, "outilunique", 0).await.hits.is_empty());
    assert!(found(&engine, "decisions", 0).await.hits.is_empty());
    // Under two characters typed, nothing is looked for.
    assert!(engine.search("d", 20).await.hits.is_empty());
    engine.shutdown();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn whole_words_come_first_then_the_most_recent() {
    let dir = tempfile::tempdir().unwrap();
    let engine = start(dir.path());
    let meta = engine.create();
    let at = |t: i64, kind, text: &str| NewMsg {
        date: Some(1_700_000_000_000 + t),
        ..NewMsg::new(kind, text)
    };
    engine.seed(
        &meta.id,
        vec![
            at(0, Kind::User, "un perso ancien"),
            at(1, Kind::Agent, "le personnage récent"),
            at(2, Kind::User, "un perso récent"),
        ],
    );
    let f = found(&engine, "perso", 3).await;
    let snippets: Vec<&str> = f.hits.iter().map(|h| h.snippet.as_str()).collect();
    assert_eq!(
        snippets,
        ["un perso récent", "un perso ancien", "le personnage récent"]
    );
    engine.shutdown();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_restart_indexes_only_what_came_after() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    meta(root, "c1", 1, None);
    log(root, "c1", &[(Kind::User, "alpha"), (Kind::Agent, "bravo")]);
    let engine = start(root);
    assert_eq!(found(&engine, "alpha", 1).await.hits.len(), 1);
    assert!(engine.inner.search.disk_bytes() > 0);
    stop(engine).await;

    // Logged while no index watched.
    log(
        root,
        "c1",
        &[(Kind::User, "charlie"), (Kind::Agent, "alpha again")],
    );
    let engine = start(root);
    let f = found(&engine, "charlie", 1).await;
    assert_eq!(f.hits.len(), 1);
    assert_eq!(f.hits[0].index, 2);
    // Only what came after is indexed: two pages, not four.
    assert_eq!(engine.inner.search.written.load(Ordering::Relaxed), 2);
    assert_eq!(found(&engine, "alpha", 2).await.hits.len(), 2);
    let row = call(&engine.inner.search, |db| db.conv("c1"))
        .await
        .ok()
        .flatten();
    assert_eq!(row.map(|r| r.done), Some(4));
    stop(engine).await;

    // Nothing new: the journal is not even opened (its print did not change).
    let print = super::read::print(&conv_dir(root, "c1"));
    let engine = start(root);
    caught_up(&engine).await;
    assert_eq!(engine.inner.search.disk_reads.load(Ordering::Relaxed), 0);
    assert_eq!(engine.inner.search.written.load(Ordering::Relaxed), 0);
    let row = call(&engine.inner.search, |db| db.conv("c1"))
        .await
        .ok()
        .flatten();
    assert_eq!(row.map(|r| r.print), Some(print));
    assert_eq!(found(&engine, "charlie", 1).await.hits.len(), 1);
    engine.shutdown();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_lost_or_damaged_index_is_rebuilt_on_its_own() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    meta(root, "c1", 1, None);
    log(root, "c1", &[(Kind::User, "delta"), (Kind::Agent, "echo")]);
    let engine = start(root);
    assert_eq!(found(&engine, "delta", 1).await.hits.len(), 1);
    stop(engine).await;

    let index = root.join("data").join(FILE);
    retry(|| std::fs::remove_file(&index));
    let engine = start(root);
    assert_eq!(found(&engine, "echo", 1).await.hits.len(), 1);
    stop(engine).await;

    let _ = std::fs::remove_file(root.join("data").join(format!("{FILE}-wal")));
    retry(|| std::fs::write(&index, b"not an index at all, just bytes ".repeat(200)));
    let engine = start(root);
    assert_eq!(found(&engine, "delta", 1).await.hits.len(), 1);
    assert_eq!(rows(&engine, "delta").await, 1);
    engine.shutdown();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_journal_shorter_than_its_index_gets_the_index_made_anew() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    meta(root, "c1", 1, None);
    log(root, "c1", &[(Kind::User, "alpha"), (Kind::Agent, "bravo")]);
    let engine = start(root);
    assert_eq!(found(&engine, "bravo", 1).await.hits.len(), 1);
    stop(engine).await;

    // Its journal lost, then written again shorter: the rows of the old messages would stand for
    // the new ones.
    for entry in std::fs::read_dir(conv_dir(root, "c1")).unwrap().flatten() {
        if entry.file_name() != "meta.json" {
            let p = entry.path();
            if p.is_dir() {
                std::fs::remove_dir_all(p).unwrap();
            } else {
                std::fs::remove_file(p).unwrap();
            }
        }
    }
    log(root, "c1", &[(Kind::User, "golf")]);
    let engine = start(root);
    assert_eq!(found(&engine, "golf", 1).await.hits.len(), 1);
    assert!(found(&engine, "bravo", 0).await.hits.is_empty());
    assert_eq!(rows(&engine, "bravo").await, 0);
    engine.shutdown();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn branches_share_their_past_once_and_the_trash_is_left_out() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let past = [(Kind::User, "alpha"), (Kind::Agent, "bravo")];
    meta(root, "parent", 10, None);
    log(
        root,
        "parent",
        &[
            past[0],
            past[1],
            (Kind::User, "charlie"),
            (Kind::Agent, "delta"),
        ],
    );
    // The branch, cut before message 2: a copy of the past, then its own.
    meta(root, "branch", 20, Some(("parent", 2)));
    log(
        root,
        "branch",
        &[
            past[0],
            past[1],
            (Kind::User, "echo"),
            (Kind::Agent, "foxtrot"),
        ],
    );
    let engine = start(root);
    // The past is indexed once, and shown in the conversation used last.
    let f = found(&engine, "alpha", 1).await;
    assert_eq!(f.hits.len(), 1, "{f:?}");
    assert_eq!(
        (f.hits[0].conversation.as_str(), f.hits[0].index),
        ("branch", 0)
    );
    assert_eq!(rows(&engine, "alpha").await, 1);
    let f = found(&engine, "charlie", 1).await;
    assert_eq!(f.hits[0].conversation, "parent");
    let f = found(&engine, "echo", 1).await;
    assert_eq!(
        (f.hits[0].conversation.as_str(), f.hits[0].index),
        ("branch", 2)
    );

    // The branch in the trash: the past shows in its parent.
    engine.trash("branch");
    assert!(found(&engine, "echo", 0).await.hits.is_empty());
    let f = found(&engine, "bravo", 1).await;
    assert_eq!(f.hits[0].conversation, "parent");
    // Both in the trash: nothing.
    engine.trash("parent");
    assert!(found(&engine, "bravo", 0).await.hits.is_empty());
    engine.restore("branch");
    assert_eq!(
        found(&engine, "bravo", 1).await.hits[0].conversation,
        "branch"
    );
    engine.shutdown();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_forked_branch_is_found_without_its_past_indexed_twice() {
    let dir = tempfile::tempdir().unwrap();
    let engine = start(dir.path());
    let parent = engine.create();
    engine.seed(
        &parent.id,
        vec![
            NewMsg::new(Kind::User, "alpha one"),
            NewMsg::new(Kind::Agent, "bravo two"),
        ],
    );
    assert_eq!(found(&engine, "alpha", 1).await.hits.len(), 1);
    // The user's message edited: a branch cut before it, forked by the engine.
    let branch = engine
        .branch(&parent.id, 0, Some("charlie three".into()))
        .unwrap();
    let f = found(&engine, "charlie", 1).await;
    assert_eq!(f.hits.len(), 1, "{f:?}");
    assert_eq!(
        (f.hits[0].conversation.as_str(), f.hits[0].index),
        (branch.id.as_str(), 0)
    );
    // Cut after the reply: the past is the parent's, shown once, in the branch used last.
    let later = engine
        .branch(&parent.id, 2, Some("delta four".into()))
        .unwrap();
    assert_eq!(found(&engine, "delta", 1).await.hits.len(), 1);
    let row = call(&engine.inner.search, {
        let id = later.id.clone();
        move |db| db.conv(&id)
    })
    .await
    .ok()
    .flatten();
    assert_eq!(row.map(|r| r.base), Some(2));
    let f = found(&engine, "bravo", 1).await;
    assert_eq!(f.hits.len(), 1, "{f:?}");
    assert_eq!(
        (f.hits[0].conversation.as_str(), f.hits[0].index),
        (later.id.as_str(), 1)
    );
    assert_eq!(rows(&engine, "bravo").await, 1);
    engine.shutdown();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_long_message_shows_once_from_its_first_page() {
    let dir = tempfile::tempdir().unwrap();
    let engine = start(dir.path());
    let meta = engine.create();
    // Over 30 000 characters: logged in two pages.
    let long = format!("{} aiguille", "mot ".repeat(8_000));
    engine.seed(
        &meta.id,
        vec![NewMsg::new(Kind::User, "q"), NewMsg::new(Kind::Agent, long)],
    );
    let f = found(&engine, "aiguille", 1).await;
    assert_eq!(f.hits.len(), 1);
    assert_eq!(f.hits[0].index, 1);
    assert!(
        f.hits[0].snippet.ends_with("mot aiguille"),
        "{}",
        f.hits[0].snippet
    );
    // Both pages hold the word: one hit.
    assert_eq!(found(&engine, "mot", 1).await.hits.len(), 1);
    assert_eq!(rows(&engine, "mot").await, 2);
    engine.shutdown();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn other_scripts_and_french_ligatures_are_found() {
    let dir = tempfile::tempdir().unwrap();
    let engine = start(dir.path());
    let meta = engine.create();
    engine.seed(
        &meta.id,
        vec![
            NewMsg::new(Kind::User, "मुझे एक किताब चाहिए"),
            NewMsg::new(Kind::Agent, "Il a du cœur à l'ouvrage."),
        ],
    );
    // A word the index cuts where Rust would not: still one query, never an error.
    assert_eq!(found(&engine, "किताब", 1).await.hits.len(), 1);
    for q in ["coeur", "cœur", "COEUR", "Cœur"] {
        let f = found(&engine, q, 1).await;
        assert_eq!(f.hits.len(), 1, "{q}");
        let h = &f.hits[0];
        assert_eq!(&h.snippet[h.found[0].clone()], "cœur", "{q}");
    }
    engine.shutdown();
}

/// The thread's find: one conversation's messages, in order, a branch's past found in its
/// parent before the cut and nothing of the parent after it.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_conversation_finds_its_own_messages_and_its_past() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let past = [(Kind::User, "alpha one"), (Kind::Agent, "bravo")];
    meta(root, "parent", 10, None);
    log(
        root,
        "parent",
        &[
            past[0],
            past[1],
            (Kind::User, "charlie"),
            (Kind::Agent, "alpha two"),
        ],
    );
    meta(root, "branch", 20, Some(("parent", 2)));
    log(
        root,
        "branch",
        &[
            past[0],
            past[1],
            (Kind::User, "echo"),
            (Kind::Agent, "alpha three"),
        ],
    );
    let engine = start(root);
    caught_up(&engine).await;
    let within = |id: &'static str, q: &'static str| {
        let f = engine.search_in(id, q);
        async move { f.await.messages }
    };
    assert_eq!(within("branch", "alpha").await, [0, 3]);
    assert_eq!(within("parent", "alpha").await, [0, 3]);
    assert_eq!(within("parent", "charlie").await, [2]);
    assert!(
        within("branch", "charlie").await.is_empty(),
        "after the cut"
    );
    assert!(
        within("branch", "a").await.is_empty(),
        "too short to look for"
    );
    engine.shutdown();
}

/// A rest after a catch-up merges the whole index into one; a rest after a few messages merges
/// only what piled up, and does not write the whole index again; every word is still found.
/// Pages counted stay counted until their merge is done; grown by a quarter since its last whole
/// merge, the index is merged whole again.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_rest_writes_the_whole_index_only_after_a_catch_up() {
    let dir = tempfile::tempdir().unwrap();
    let search = super::Search::new(dir.path());
    let path = dir.path().join(FILE);
    *search.db.lock() = Some(super::db::Db::open(&path).unwrap());
    let add = |from: u64, to: u64, word: &str| {
        let mut guard = search.db.lock();
        let db = guard.as_mut().unwrap();
        let conv = match db.conv("c").unwrap() {
            Some(c) => c,
            None => db.add_conv("c", 0).unwrap(),
        };
        let pages: Vec<(u64, String)> = (from..to)
            .map(|i| {
                (
                    i,
                    format!("{word} page {i} with words like plan, view, turn {}", i * 7),
                )
            })
            .collect();
        db.index(&conv, &pages, to, 0).unwrap();
    };
    for from in (0..1_536).step_by(512) {
        add(from, from + 512, "early");
    }
    search
        .written
        .store(super::index::WHOLE_AFTER, Ordering::Relaxed);
    let written = || search.db.lock().as_ref().unwrap().pages_written().unwrap();
    let start = written();
    assert!(super::index::tidy(&search).await.is_ok());
    assert!(written() > start, "the whole merge wrote");
    assert_eq!(search.written.load(Ordering::Relaxed), 0, "done");
    let whole = super::db::Db::bytes(&path) / 4096;
    add(1_536, 1_537, "latest");
    search.written.store(1, Ordering::Relaxed);
    let before = written();
    assert!(super::index::tidy(&search).await.is_ok());
    let wrote = written() - before;
    assert!(
        wrote * 4 < whole,
        "{wrote} pages written for an index of {whole}"
    );
    // Grown by a quarter since its whole merge: merged whole again, whatever the rest's pages.
    add(1_537, 2_100, "later");
    search.written.store(1, Ordering::Relaxed);
    let before = written();
    assert!(super::index::tidy(&search).await.is_ok());
    let wrote = written() - before;
    assert!(wrote * 2 > whole, "{wrote} pages for an index of {whole}");
    let found = |q: &'static str| call(&search, move |db| db.matches(q, 10));
    assert!(matches!(found("early").await, Ok(rows) if !rows.is_empty()));
    assert!(matches!(found("latest").await, Ok(rows) if rows.len() == 1));
}

/// A branch reads its past in its parent's journal: read on disk after a restart, its own pages
/// keep their numbers, nothing is indexed anew, and one written meanwhile is found where it is;
/// a fork's past, like a branch's, is indexed once.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_branch_read_on_disk_keeps_its_numbers_after_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let engine = start(root);
    let parent = engine.create();
    engine.seed(
        &parent.id,
        vec![
            NewMsg::new(Kind::User, "alpha one"),
            NewMsg::new(Kind::Agent, "bravo two"),
        ],
    );
    assert_eq!(found(&engine, "alpha", 1).await.hits.len(), 1);
    let branch = engine
        .branch(&parent.id, 2, Some("delta four".into()))
        .unwrap();
    assert_eq!(found(&engine, "delta", 1).await.hits[0].index, 2);
    let fork = engine.fork(&parent.id, None).await.expect("forked");
    engine.seed(&fork.id, vec![NewMsg::new(Kind::User, "golf five")]);
    assert_eq!(found(&engine, "golf", 1).await.hits[0].index, 2);
    assert_eq!(rows(&engine, "alpha").await, 1, "the past indexed once");
    stop(engine).await;

    log(root, &branch.id, &[(Kind::Agent, "echo")]);
    let engine = start(root);
    let f = found(&engine, "echo", 1).await;
    assert_eq!(
        (f.hits[0].conversation.as_str(), f.hits[0].index),
        (branch.id.as_str(), 3)
    );
    assert_eq!(engine.inner.search.written.load(Ordering::Relaxed), 1);
    assert_eq!(rows(&engine, "alpha").await, 1);
    assert_eq!(found(&engine, "delta", 1).await.hits[0].index, 2);
    engine.shutdown();
}
