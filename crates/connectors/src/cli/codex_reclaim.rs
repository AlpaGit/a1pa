//! The room Codex keeps in its databases (docs/STORAGE.md §8): a thread deleted leaves its pages
//! free in Codex's thread history (`thread_history_1.sqlite`, about a gigabyte an account), and
//! Codex gives them back to the disk only by its own upkeep. a1pa gives them back in the ChatGPT
//! account folders it keeps, once a pass of its upkeep, only while nothing uses the folder:
//!
//! - no turn of a1pa's runs on the account (`Account::idle`) and a1pa is not leaving, Codex's own
//!   upkeep of its databases is not at work (its `.sqlite-maintenance.lock`, held the whole
//!   time), no process holds one of the folder's databases open (`platform::held_open`), and the
//!   database's journal (`-wal`) is empty: what a Codex that died left there is Codex's to take
//!   back, never a1pa's. All looked at again before each hold of a database's lock;
//! - SQLite's exclusive lock taken, without waiting, before anything is written: a database in
//!   use stays as it is, silently, until the next pass;
//! - only a database in incremental auto-vacuum (Codex's are), by `incremental_vacuum`: the pages
//!   at its end moved into free ones, the file cut at the checkpoint that closes each hold.
//!   Neither its schema nor its settings change. A full `VACUUM` is never made: it rewrites the
//!   whole file, with twice its room on the disk, under a lock held for minutes;
//! - only when the free room is worth it: `WORTH`, or a quarter of the file (`FLOOR` at least);
//! - `CHUNK` at a time, the lock let go between two: a Codex that comes waits a moment at most,
//!   and the journal never holds more than a chunk's pages.

use std::fs::File;
use std::path::{Path, PathBuf};
use std::time::Duration;

use rusqlite::{Connection, OpenFlags};

use crate::platform;

/// Free room worth giving back on its own, whatever the file's size.
const WORTH: u64 = 64 << 20;
/// Below this, a quarter of the file free is not worth a write either.
const FLOOR: u64 = 1 << 20;
/// The room given back under one hold of a database's lock. Measured on a copy of a real
/// thread history of 1.67 GB with 0.96 GB free, on a roomy data disk: 8 MiB a hold took 0.54 s
/// on average and 1.65 s at most (64 MiB: up to 18.7 s, longer than a Codex waits on a lock),
/// 61 s in all. Halved for the nearly full system disk the account folders live on.
const CHUNK: u64 = 4 << 20;
/// Codex's lock over the upkeep of its databases.
const MAINTENANCE: &str = ".sqlite-maintenance.lock";
/// SQLite's `auto_vacuum` for incremental.
const INCREMENTAL: i64 = 2;

/// The bytes given back to the disk by the databases of Codex's folder `dir`, while `idle` says
/// no turn of a1pa's runs on its account and a1pa is not leaving. Blocking.
pub(super) fn reclaim(dir: &Path, idle: &dyn Fn() -> bool) -> u64 {
    if !idle() {
        return 0;
    }
    // Held to the end: Codex's upkeep and this one never run together. No such file: Codex has
    // no upkeep to wait for (never made here: the folder is Codex's).
    let _upkeep = match File::open(dir.join(MAINTENANCE)) {
        Ok(lock) if lock.try_lock().is_ok() => Some(lock),
        Ok(_) => return 0,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => {
            tracing::debug!("codex: its databases' upkeep lock: {e}");
            return 0;
        }
    };
    let Ok(entries) = std::fs::read_dir(dir) else {
        return 0;
    };
    // Allocated: the folder's databases, a handful, listed once a pass. A link is never
    // followed: a database the folder links to (the user's own) is not the account's.
    let dbs: Vec<PathBuf> = entries
        .flatten()
        .filter(|e| {
            e.file_type().is_ok_and(|t| t.is_file())
                && Path::new(&e.file_name()).extension() == Some("sqlite".as_ref())
        })
        .map(|e| e.path())
        .collect();
    let free = || idle() && !dbs.iter().any(|db| platform::held_open(db));
    dbs.iter().map(|db| shrink(db, CHUNK, &free)).sum()
}

/// The bytes database `path` gave back, `chunk` bytes a hold, each hold once `free` says
/// nothing uses its folder.
fn shrink(path: &Path, chunk: u64, free: &dyn Fn() -> bool) -> u64 {
    // Allocated: the journal's name, once a database.
    let mut wal = path.as_os_str().to_owned();
    wal.push("-wal");
    let bytes = || len(path) + len(Path::new(&wal));
    let before = bytes();
    let mut first = true;
    while free() && len(Path::new(&wal)) == 0 {
        match hold(path, chunk, first) {
            Ok(true) => first = false,
            Ok(false) => break,
            // Busy (in use), or gone: it stays for the next pass.
            Err(e) => {
                tracing::debug!("codex: {}: its free pages stay: {e}", path.display());
                break;
            }
        }
    }
    before.saturating_sub(bytes())
}

/// One hold of database `path`'s exclusive lock: up to `chunk` bytes of its free pages given
/// back, the file cut as it closes. Whether free pages are left to give back. `first`: whether
/// its free room is weighed first.
fn hold(path: &Path, chunk: u64, first: bool) -> rusqlite::Result<bool> {
    let flags = OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let db = Connection::open_with_flags(path, flags)?;
    db.busy_timeout(Duration::ZERO)?;
    // The connection's own mode, never written in the file: the exclusive lock is taken at the
    // first read below, or the read fails at once, and kept until the connection closes.
    db.pragma_update(None, "locking_mode", "EXCLUSIVE")?;
    // SQLite's own bounds: a page of 64 KiB at most, 2^32 - 2 pages at most.
    let (mode, size, pages, free): (i64, u32, u32, u32) = db.query_row(
        "SELECT auto_vacuum, page_size, page_count, freelist_count \
         FROM pragma_auto_vacuum, pragma_page_size, pragma_page_count, pragma_freelist_count",
        [],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
    )?;
    let (size, pages, free) = (u64::from(size), u64::from(pages), u64::from(free));
    if mode != INCREMENTAL || free == 0 || (first && !worth(free * size, pages * size)) {
        return Ok(false);
    }
    let n = (chunk / size.max(1)).clamp(1, free);
    // Allocated: the statement's words, once a hold.
    let mut stmt = db.prepare(&format!("PRAGMA incremental_vacuum({n})"))?;
    // A row for each page freed: stepped to the end.
    let mut rows = stmt.query([])?;
    while rows.next()?.is_some() {}
    drop(rows);
    drop(stmt);
    // Closed: the journal written back into the file, which is cut to its pages, then removed.
    db.close().map_err(|(_, e)| e)?;
    Ok(free > n)
}

/// Whether `free` bytes of a file of `total` are worth giving back.
fn worth(free: u64, total: u64) -> bool {
    free >= WORTH || (free >= FLOOR && free.saturating_mul(4) >= total)
}

/// A file's length, none counting as empty (a journal not there).
fn len(path: &Path) -> u64 {
    std::fs::metadata(path).map_or(0, |m| m.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROW: usize = 8 << 10;

    /// A database as Codex keeps one: incremental auto-vacuum, a journal, `rows` rows of 8 KiB,
    /// then `deleted` of them deleted (their pages left free).
    fn codex_db(path: &Path, rows: usize, deleted: usize) {
        let db = Connection::open(path).unwrap();
        db.execute_batch(
            "PRAGMA auto_vacuum = INCREMENTAL; PRAGMA journal_mode = WAL; \
             CREATE TABLE items (id INTEGER PRIMARY KEY, body BLOB);",
        )
        .unwrap();
        let tx = db.unchecked_transaction().unwrap();
        for id in 0..rows {
            tx.execute(
                "INSERT INTO items VALUES (?1, zeroblob(?2))",
                (id as i64, ROW as i64),
            )
            .unwrap();
        }
        tx.commit().unwrap();
        db.execute("DELETE FROM items WHERE id < ?1", [deleted as i64])
            .unwrap();
    }

    /// Free pages, rows, auto-vacuum and journal mode of the database, read as Codex would.
    fn read(path: &Path) -> (i64, i64, i64, String) {
        let db = Connection::open(path).unwrap();
        db.query_row(
            "SELECT freelist_count, (SELECT count(*) FROM items), auto_vacuum, journal_mode \
             FROM pragma_freelist_count, pragma_auto_vacuum, pragma_journal_mode",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .unwrap()
    }

    fn bytes(path: &Path) -> u64 {
        let mut wal = path.as_os_str().to_owned();
        wal.push("-wal");
        len(path) + len(Path::new(&wal))
    }

    /// The free room goes back to the disk only once nothing uses the folder: an a1pa call on
    /// the account, Codex's upkeep or another connection on the database keep it, and the next
    /// pass gives it back, the database's rows and settings as they were.
    #[test]
    fn the_room_goes_back_once_nothing_uses_the_folder() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("thread_history_1.sqlite");
        codex_db(&path, 400, 300);
        let full = bytes(&path);

        assert_eq!(reclaim(dir.path(), &|| false), 0);

        let upkeep = dir.path().join(MAINTENANCE);
        std::fs::write(&upkeep, b"").unwrap();
        let codex = File::open(&upkeep).unwrap();
        codex.lock().unwrap();
        assert_eq!(reclaim(dir.path(), &|| true), 0);
        drop(codex);

        let open = Connection::open(&path).unwrap();
        open.query_row("SELECT count(*) FROM items", [], |r| r.get::<_, i64>(0))
            .unwrap();
        assert_eq!(reclaim(dir.path(), &|| true), 0);
        assert_eq!(bytes(&path), full);
        drop(open);

        let given = reclaim(dir.path(), &|| true);
        assert_eq!(given, full - bytes(&path));
        assert!(given >= 300 * ROW as u64, "{given} bytes given back");
        assert_eq!(read(&path), (0, 100, INCREMENTAL, "wal".into()));
    }

    /// A journal a Codex that died left, with rows it committed, stays for Codex to take back:
    /// the pass gives nothing back and every row is there once a connection opens it; the next
    /// pass, the journal written back, gives the room back.
    #[test]
    fn a_journal_left_by_a_dead_codex_stays_for_codex() {
        let dir = tempfile::tempdir().unwrap();
        let live = dir.path().join("live.db");
        codex_db(&live, 400, 300);
        let codex = Connection::open(&live).unwrap();
        codex
            .execute_batch(
                "PRAGMA wal_autocheckpoint = 0; \
                 INSERT INTO items VALUES (1000, zeroblob(8192)), (1001, zeroblob(8192));",
            )
            .unwrap();
        // The files as the dead Codex left them: the journal never written back.
        let left = tempfile::tempdir().unwrap();
        let path = left.path().join("thread_history_1.sqlite");
        std::fs::write(&path, std::fs::read(&live).unwrap()).unwrap();
        let wal = left.path().join("thread_history_1.sqlite-wal");
        std::fs::write(&wal, std::fs::read(dir.path().join("live.db-wal")).unwrap()).unwrap();
        drop(codex);
        assert!(len(&wal) > 0);

        assert_eq!(reclaim(left.path(), &|| true), 0);
        assert!(len(&wal) > 0);
        assert_eq!(read(&path).1, 102);
        assert!(reclaim(left.path(), &|| true) >= 290 * ROW as u64);
        assert_eq!(read(&path), (0, 102, INCREMENTAL, "wal".into()));
    }

    /// A little free room, under a quarter of the file and the floor, stays.
    #[test]
    fn a_little_free_room_stays() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("state_5.sqlite");
        codex_db(&path, 200, 10);
        let full = bytes(&path);
        assert_eq!(reclaim(dir.path(), &|| true), 0);
        assert_eq!(bytes(&path), full);
    }

    /// Chunk by chunk, each under its own hold, and a lock SQLite finds taken stops it with
    /// nothing written: nothing else needs to tell.
    #[test]
    fn chunks_go_one_hold_at_a_time_and_a_taken_lock_stops_them() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("thread_history_1.sqlite");
        codex_db(&path, 400, 300);
        let full = bytes(&path);

        let open = Connection::open(&path).unwrap();
        open.query_row("SELECT count(*) FROM items", [], |r| r.get::<_, i64>(0))
            .unwrap();
        assert_eq!(shrink(&path, 64 << 10, &|| true), 0);
        drop(open);
        assert_eq!(bytes(&path), full);

        let holds = std::cell::Cell::new(0);
        let given = shrink(&path, 256 << 10, &|| {
            holds.set(holds.get() + 1);
            true
        });
        assert!(given >= 300 * ROW as u64, "{given} bytes given back");
        assert!(holds.get() > 8, "{} holds", holds.get());
        assert_eq!(read(&path).0, 0);
    }
}
