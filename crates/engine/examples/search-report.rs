//! search-report (docs/STORAGE.md §6): the message search index against the journals it derives
//! from, for each candidate FTS5 setup.
//!
//! Usage:
//!   search-report [conversation folder in our format]
//!
//! By default it reads the copy `disk-report` writes under target/disk-report/conversation. It
//! reads the user's and the agent's pages through the memory's store (O(1) reads), indexes them
//! with each candidate, then reports the index's bytes against the journal's and the text's, the
//! build time, and French queries with and without accents (hits and latency). Then it runs the
//! engine itself on a copy of the conversation: its catch-up, its index before and after the tidy
//! at rest, and searches end to end (snippets read from the journal).

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use alpaa_core::Kind;
use alpaa_engine::config::Paths;
use alpaa_engine::{Engine, Options};
use alpaa_memory::prompt::Features;
use alpaa_memory::store::Store;
use futures::executor::block_on;
use rusqlite::Connection;

type Res<T> = Result<T, Box<dyn std::error::Error>>;

struct Candidate {
    name: &'static str,
    /// The FTS5 options after the column list.
    options: &'static str,
    /// Words match as prefixes (`"t"*`), else as substrings (trigram).
    words: bool,
}

const CANDIDATES: &[Candidate] = &[
    Candidate {
        name: "trigram, detail=full",
        options: "tokenize='trigram remove_diacritics 1', detail=full",
        words: false,
    },
    Candidate {
        name: "unicode61, detail=full",
        options: "tokenize='unicode61 remove_diacritics 2', detail=full",
        words: true,
    },
    Candidate {
        name: "unicode61, detail=column",
        options: "tokenize='unicode61 remove_diacritics 2', detail=column",
        words: true,
    },
    Candidate {
        name: "unicode61, detail=none",
        options: "tokenize='unicode61 remove_diacritics 2', detail=none",
        words: true,
    },
    Candidate {
        name: "unicode61, detail=none, prefix=2",
        options: "tokenize='unicode61 remove_diacritics 2', detail=none, prefix='2'",
        words: true,
    },
];

/// Queries as typed, accented then not: both must find the same messages.
const QUERIES: &[(&str, &str)] = &[
    ("décision", "decision"),
    ("sérialisation", "serialisation"),
    ("élément", "element"),
    ("créé", "cree"),
    ("déployé", "deploye"),
    ("à jour", "a jour"),
    ("répertoire", "repertoire"),
    ("connexion serveur", "connexion serveur"),
    ("perso", "perso"),
    ("worker", "worker"),
    ("sort", "sort"),
];

fn words(q: &str) -> Vec<String> {
    q.split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(|w| format!("\"{}\"", w.replace('"', "\"\"")))
        .collect()
}

fn pct(xs: &mut [f64], p: f64) -> f64 {
    xs.sort_by(f64::total_cmp);
    xs[((xs.len() as f64 - 1.0) * p) as usize]
}

/// The file's bytes, and those of its free pages.
fn file_bytes(conn: &Connection) -> Res<(u64, u64)> {
    let pages: i64 = conn.query_row("PRAGMA page_count", [], |r| r.get(0))?;
    let free: i64 = conn.query_row("PRAGMA freelist_count", [], |r| r.get(0))?;
    let size: i64 = conn.query_row("PRAGMA page_size", [], |r| r.get(0))?;
    Ok(((pages * size) as u64, (free * size) as u64))
}

/// Frees every free page: incremental_vacuum frees one page a step.
fn vacuum(conn: &Connection) -> Res<()> {
    let mut stmt = conn.prepare("PRAGMA incremental_vacuum")?;
    let mut rows = stmt.query([])?;
    while rows.next()?.is_some() {}
    Ok(())
}

/// Runs `sql` with `m` and answers (hits, median µs over a few runs).
fn timed(conn: &Connection, m: &str) -> Res<(usize, f64)> {
    let mut times = Vec::new();
    let mut hits = 0;
    for _ in 0..15 {
        let t = Instant::now();
        let mut stmt = conn.prepare("SELECT rowid FROM msg WHERE msg MATCH ?1")?;
        let rows = stmt.query_map([m], |r| r.get::<_, i64>(0))?;
        hits = rows.count();
        times.push(t.elapsed().as_secs_f64() * 1e6);
    }
    Ok((hits, pct(&mut times, 0.5)))
}

fn main() -> Res<()> {
    let dir = std::env::args().nth(1).map_or_else(
        || PathBuf::from("target/disk-report/conversation"),
        PathBuf::from,
    );
    let (store, _, _) = Store::open(&dir)?;
    let journal = store.disk_bytes()?.total();
    let t = Instant::now();
    let mut docs: Vec<(i64, String)> = Vec::new();
    for i in 0..store.logged() {
        if let Ok(Some(r)) = store.message(i)
            && matches!(r.kind, Kind::User | Kind::Agent)
            && !r.text.is_empty()
        {
            docs.push((i as i64, r.text));
        }
    }
    let read = t.elapsed();
    let text: u64 = docs.iter().map(|d| d.1.len() as u64).sum();
    println!(
        "corpus: {}: {} messages, {} of them the user's or the agent's ({:.2} MB of text), \
         read in {:.0} ms; journal on disk {:.1} MB",
        dir.display(),
        store.logged(),
        docs.len(),
        text as f64 / 1e6,
        read.as_secs_f64() * 1e3,
        journal as f64 / 1e6
    );
    drop(store);

    let tmp = PathBuf::from("target/search-report");
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp)?;
    for (k, c) in CANDIDATES.iter().enumerate() {
        let path = tmp.join(format!("{k}.db"));
        let conn = Connection::open(&path)?;
        conn.execute_batch(&format!(
            "PRAGMA page_size = 4096; PRAGMA auto_vacuum = INCREMENTAL; \
             PRAGMA journal_mode = WAL; PRAGMA synchronous = NORMAL; \
             CREATE VIRTUAL TABLE msg USING fts5(text, content='', columnsize=0, {});",
            c.options
        ))?;
        let t = Instant::now();
        for chunk in docs.chunks(256) {
            let tx = conn.unchecked_transaction()?;
            {
                let mut ins = tx.prepare("INSERT INTO msg(rowid, text) VALUES (?1, ?2)")?;
                for (i, text) in chunk {
                    ins.execute(rusqlite::params![i, text])?;
                }
            }
            tx.commit()?;
        }
        let build = t.elapsed();
        conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);")?;
        let (incremental, free_before) = file_bytes(&conn)?;
        let t = Instant::now();
        // As the app tidies at rest: small merge steps until none does any work.
        let mut steps = 0;
        loop {
            let before = conn.total_changes();
            conn.execute("INSERT INTO msg(msg, rank) VALUES ('merge', -64)", [])?;
            steps += 1;
            if conn.total_changes() < before + 2 || steps > 10_000 {
                break;
            }
        }
        println!("  merged in {steps} steps");
        vacuum(&conn)?;
        conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);")?;
        let optimize = t.elapsed();
        let (bytes, free) = file_bytes(&conn)?;
        println!(
            "  free pages: {:.0} KB before merging, {:.0} KB after",
            free_before as f64 / 1e3,
            free as f64 / 1e3
        );
        println!(
            "\n{}: built in {:.0} ms ({:.0} µs a message), optimized in {:.0} ms",
            c.name,
            build.as_secs_f64() * 1e3,
            build.as_secs_f64() * 1e6 / docs.len().max(1) as f64,
            optimize.as_secs_f64() * 1e3
        );
        println!(
            "  on disk: {:.0} KB before merging, {:.0} KB merged = {:.2} % of the journal, \
             {:.1} % of the text indexed, {:.1} bytes a message",
            incremental as f64 / 1e3,
            bytes as f64 / 1e3,
            100.0 * bytes as f64 / journal as f64,
            100.0 * bytes as f64 / text as f64,
            bytes as f64 / docs.len().max(1) as f64
        );
        for (accented, plain) in QUERIES {
            let line = |q: &str| -> Res<String> {
                let ws = words(q);
                if c.words {
                    let exact = ws.join(" ");
                    let prefix = ws
                        .iter()
                        .map(|w| format!("{w}*"))
                        .collect::<Vec<_>>()
                        .join(" ");
                    let (e, te) = timed(&conn, &exact)?;
                    let (p, tp) = timed(&conn, &prefix)?;
                    Ok(format!(
                        "{e:>5} words ({te:>5.0} µs), {p:>5} prefixes ({tp:>5.0} µs)"
                    ))
                } else {
                    // Trigrams find substrings of 3 characters or more only.
                    let long: Vec<String> = ws
                        .iter()
                        .filter(|w| w.chars().count() >= 5)
                        .cloned()
                        .collect();
                    if long.is_empty() {
                        return Ok("    - (every word under 3 characters)".to_string());
                    }
                    let (s, ts) = timed(&conn, &long.join(" "))?;
                    Ok(format!("{s:>5} substrings ({ts:>5.0} µs)"))
                }
            };
            println!(
                "  {:<20} {}   | {:<20} {}",
                accented,
                line(accented)?,
                plain,
                line(plain)?
            );
        }
        // Several words in one quoted string: a phrase, which detail=none cannot answer.
        let phrase = conn
            .prepare("SELECT count(*) FROM msg WHERE msg MATCH '\"mise à jour\"'")
            .and_then(|mut s| s.query_row([], |r| r.get::<_, i64>(0)));
        println!("  phrase \"mise à jour\": {phrase:?}");
        let mut lat = Vec::new();
        for _ in 0..200 {
            let t = Instant::now();
            conn.execute(
                "INSERT INTO msg(rowid, text) VALUES (?1, ?2)",
                rusqlite::params![
                    1i64 << 40 | lat.len() as i64,
                    "Une réponse de taille moyenne, avec quelques mots du corpus : serveur, décision."
                ],
            )?;
            lat.push(t.elapsed().as_secs_f64() * 1e6);
        }
        println!(
            "  one message indexed alone, its own commit: p50 {:.0} µs, p99 {:.0} µs",
            pct(&mut lat, 0.5),
            pct(&mut lat, 0.99)
        );
    }
    rowids(&docs)?;
    engine_pass(&dir)
}

/// The rowid layout over many conversations: the corpus cut into `n` conversations, each page
/// numbered `conversation << 40 | index` or densely (its place in one sequence for all).
fn rowids(docs: &[(i64, String)]) -> Res<()> {
    let last = docs.last().map_or(1, |d| d.0 + 1);
    println!();
    for n in [1i64, 100, 1000] {
        let mut sizes = Vec::new();
        for shifted in [true, false] {
            let path = PathBuf::from(format!("target/search-report/rowids-{n}-{shifted}.db"));
            let _ = std::fs::remove_file(&path);
            let conn = Connection::open(&path)?;
            conn.execute_batch(
                "PRAGMA page_size = 4096; PRAGMA auto_vacuum = INCREMENTAL;                  CREATE VIRTUAL TABLE msg USING fts5(text, content='', columnsize=0,                  detail=none, tokenize='unicode61 remove_diacritics 2');",
            )?;
            let per = (last + n - 1) / n;
            let tx = conn.unchecked_transaction()?;
            {
                let mut ins = tx.prepare("INSERT INTO msg(rowid, text) VALUES (?1, ?2)")?;
                for (i, text) in docs {
                    let rowid = if shifted {
                        (i / per + 1) << 40 | (i % per)
                    } else {
                        *i
                    };
                    ins.execute(rusqlite::params![rowid, text])?;
                }
            }
            tx.commit()?;
            conn.execute_batch("INSERT INTO msg(msg) VALUES ('optimize');")?;
            vacuum(&conn)?;
            sizes.push(file_bytes(&conn)?.0);
        }
        println!(
            "rowids, {n:>4} conversations: {:.0} KB as conversation << 40 | index, {:.0} KB dense",
            sizes[0] as f64 / 1e3,
            sizes[1] as f64 / 1e3
        );
    }
    Ok(())
}

fn copy_dir(from: &Path, to: &Path) -> Res<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_dir(&entry.path(), &target)?;
        } else {
            std::fs::copy(entry.path(), target)?;
        }
    }
    Ok(())
}

/// The index's file and its write-ahead log.
fn index_bytes(data: &Path) -> u64 {
    ["search.db", "search.db-wal"]
        .iter()
        .filter_map(|f| std::fs::metadata(data.join(f)).ok())
        .map(|m| m.len())
        .sum()
}

/// The engine on a copy of the conversation, as the app runs it.
fn engine_pass(dir: &Path) -> Res<()> {
    let root = PathBuf::from("target/search-report/engine");
    let _ = std::fs::remove_dir_all(&root);
    let data = root.join("data");
    let conv = data.join("conversations").join("real");
    copy_dir(dir, &conv)?;
    std::fs::write(
        conv.join("meta.json"),
        br#"{"id":"real","title":"real","created":0,"updated":0}"#,
    )?;
    let (engine, _rx) = Engine::start(Options {
        paths: Paths::in_dir(&root),
        factory: Arc::new(|_, _| None),
        pricer: Arc::new(|_, _| 0),
        features: Features::default(),
    })?;
    let t = Instant::now();
    while block_on(engine.search("serveur", 1)).partial && t.elapsed() < Duration::from_secs(600) {
        std::thread::sleep(Duration::from_millis(10));
    }
    println!(
        "\nengine: caught up with the journal in {:.0} ms; index {:.0} KB",
        t.elapsed().as_secs_f64() * 1e3,
        index_bytes(&data) as f64 / 1e3
    );
    for round in ["first", "again"] {
        for q in [
            "décision",
            "connexion serveur",
            "perso",
            "a jour",
            "de",
            "le",
            "co",
        ] {
            let t = Instant::now();
            let found = block_on(engine.search(q, 30));
            println!(
                "  {round:<5} {q:<18} {:>2} hits in {:>5.1} ms",
                found.hits.len(),
                t.elapsed().as_secs_f64() * 1e3
            );
        }
    }
    // The tidy at rest comes 30 s after the last write.
    std::thread::sleep(Duration::from_secs(35));
    println!(
        "  at rest (merged, free pages given back): {:.0} KB",
        index_bytes(&data) as f64 / 1e3
    );
    engine.shutdown();
    println!("  after quit: {:.0} KB", index_bytes(&data) as f64 / 1e3);
    Ok(())
}
