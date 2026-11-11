//! The index on disk: one SQLite file in the data folder (docs/STORAGE.md §3.8), derived from the
//! journals and rebuilt from them whenever it is missing, damaged or of another schema.
//!
//! `msg` is an FTS5 table without content (`content=''`): it holds which messages each word is in,
//! never their text, which stays in the journals. `detail=none` drops positions and counts, and
//! `columnsize=0` the lengths: the smallest index that answers words and prefixes, accents and
//! case folded (`unicode61 remove_diacritics 2`). Measured on a real conversation of 83 550
//! messages (`examples/search-report.rs`), merged at rest: 397 KB for 1.52 MB of user and agent
//! text, 0.76 % of its 52.2 MB journal, against 913 KB with positions and 4.6 MB with trigrams
//! (which also miss words under three letters). Phrases are lost; every word is still required.
//!
//! Rowids are dense and follow the order pages are indexed (the order they are logged, once
//! caught up): FTS5 stores each word's rowids as deltas, so neighbours cost a byte. A `span` maps
//! them back: page `i` of conversation `conv` is rowid `start + i - first`, up to the next span.
//! A conversation's number in the high bits instead cost 2.6 times the bytes over 1 000
//! conversations (1 032 KB against 393 KB, same corpus).

use std::path::{Path, PathBuf};
use std::time::Duration;

use rusqlite::{Connection, ErrorCode, OptionalExtension, params};

/// The index's file, in the data folder.
pub(super) const FILE: &str = "search.db";
/// Bumped whenever the tables, the tokenizer or the text given to it change: an index of another
/// schema is made anew.
const SCHEMA: i64 = 3;
/// Pages of work in one step of a merge at rest: a few milliseconds, so searches never wait long.
const MERGE_STEP: i64 = 64;
const TOKENIZE: &str = "tokenize='unicode61 remove_diacritics 2'";

#[derive(Debug, thiserror::Error)]
pub(super) enum DbError {
    #[error(transparent)]
    Sqlite(#[from] rusqlite::Error),
    #[error("the index is of schema {0}, not {SCHEMA}")]
    Schema(i64),
    #[error("the index is damaged: {0}")]
    Damaged(String),
}

impl DbError {
    /// The file can't be trusted any more: it is made anew from the journals. Anything else (the
    /// file busy, the disk refusing) passes: it is tried again later.
    pub fn broken(&self) -> bool {
        match self {
            DbError::Sqlite(e) => matches!(
                e.sqlite_error_code(),
                Some(ErrorCode::DatabaseCorrupt | ErrorCode::NotADatabase)
            ),
            DbError::Schema(_) | DbError::Damaged(_) => true,
        }
    }
}

pub(super) type Result<T> = std::result::Result<T, DbError>;

/// Where a conversation stands in the index.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Conv {
    pub no: i64,
    /// Its first own message: a branch's earlier ones are its parent's, indexed there.
    pub base: u64,
    /// Messages looked at: every page before it is indexed (if it is the user's or the agent's).
    pub done: u64,
    /// Its journal's files as of `done` (0: unknown), so that an unchanged conversation is not
    /// even opened at the next start.
    pub print: i64,
}

/// A run of rowids: page `i` of conversation `conv` is `start + i - first`.
#[derive(Clone, Copy, Debug)]
struct Span {
    start: i64,
    conv: i64,
    first: u64,
}

pub(super) struct Db {
    conn: Connection,
    /// Every span, by start (a few per conversation: one more each time another one was indexed
    /// in between).
    spans: Vec<Span>,
    /// The next rowid: the end of the last span.
    next: i64,
}

impl Db {
    /// Opens the index; one damaged or of another schema is made anew (empty: the indexer fills
    /// it from the journals). A file the system refuses for now is left as it is.
    pub fn open(path: &Path) -> Result<Db> {
        if let Some(dir) = path.parent()
            && let Err(e) = std::fs::create_dir_all(dir)
        {
            tracing::warn!("search index: creating {}: {e}", dir.display());
        }
        match Db::try_open(path) {
            Err(e) if e.broken() => {
                tracing::warn!("search index {}: {e}; made anew", path.display());
                remove(path);
                Db::try_open(path)
            }
            opened => opened,
        }
    }

    fn try_open(path: &Path) -> Result<Db> {
        let conn = Connection::open(path)?;
        conn.busy_timeout(Duration::from_secs(5))?;
        // A test never flushes to the disk itself (`saver::flushes`): no machine stops in one, and
        // each flush costs milliseconds (making the index flushes several times, a tidy once).
        let flushes = crate::saver::flushes();
        if !flushes {
            conn.execute_batch("PRAGMA synchronous = OFF")?;
        }
        let version: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        match version {
            0 => create(&conn)?,
            SCHEMA => {
                let check: String = conn.query_row("PRAGMA quick_check", [], |r| r.get(0))?;
                if check != "ok" {
                    return Err(DbError::Damaged(check));
                }
            }
            other => return Err(DbError::Schema(other)),
        }
        // A lost commit only leaves the index behind its journals: the next start catches up. The
        // log is folded into the file every megabyte and kept at most that long (4 MB by default,
        // mostly empty), emptied at rest. The words of a query are read by a table of its own,
        // in memory.
        let synchronous = if flushes { "NORMAL" } else { "OFF" };
        conn.execute_batch(&format!(
            "PRAGMA journal_mode = WAL; PRAGMA synchronous = {synchronous};
             PRAGMA wal_autocheckpoint = 256; PRAGMA journal_size_limit = 1048576;
             PRAGMA temp_store = MEMORY;
             CREATE VIRTUAL TABLE temp.typed USING fts5(t, {TOKENIZE});
             CREATE VIRTUAL TABLE temp.typed_words USING fts5vocab('typed', 'instance');"
        ))?;
        let spans = {
            let mut stmt = conn.prepare("SELECT start, conv, first FROM span ORDER BY start")?;
            let rows = stmt.query_map([], |r| {
                Ok(Span {
                    start: r.get(0)?,
                    conv: r.get(1)?,
                    first: r.get::<_, i64>(2)? as u64,
                })
            })?;
            rows.collect::<rusqlite::Result<Vec<Span>>>()?
        };
        let next = match spans.last() {
            Some(last) => {
                let done: i64 =
                    conn.query_row("SELECT done FROM conv WHERE no = ?1", [last.conv], |r| {
                        r.get(0)
                    })?;
                last.start + (done as u64).saturating_sub(last.first) as i64
            }
            None => 1,
        };
        Ok(Db { conn, spans, next })
    }

    pub fn conv(&self, id: &str) -> Result<Option<Conv>> {
        Ok(self
            .conn
            .query_row(
                "SELECT no, base, done, print FROM conv WHERE id = ?1",
                [id],
                |r| {
                    Ok(Conv {
                        no: r.get(0)?,
                        base: r.get::<_, i64>(1)? as u64,
                        done: r.get::<_, i64>(2)? as u64,
                        print: r.get(3)?,
                    })
                },
            )
            .optional()?)
    }

    pub fn add_conv(&self, id: &str, base: u64) -> Result<Conv> {
        self.conn.execute(
            "INSERT INTO conv(id, base, done, print) VALUES (?1, ?2, ?2, 0)",
            params![id, base as i64],
        )?;
        Ok(Conv {
            no: self.conn.last_insert_rowid(),
            base,
            done: base,
            print: 0,
        })
    }

    /// Indexes the pages of a conversation looked at from its mark to `done`, and moves the mark,
    /// in one transaction. Their rowids follow the last span if it is this conversation's, else
    /// a new span starts.
    pub fn index(
        &mut self,
        conv: &Conv,
        pages: &[(u64, String)],
        done: u64,
        print: i64,
    ) -> Result<()> {
        let looked = done.saturating_sub(conv.done);
        let follows = self.spans.last().is_some_and(|s| s.conv == conv.no);
        // Pages looked at without any to index need rowids only to keep a span going.
        let span = (looked > 0 && (follows || !pages.is_empty())).then_some(Span {
            start: self.next,
            conv: conv.no,
            first: conv.done,
        });
        let tx = self.conn.transaction()?;
        if let Some(s) = span.filter(|_| !follows) {
            tx.execute(
                "INSERT INTO span(start, conv, first) VALUES (?1, ?2, ?3)",
                params![s.start, s.conv, s.first as i64],
            )?;
        }
        {
            let mut insert = tx.prepare("INSERT INTO msg(rowid, text) VALUES (?1, ?2)")?;
            for (i, text) in pages {
                insert.execute(params![self.next + (i - conv.done) as i64, text])?;
            }
        }
        tx.execute(
            "UPDATE conv SET done = ?2, print = ?3 WHERE no = ?1",
            params![conv.no, done as i64, print],
        )?;
        tx.commit()?;
        if let Some(s) = span {
            if !follows {
                self.spans.push(s);
            }
            self.next += looked as i64;
        }
        Ok(())
    }

    /// A rowid's conversation number and page index.
    pub fn locate(&self, rowid: i64) -> Option<(i64, u64)> {
        let k = self
            .spans
            .partition_point(|s| s.start <= rowid)
            .checked_sub(1)?;
        let s = self.spans[k];
        Some((s.conv, s.first + (rowid - s.start) as u64))
    }

    /// The words of what was typed, as the index cut and folded them, in order, once each.
    pub fn words(&self, typed: &str) -> Result<Vec<String>> {
        self.conn.execute("DELETE FROM temp.typed", [])?;
        self.conn
            .execute("INSERT INTO temp.typed(t) VALUES (?1)", [typed])?;
        let mut stmt = self
            .conn
            .prepare("SELECT term FROM temp.typed_words ORDER BY offset")?;
        let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
        let mut words: Vec<String> = Vec::new();
        for w in rows {
            let w = w?;
            if !words.contains(&w) {
                words.push(w);
            }
        }
        Ok(words)
    }

    /// The rowids matching an FTS5 expression, `cap` at most: the last ones indexed.
    pub fn matches(&self, expr: &str, cap: usize) -> Result<Vec<i64>> {
        let mut stmt = self
            .conn
            .prepare("SELECT rowid FROM msg WHERE msg MATCH ?1 ORDER BY rowid DESC LIMIT ?2")?;
        let rows = stmt.query_map(params![expr, cap as i64], |r| r.get(0))?;
        Ok(rows.collect::<rusqlite::Result<Vec<i64>>>()?)
    }

    /// The rowids of conversation `conv`'s pages below page `below` (all of them: None), as
    /// ranges of rowids, from the spans kept in RAM.
    pub fn ranges(&self, conv: i64, below: Option<u64>) -> Vec<(i64, i64)> {
        let mut out = Vec::new();
        for (k, s) in self.spans.iter().enumerate() {
            if s.conv != conv {
                continue;
            }
            let end = self.spans.get(k + 1).map_or(self.next, |n| n.start);
            let end = match below {
                Some(b) if b <= s.first => continue,
                Some(b) => end.min(s.start + (b - s.first) as i64),
                None => end,
            };
            if end > s.start {
                out.push((s.start, end - 1));
            }
        }
        out
    }

    /// The rowids matching an FTS5 expression within the given ranges (inclusive), in order.
    pub fn matches_in(&self, expr: &str, ranges: &[(i64, i64)]) -> Result<Vec<i64>> {
        let mut stmt = self.conn.prepare(
            "SELECT rowid FROM msg WHERE msg MATCH ?1 AND rowid BETWEEN ?2 AND ?3 ORDER BY rowid",
        )?;
        let mut out = Vec::new();
        for &(a, b) in ranges {
            let rows = stmt.query_map(params![expr, a, b], |r| r.get(0))?;
            for r in rows {
                out.push(r?);
            }
        }
        Ok(out)
    }

    /// Every conversation's number, id and first own message.
    pub fn convs(&self) -> Result<Vec<(i64, String, u64)>> {
        let mut stmt = self.conn.prepare("SELECT no, id, base FROM conv")?;
        let rows = stmt.query_map([], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get::<_, i64>(2)? as u64))
        })?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    /// One step of merging the index's segments (maintenance at rest, docs/STORAGE.md §3.8):
    /// with `whole`, all of them into one (after a catch-up, an import: as small as the index
    /// gets); else only those that piled up, FTS5's merge with a positive count merging a level
    /// that holds its `usermerge` segments (four) or going on with a merge left half done, so
    /// that a rest after a few messages rarely writes the whole index again (only once its
    /// levels fill up to the top one). False once there is nothing to merge.
    pub fn merge_step(&self, whole: bool) -> Result<bool> {
        let before = self.conn.total_changes();
        let step = if whole { -MERGE_STEP } else { MERGE_STEP };
        self.conn
            .execute("INSERT INTO msg(msg, rank) VALUES ('merge', ?1)", [step])?;
        // FTS5 counts at least two changes when a merge did some work.
        Ok(self.conn.total_changes() >= before + 2)
    }

    /// Tests: the pages this connection wrote to the write-ahead log since it opened; None when
    /// SQLite does not say.
    #[cfg(test)]
    pub fn pages_written(&self) -> Option<u64> {
        let (mut now, mut high) = (0, 0);
        // SAFETY: the handle is this open connection's, alive as long as `self`; `Connection` is
        // not `Sync` and opened without SQLite's own mutex, so `&self` is the only use of it
        // meanwhile; the call only reads a counter into the two integers given.
        let said = unsafe {
            rusqlite::ffi::sqlite3_db_status(
                self.conn.handle(),
                rusqlite::ffi::SQLITE_DBSTATUS_CACHE_WRITE,
                &mut now,
                &mut high,
                0,
            )
        };
        (said == rusqlite::ffi::SQLITE_OK).then_some(now as u64)
    }

    /// Gives the free pages back to the file system and empties the write-ahead log.
    pub fn shrink(&self) -> Result<()> {
        let mut stmt = self.conn.prepare("PRAGMA incremental_vacuum")?;
        let mut rows = stmt.query([])?;
        // Each step frees a page.
        while rows.next()?.is_some() {}
        drop(rows);
        self.conn
            .query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))?;
        Ok(())
    }

    /// Bytes of the index on disk (its file and its write-ahead log), for reports.
    pub fn bytes(path: &Path) -> u64 {
        files(path)
            .iter()
            .filter_map(|p| std::fs::metadata(p).ok())
            .map(|m| m.len())
            .sum()
    }
}

/// A new index: its pages are given back as they free (`auto_vacuum`), which must be set before
/// any table.
fn create(conn: &Connection) -> Result<()> {
    conn.execute_batch(&format!(
        "PRAGMA page_size = 4096;
         PRAGMA auto_vacuum = INCREMENTAL;
         BEGIN;
         CREATE TABLE conv(
             no INTEGER PRIMARY KEY,
             id TEXT NOT NULL UNIQUE,
             base INTEGER NOT NULL,
             done INTEGER NOT NULL,
             print INTEGER NOT NULL
         );
         CREATE TABLE span(
             start INTEGER PRIMARY KEY,
             conv INTEGER NOT NULL,
             first INTEGER NOT NULL
         );
         CREATE VIRTUAL TABLE msg USING fts5(
             text, content='', columnsize=0, detail=none, {TOKENIZE}
         );
         PRAGMA user_version = {SCHEMA};
         COMMIT;"
    ))?;
    Ok(())
}

/// The index's files: itself, its write-ahead log and its shared memory.
fn files(path: &Path) -> [PathBuf; 3] {
    let with = |suffix: &str| {
        let mut p = path.as_os_str().to_owned();
        p.push(suffix);
        PathBuf::from(p)
    };
    [path.to_path_buf(), with("-wal"), with("-shm")]
}

/// Deletes the index's files (it is made anew from the journals).
pub(super) fn remove(path: &Path) {
    for p in files(path) {
        if let Err(e) = std::fs::remove_file(&p)
            && e.kind() != std::io::ErrorKind::NotFound
        {
            tracing::warn!("removing {}: {e}", p.display());
        }
    }
}
