//! Antigravity's databases, only read: where they are, how each is opened without disturbing
//! Antigravity (`open`), how far each goes, the titles Antigravity gave its conversations.

use std::collections::HashMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::SystemTime;

use rusqlite::types::ValueRef;
use rusqlite::{Connection, OpenFlags};

use super::super::Problem;

/// The folders under `~/.gemini` holding conversations: the app's, then its CLI's.
const ROOTS: [&str; 2] = ["antigravity", "antigravity-cli"];

/// The step statuses (`CortexStepStatus`) of a step still being made, as SQL: unspecified,
/// pending, running, generating, waiting, queued. The others have ended (done, cleared down to
/// what it keeps, canceled, failed, interrupted), but for 4, a step Antigravity discarded.
macro_rules! unfinished {
    () => {
        "(0, 1, 2, 8, 9, 11)"
    };
}
pub(super) use unfinished;

/// `home/.gemini/<root>/<leaf>`, in one allocation sized for its parts.
fn under(home: &Path, root: &str, leaf: &str) -> PathBuf {
    let size = home.as_os_str().len() + ".gemini".len() + root.len() + leaf.len() + 3;
    let mut path = PathBuf::with_capacity(size);
    path.push(home);
    path.push(".gemini");
    path.push(root);
    path.push(leaf);
    path
}

/// The folders of conversations under a home (a path each, built once per look at them).
pub(crate) fn folders(home: &Path) -> impl Iterator<Item = PathBuf> + '_ {
    ROOTS.iter().map(move |r| under(home, r, "conversations"))
}

/// A file beside a database: its WAL, its shared memory (a path built per look, in one
/// allocation).
fn beside(path: &Path, suffix: &str) -> PathBuf {
    let mut name = OsString::with_capacity(path.as_os_str().len() + suffix.len());
    name.push(path);
    name.push(suffix);
    PathBuf::from(name)
}

/// A path as an SQLite address: `/` separators, and what the address would read otherwise
/// (`%`, `?`, `#`) escaped.
fn address(path: &Path, query: &str) -> String {
    let text = path.to_string_lossy();
    let text = text.strip_prefix(r"\\?\").unwrap_or(&text);
    // Allocated: the address, once per opening.
    let mut out = String::with_capacity(text.len() + query.len() + 16);
    out.push_str(if text.starts_with(['/', '\\']) {
        "file://"
    } else {
        "file:///"
    });
    for c in text.chars() {
        match c {
            '\\' => out.push('/'),
            '%' => out.push_str("%25"),
            '?' => out.push_str("%3f"),
            '#' => out.push_str("%23"),
            c => out.push(c),
        }
    }
    out.push('?');
    out.push_str(query);
    out
}

/// A failure of SQLite on a database, in the import's words.
pub(super) fn failed(path: &Path) -> impl Fn(rusqlite::Error) -> Problem + '_ {
    // Allocated: the words of a failure, once.
    move |e| Problem::Unreadable(format!("{}: {e}", path.display()))
}

/// What a database's files look like: the file's size and last change, its WAL's size, whether
/// its shared memory is there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Files {
    db: Option<(u64, Option<SystemTime>)>,
    wal: Option<u64>,
    shm: bool,
}

fn files(path: &Path) -> Files {
    let db = std::fs::metadata(path)
        .ok()
        .map(|m| (m.len(), m.modified().ok()));
    Files {
        db,
        wal: std::fs::metadata(beside(path, "-wal"))
            .ok()
            .map(|m| m.len()),
        shm: beside(path, "-shm").is_file(),
    }
}

/// A copy of a database and its WAL in the system's temporary folder, removed with its folder
/// once read.
struct Copied(PathBuf);

impl Drop for Copied {
    fn drop(&mut self) {
        if let Err(e) = std::fs::remove_dir_all(&self.0) {
            tracing::debug!("import: removing {}: {e}", self.0.display());
        }
    }
}

/// Copies a database and its WAL (Antigravity no longer has it open: nothing moves them).
fn copy(path: &Path) -> std::io::Result<(Copied, PathBuf)> {
    static N: AtomicU64 = AtomicU64::new(0);
    let n = N.fetch_add(1, Ordering::Relaxed);
    // Allocated: a folder of its own, once per conversation copied (rare).
    let dir = std::env::temp_dir().join(format!("a1pa-agy-{}-{n}", std::process::id()));
    std::fs::create_dir_all(&dir)?;
    // Held from here: the folder goes even if a copy fails.
    let held = Copied(dir);
    let to = held.0.join("c.db");
    std::fs::copy(path, &to)?;
    std::fs::copy(beside(path, "-wal"), beside(&to, "-wal"))?;
    Ok((held, to))
}

/// A database open for reading.
pub(super) struct Db {
    pub conn: Connection,
    /// Read alone, without a lock: right only while its files stay as they were then.
    alone: Option<Files>,
    /// The copy read, removed once the connection is closed (fields drop in their order).
    _copy: Option<Copied>,
}

impl Db {
    /// Whether what was read since the opening holds: always through the WAL or from a copy;
    /// read alone, while nothing moved (no writer came: no WAL grew, no shared memory appeared,
    /// the file did not change).
    pub fn holds(&self, path: &Path) -> bool {
        self.alone.is_none_or(|was| files(path) == was)
    }
}

/// A database of Antigravity's, only read, while Antigravity may write it.
/// - Its WAL and its shared memory there: Antigravity has it open (or was cut short). It is read
///   through them, the newest steps being in the WAL, the shared memory only read. In the few
///   microseconds where Antigravity closes it between this look and the opening, SQLite makes an
///   empty WAL and shared memory again: harmless to Antigravity, and accepted.
/// - A WAL holding frames, without its shared memory: nobody has it open, but its newest steps
///   are in that WAL, and SQLite would make a shared memory beside it, even for a reader. The
///   database and its WAL are copied, and the copy is read.
/// - Else the file holds everything: it is read alone (`immutable`: no lock, no file beside it),
///   which holds only while nobody starts writing it meanwhile (`Db::holds`).
pub(super) fn open(path: &Path) -> Result<Db, Problem> {
    let was = files(path);
    let flags = OpenFlags::SQLITE_OPEN_READ_ONLY
        | OpenFlags::SQLITE_OPEN_URI
        | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let sql = failed(path);
    if was.wal.is_some() && was.shm {
        let conn = Connection::open_with_flags(address(path, "mode=ro&readonly_shm=1"), flags)
            .map_err(sql)?;
        return Ok(Db {
            conn,
            alone: None,
            _copy: None,
        });
    }
    if was.wal.is_some_and(|len| len > 0) {
        // Allocated: the words of a failure, once.
        let io = |e: std::io::Error| Problem::Unreadable(format!("{}: {e}", path.display()));
        let (copied, to) = copy(path).map_err(io)?;
        let conn = Connection::open_with_flags(address(&to, "mode=ro"), flags).map_err(sql)?;
        return Ok(Db {
            conn,
            alone: None,
            _copy: Some(copied),
        });
    }
    let conn = Connection::open_with_flags(address(path, "immutable=1"), flags).map_err(sql)?;
    Ok(Db {
        conn,
        alone: Some(was),
        _copy: None,
    })
}

/// What changes when a conversation does (its database's and its WAL's sizes and dates, mixed),
/// and its last change.
pub(crate) fn stamp(path: &Path) -> (u64, SystemTime) {
    use std::hash::{Hash, Hasher};
    let mut mix = std::hash::DefaultHasher::new();
    let mut last = SystemTime::UNIX_EPOCH;
    for file in [path, beside(path, "-wal").as_path()] {
        let meta = std::fs::metadata(file).ok();
        let modified = meta.as_ref().and_then(|m| m.modified().ok());
        (meta.map(|m| m.len()), modified).hash(&mut mix);
        last = last.max(modified.unwrap_or(SystemTime::UNIX_EPOCH));
    }
    (mix.finish(), last)
}

/// A step's index as a place in the conversation (SQLite's integers are signed; an index never
/// is below 0).
pub(super) fn place(row: &rusqlite::Row<'_>, k: usize) -> rusqlite::Result<u64> {
    let v: i64 = row.get(k)?;
    u64::try_from(v).map_err(|_| rusqlite::Error::IntegralValueOutOfRange(k, v))
}

/// How far an open conversation goes: the index after its last finished step. The steps after
/// it are all still being made: the conversation is up to date while they are, and grows once
/// one of them is finished (in place: its index does not change).
pub(super) fn reach(conn: &Connection) -> rusqlite::Result<u64> {
    conn.query_row(
        concat!(
            "SELECT COALESCE(MAX(idx) + 1, 0) FROM (SELECT idx FROM steps WHERE status NOT IN ",
            unfinished!(),
            " ORDER BY idx DESC LIMIT 1)"
        ),
        [],
        |r| place(r, 0),
    )
}

/// How far a conversation goes (`reach`).
pub(crate) fn len(path: &Path) -> Result<u64, Problem> {
    reach(&open(path)?.conn).map_err(failed(path))
}

/// The older conversations Antigravity keeps encrypted, which no import reads.
pub(crate) fn locked(home: &Path) -> usize {
    folders(home)
        .flat_map(|dir| std::fs::read_dir(dir).into_iter().flatten().flatten())
        .filter(|e| e.path().extension().is_some_and(|x| x == "pb"))
        .count()
}

/// The titles Antigravity gave its conversations, by id (its `conversation_summaries.db` beside
/// each folder of conversations). Most of the CLI's have none: they take the user's first words.
pub(crate) fn titles(home: &Path) -> HashMap<String, String> {
    // Allocated: the titles of one import or one look at the list, a few hundred short texts.
    let mut out = HashMap::new();
    for root in ROOTS {
        let path = under(home, root, "conversation_summaries.db");
        if !path.is_file() {
            continue;
        }
        let sql = failed(&path);
        let read = open(&path).and_then(|db| {
            let mut q = db
                .conn
                .prepare(
                    "SELECT conversation_id, title FROM conversation_summaries WHERE title <> ''",
                )
                .map_err(&sql)?;
            let mut rows = q.query([]).map_err(&sql)?;
            while let Some(row) = rows.next().map_err(&sql)? {
                // A row without an id (the table allows one) names no conversation.
                if let Some(id) = row.get::<_, Option<String>>(0).map_err(&sql)? {
                    out.insert(id, row.get(1).map_err(&sql)?);
                }
            }
            Ok(())
        });
        if let Err(e) = read {
            tracing::debug!("import: Antigravity's titles: {e:?}");
        }
    }
    out
}

/// A blob (or a text) of a row; nothing for another type.
pub(super) fn blob(v: ValueRef<'_>) -> &[u8] {
    match v {
        ValueRef::Blob(b) | ValueRef::Text(b) => b,
        _ => &[],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_is_an_address_sqlite_reads_as_it() {
        assert_eq!(
            address(Path::new(r"C:\Users\me\a#1%.db"), "immutable=1"),
            "file:///C:/Users/me/a%231%25.db?immutable=1"
        );
        assert_eq!(
            address(Path::new("/home/me/a.db"), "immutable=1"),
            "file:///home/me/a.db?immutable=1"
        );
    }
}
