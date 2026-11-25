//! agy's own list of its sessions (`conversation_summaries.db` in its folder: a title, a preview,
//! the steps, for its history), from which a1pa takes the sessions it forgets. Their files go
//! (`antigravity::remove`), and their summaries went on piling up without them.
//!
//! agy keeps the list in SQLite in WAL mode while it runs: a1pa writes to it like any other
//! connection, waiting on agy's lock (`WAIT`), one row at a time, and only for a session whose
//! files are gone, which no agy runs any more. A1pa never creates the database, nor changes
//! anything else in it.

use std::path::Path;
use std::time::Duration;

use rusqlite::{Connection, OpenFlags};

/// The database, in the folder agy keeps its sessions in.
const FILE: &str = "conversation_summaries.db";

/// How long a write waits on agy's own lock (its writes take a few milliseconds).
const WAIT: Duration = Duration::from_secs(2);

/// Summaries changed this recently may be a session agy is still opening: never swept.
const SETTLED: &str = "-10 minutes";

/// agy's database in `dir`, when there is one.
fn open(dir: &Path) -> Option<Connection> {
    let path = dir.join("antigravity-cli").join(FILE);
    let flags = OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let db = match Connection::open_with_flags(&path, flags) {
        Ok(db) => db,
        Err(e) => {
            if path.exists() {
                tracing::debug!("agy: opening its summaries: {e}");
            }
            return None;
        }
    };
    db.busy_timeout(WAIT).ok()?;
    Some(db)
}

/// Session `id` is forgotten, its files gone: its summary goes too (blocking). What a lock held
/// too long keeps is swept by the next process (`sweep`).
pub(super) fn forget(dir: &Path, id: &str) {
    let Some(db) = open(dir) else {
        return;
    };
    let gone = db.execute(
        "DELETE FROM conversation_summaries WHERE conversation_id = ?1",
        [id],
    );
    if let Err(e) = gone {
        tracing::debug!("agy: forgetting a session's summary: {e}");
    }
}

/// Once per process and folder (blocking): the summaries of sessions a1pa forgot before they
/// went with them. Only sessions of a1pa's folder whose files are all gone (an id of agy's
/// own, `antigravity::kept`), settled for a while: a live session, or one kept for a
/// conversation, keeps its database, hence its summary.
pub(super) fn sweep(dir: &Path) {
    let Some(db) = open(dir) else {
        return;
    };
    let query = "SELECT conversation_id FROM conversation_summaries \
                 WHERE julianday(last_modified_time) < julianday('now', ?1)";
    // Owned: the ids read before any is deleted (a statement still reading would hold the
    // lock); a few dozen at most, once per process.
    let ids: Vec<String> = match db.prepare(query).and_then(|mut q| {
        q.query_map([SETTLED], |row| row.get(0))?
            .collect::<Result<_, _>>()
    }) {
        Ok(ids) => ids,
        Err(e) => {
            tracing::debug!("agy: reading its summaries: {e}");
            return;
        }
    };
    // Its database and SQLite's side files, the first four of its paths, all gone.
    let forgotten = ids.iter().filter(|id| {
        super::antigravity::kept(dir, id)
            .is_some_and(|paths| !paths[..4].iter().any(|p| p.exists()))
    });
    let mut swept = 0;
    for id in forgotten {
        match db.execute(
            "DELETE FROM conversation_summaries WHERE conversation_id = ?1",
            [id],
        ) {
            Ok(n) => swept += n,
            Err(e) => {
                tracing::debug!("agy: sweeping a session's summary: {e}");
                return;
            }
        }
    }
    if swept > 0 {
        tracing::debug!("agy: {swept} summaries of forgotten sessions removed");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// agy's table, as agy 1.5.17 creates it.
    const TABLE: &str = "CREATE TABLE `conversation_summaries` (`conversation_id` text,`title` \
        text NOT NULL DEFAULT \"\",`preview` text NOT NULL DEFAULT \"\",`step_count` integer NOT \
        NULL DEFAULT 0,`last_modified_time` datetime NOT NULL,`workspace_uris` text NOT NULL,\
        `status` text NOT NULL DEFAULT \"\",`source` text NOT NULL DEFAULT \"\",`project_id` \
        text NOT NULL DEFAULT \"\",`agent_name` text NOT NULL DEFAULT \"\",\
        `parent_conversation_id` text NOT NULL DEFAULT \"\",`nesting_depth` integer NOT NULL \
        DEFAULT 0,`battle_id` text NOT NULL DEFAULT \"\",`winning_conversation_id` text NOT \
        NULL DEFAULT \"\",`not_fully_idle` numeric NOT NULL DEFAULT false,`killed` numeric NOT \
        NULL DEFAULT false,`last_user_input_time` datetime NOT NULL,\
        `last_user_input_step_index` integer NOT NULL DEFAULT -1,`app_data_dir` text NOT NULL \
        DEFAULT \"\",`raw_summary` blob,`group_id` text NOT NULL DEFAULT \"\",PRIMARY KEY \
        (`conversation_id`))";

    #[test]
    fn a_forgotten_sessions_summary_goes_and_nothing_else() {
        let dir = tempfile::tempdir().unwrap();
        let dir = dir.path();
        let app = dir.join("antigravity-cli");
        std::fs::create_dir_all(app.join("conversations")).unwrap();
        let path = app.join(FILE);
        let agy = Connection::open(&path).unwrap();
        agy.pragma_update(None, "journal_mode", "wal").unwrap();
        agy.execute(TABLE, []).unwrap();
        // agy's own way of writing a time, long ago.
        let old = "2020-11-25 14:46:28.3422968+00:00";
        let ids = [
            ("d05d5b63-4b50-4ac3-811b-4b027b8af0c1", old), // forgotten earlier: swept
            ("d05d5b63-4b50-4ac3-811b-4b027b8af0c2", old), // its database is there: kept
            (
                "d05d5b63-4b50-4ac3-811b-4b027b8af0c3",
                "2999-01-01 00:00:00+00:00",
            ), // just opened
            ("not-a-session-of-agy", old),                 // not an id of agy's: kept
            ("d05d5b63-4b50-4ac3-811b-4b027b8af0c5", old), // forgotten now
        ];
        for (id, at) in ids {
            agy.execute(
                "INSERT INTO conversation_summaries (conversation_id, last_modified_time, \
                 workspace_uris, last_user_input_time) VALUES (?1, ?2, '', ?2)",
                [id, at],
            )
            .unwrap();
        }
        std::fs::write(
            app.join("conversations").join(format!("{}.db", ids[1].0)),
            "",
        )
        .unwrap();
        // agy running: a read under way in its own connection does not stop a1pa's writes.
        agy.execute_batch("BEGIN").unwrap();
        let read: i64 = agy
            .query_row("SELECT count(*) FROM conversation_summaries", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(read, 5);
        forget(dir, ids[4].0);
        sweep(dir);
        agy.execute_batch("COMMIT").unwrap();
        let mut left: Vec<String> = agy
            .prepare("SELECT conversation_id FROM conversation_summaries")
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .map(Result::unwrap)
            .collect();
        left.sort();
        assert_eq!(left, [ids[1].0, ids[2].0, ids[3].0]);
    }
}
