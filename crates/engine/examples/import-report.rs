//! import-report (docs/STORAGE.md §6): imports the conversations this computer holds into a
//! throwaway data folder, then reports how long it took and what it costs on disk.
//!
//! Usage:
//!   import-report [home] [--tools] [--only cc|codex|agy|jsonl] [--keep]
//!
//! `home` holds `.claude`, `.codex`, `.gemini` and `.unii` (default: the user's home). The
//! sources are only read. The copy goes to target/import-report/ (made anew unless --keep). For
//! each source: the bytes of its logs, the time, the conversations and records made, the text
//! logged, and the bytes on disk by part (journal, tree, indexes, views, metas), against the
//! source and per record; then the search index once it caught up.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use alpaa_core::Kind;
use alpaa_engine::config::Paths;
use alpaa_engine::import::{Origin, What};
use alpaa_engine::{Engine, Options};
use alpaa_memory::prompt::Features;
use alpaa_memory::store::Store;
use futures::executor::block_on;

fn size(path: &Path) -> u64 {
    match std::fs::metadata(path) {
        Ok(m) if m.is_file() => m.len(),
        Ok(_) => std::fs::read_dir(path)
            .map(|r| r.flatten().map(|e| size(&e.path())).sum())
            .unwrap_or(0),
        Err(_) => 0,
    }
}

/// The bytes of a source's logs, as the importer reads them.
fn source_bytes(home: &Path, origin: Origin) -> u64 {
    let ls = |d: &Path| -> Vec<PathBuf> {
        std::fs::read_dir(d)
            .map(|r| r.flatten().map(|e| e.path()).collect())
            .unwrap_or_default()
    };
    let named = |p: &Path, ends: &[&str]| {
        p.file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| ends.iter().any(|e| n.ends_with(e)))
    };
    match origin {
        Origin::ClaudeCode => ls(&home.join(".claude").join("projects"))
            .iter()
            .flat_map(|p| ls(p))
            .filter(|f| f.is_file() && named(f, &[".jsonl"]))
            .map(|f| size(&f))
            .sum(),
        Origin::Codex => {
            let mut total = 0;
            for y in ls(&home.join(".codex").join("sessions")) {
                for m in ls(&y) {
                    for d in ls(&m) {
                        total += ls(&d)
                            .iter()
                            .filter(|f| named(f, &[".jsonl"]))
                            .map(|f| size(f))
                            .sum::<u64>();
                    }
                }
            }
            total
                + ls(&home.join(".codex").join("archived_sessions"))
                    .iter()
                    .filter(|f| named(f, &[".jsonl", ".jsonl.zst"]))
                    .map(|f| size(f))
                    .sum::<u64>()
        }
        // Each conversation's database and its WAL, the app's and the CLI's.
        Origin::Antigravity => ["antigravity", "antigravity-cli"]
            .iter()
            .flat_map(|r| ls(&home.join(".gemini").join(r).join("conversations")))
            .filter(|f| named(f, &[".db", ".db-wal"]))
            .map(|f| size(&f))
            .sum(),
        _ => ls(&home.join(".unii").join("projects"))
            .iter()
            .flat_map(|p| ls(&p.join("users")))
            .map(|u| size(&u.join("main")) + size(&u.join("tree")))
            .sum(),
    }
}

/// Pages for the search index's measure: (indexed today, imported AI replies and notes).
#[derive(Default)]
struct Pages {
    users: Vec<String>,
    others: Vec<String>,
}

#[derive(Default)]
struct Disk {
    main: u64,
    tree: u64,
    index: u64,
    view: u64,
    meta: u64,
    text: u64,
    records: u64,
}

/// A conversation's store (the search may read it a moment: waited for).
fn open(dir: &Path) -> Option<Store> {
    for _ in 0..200 {
        match Store::open(dir) {
            Ok((store, _, _)) => return Some(store),
            Err(_) => std::thread::sleep(Duration::from_millis(50)),
        }
    }
    None
}

fn disk(conversations: &Path, ids: &[String], pages: &mut Pages) -> Disk {
    let mut d = Disk::default();
    for id in ids {
        let dir = conversations.join(id);
        d.main += size(&dir.join("main"));
        d.tree += size(&dir.join("tree"));
        d.index += size(&dir.join("main.idx")) + size(&dir.join("tree.idx"));
        d.view += size(&dir.join("view.bin"));
        d.meta += size(&dir.join("meta.json"));
        if let Some(store) = open(&dir) {
            for i in 0..store.logged() {
                if let Ok(Some(r)) = store.message(i) {
                    d.text += r.text.len() as u64;
                    d.records += 1;
                    match r.kind {
                        Kind::User | Kind::Agent => pages.users.push(r.text),
                        Kind::Ai | Kind::Note => pages.others.push(r.text),
                        _ => {}
                    }
                }
            }
        }
    }
    d
}

fn mb(n: u64) -> String {
    format!("{:.2} MB", n as f64 / 1e6)
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let tools = args.iter().any(|a| a == "--tools");
    let keep = args.iter().any(|a| a == "--keep");
    let only = args
        .iter()
        .position(|a| a == "--only")
        .and_then(|k| args.get(k + 1))
        .cloned();
    let home = args
        .iter()
        .enumerate()
        .find(|(k, a)| !a.starts_with("--") && (*k == 0 || args[k - 1] != "--only"))
        .map(|(_, a)| PathBuf::from(a))
        .unwrap_or_else(|| {
            PathBuf::from(
                std::env::var_os("USERPROFILE")
                    .or_else(|| std::env::var_os("HOME"))
                    .expect("a home folder"),
            )
        });
    let out = PathBuf::from("target")
        .join("import-report")
        .join(if tools { "tools" } else { "plain" });
    if !keep && out.exists() {
        std::fs::remove_dir_all(&out).expect("the old copy removed");
    }
    std::fs::create_dir_all(&out).expect("the copy's folder");
    let (engine, _rx) = Engine::start(Options {
        paths: Paths::in_dir(&out),
        factory: Arc::new(|_, _| None),
        pricer: Arc::new(|_, _| 0),
        features: Features::default(),
    })
    .expect("an engine");
    engine.set_import_home(home.clone());
    engine.set_import_tools(tools);
    println!(
        "import-report: {} into {} (tool steps: {tools})",
        home.display(),
        out.display()
    );
    let conversations = out.join("data").join("conversations");
    let origins = [
        ("cc", Origin::ClaudeCode),
        ("codex", Origin::Codex),
        ("agy", Origin::Antigravity),
        ("jsonl", Origin::Jsonl),
    ];
    let mut total_src = 0;
    let mut total_disk = 0;
    let mut pages = Pages::default();
    for (name, origin) in origins {
        if only.as_deref().is_some_and(|o| o != name) {
            continue;
        }
        let src = source_bytes(&home, origin);
        if src == 0 {
            println!("\n{name}: nothing here");
            continue;
        }
        let before = engine.import_view().last;
        let start = Instant::now();
        engine.import(What::Local(origin));
        let outcome = loop {
            std::thread::sleep(Duration::from_millis(100));
            let v = engine.import_view();
            if v.running.is_none() && v.queued.is_empty() && v.last != before {
                break v.last.expect("an outcome");
            }
        };
        let took = start.elapsed();
        // The conversations it made (a second run would find them all imported).
        let ids: Vec<String> = engine
            .conversations()
            .into_iter()
            .filter(|m| {
                m.src.as_ref().is_some_and(|s| {
                    s.key.starts_with(match origin {
                        Origin::ClaudeCode => "cc:",
                        Origin::Codex => "codex:",
                        Origin::Antigravity => "agy:",
                        _ => "jsonl:",
                    })
                })
            })
            .map(|m| m.id)
            .collect();
        let d = disk(&conversations, &ids, &mut pages);
        let on_disk = d.main + d.tree + d.index + d.view + d.meta;
        total_src += src;
        total_disk += on_disk;
        println!(
            "\n{name}: {} of logs read in {:.1} s ({:.0} MB/s)",
            mb(src),
            took.as_secs_f64(),
            src as f64 / 1e6 / took.as_secs_f64()
        );
        println!(
            "  {} conversations ({} made now, {} updated), {} records ({} now), {} of text",
            ids.len(),
            outcome.created.len(),
            outcome.updated,
            d.records,
            outcome.messages,
            mb(d.text)
        );
        if let Some(p) = &outcome.problem {
            println!("  problem: {p:?}");
        }
        println!(
            "  on disk: {} = journal {} + tree {} + indexes {} + views {} + metas {}",
            mb(on_disk),
            mb(d.main),
            mb(d.tree),
            mb(d.index),
            mb(d.view),
            mb(d.meta)
        );
        println!(
            "  {:.3} % of the logs, {:.0} % of the text logged, {:.0} bytes per record ({:.0} of text)",
            on_disk as f64 * 100.0 / src as f64,
            on_disk as f64 * 100.0 / d.text.max(1) as f64,
            on_disk as f64 / d.records.max(1) as f64,
            d.text as f64 / d.records.max(1) as f64
        );
    }
    // The search index, once it caught up with what was imported (no growth for 5 s), then
    // tidied at rest.
    let start = Instant::now();
    let index = |out: &Path| {
        size(&out.join("data").join("search.db")) + size(&out.join("data").join("search.db-wal"))
    };
    let _ = block_on(engine.search("zz", 1));
    let (mut last, mut still) = (index(&out), 0);
    while still < 5 && start.elapsed() < Duration::from_secs(900) {
        std::thread::sleep(Duration::from_secs(1));
        let now = index(&out);
        still = if now == last { still + 1 } else { 0 };
        last = now;
    }
    let caught = start.elapsed();
    std::thread::sleep(Duration::from_secs(35));
    let search = index(&out);
    println!(
        "\nsearch index: {} (caught up in {:.1} s, then tidied; {:.3} % of the logs, {:.1} % of the copy)",
        mb(search),
        caught.as_secs_f64(),
        search as f64 * 100.0 / total_src.max(1) as f64,
        search as f64 * 100.0 / total_disk.max(1) as f64
    );
    // What indexing the imported AI replies and notes costs, on the same FTS5 setup as the
    // engine's (no content, no positions, no lengths), merged and vacuumed.
    let fts = |texts: &[&Vec<String>]| -> u64 {
        let path = out.join(format!("fts-{}.db", texts.len()));
        let _ = std::fs::remove_file(&path);
        let conn = rusqlite::Connection::open(&path).expect("a measure index");
        conn.execute_batch(
            "PRAGMA page_size = 4096;
             CREATE VIRTUAL TABLE msg USING fts5(text, content='', columnsize=0, detail=none,
                 tokenize='unicode61 remove_diacritics 2');
             BEGIN;",
        )
        .expect("its table");
        let mut rowid = 0i64;
        for list in texts {
            for t in list.iter() {
                rowid += 1;
                conn.execute(
                    "INSERT INTO msg(rowid, text) VALUES (?1, ?2)",
                    rusqlite::params![rowid, t],
                )
                .expect("a page");
            }
        }
        conn.execute_batch("COMMIT; INSERT INTO msg(msg) VALUES ('optimize'); VACUUM;")
            .expect("merged");
        drop(conn);
        size(&path)
    };
    let text = |v: &Vec<String>| v.iter().map(String::len).sum::<usize>() as u64;
    let users = fts(&[&pages.users]);
    let both = fts(&[&pages.users, &pages.others]);
    println!(
        "search, measured apart: user and agent pages ({} pages, {} of text): {}; with the AI replies and notes too ({} more pages, {} of text): {} (+{})",
        pages.users.len(),
        mb(text(&pages.users)),
        mb(users),
        pages.others.len(),
        mb(text(&pages.others)),
        mb(both),
        mb(both.saturating_sub(users))
    );
    println!(
        "total: {} of logs, {} on disk ({:.3} %)",
        mb(total_src),
        mb(total_disk),
        total_disk as f64 * 100.0 / total_src.max(1) as f64
    );
    engine.shutdown();
}
