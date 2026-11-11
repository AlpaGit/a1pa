//! Zed, read in its own database, as its source writes it (github.com/zed-industries/zed, read
//! 2026-11-09): `db/0-stable/db.sqlite` (or `0-preview`, `0-nightly`) under its data folder
//! (`crates/paths`, `crates/db`), in WAL mode. Each window's workspace keeps its folders
//! (`workspaces.paths`, one a line), the session it belongs to (`session_id`, emptied when its
//! window closes: `crates/workspace/src/multi_workspace.rs`), its panes and their items with the
//! active ones marked (`crates/workspace/src/persistence.rs`); an editor keeps its file and, when
//! it was not saved, its text (`editors.buffer_path`, `editors.contents`), and its selections as
//! byte offsets in that text, written 200 ms after they change (`editor_selections`,
//! `crates/editor`). Zed's text has `\n` line ends whatever the file's. Zed writes nothing there
//! when the user set it to start on an empty tab: then it has nothing to say.
//!
//! Read-only, only while Zed runs, a query each time the user asks; nothing is kept.

use std::path::{Path, PathBuf};
use std::time::SystemTime;

use rusqlite::{Connection, OpenFlags, params};

use super::{Range, Selection};

/// The editor's name, as a1pa says it.
pub const NAME: &str = "Zed";

/// The window of a running Zed whose folders meet the conversation's the deepest, else the one
/// it wrote last; what it shows is read only if it is the editor picked (`selection`).
pub struct Window {
    /// Its folders.
    pub roots: Vec<PathBuf>,
    /// When Zed last wrote its database.
    pub at: SystemTime,
    workspace: i64,
    /// Its active item, when that is an editor, and the editor's file.
    editor: Option<(i64, PathBuf)>,
}

/// Zed's database on this machine, if Zed ever ran: the channel written last.
pub fn database() -> Option<PathBuf> {
    let base = directories::BaseDirs::new()?;
    // Allocated: the data folder, once per gesture.
    let (data, app) = if cfg!(any(target_os = "linux", target_os = "freebsd")) {
        let data = std::env::var_os("FLATPAK_XDG_DATA_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| base.data_local_dir().to_path_buf());
        (data, "zed")
    } else {
        (base.data_local_dir().to_path_buf(), "Zed")
    };
    ["0-stable", "0-preview", "0-nightly"]
        .into_iter()
        // Allocated: three paths at most, once per gesture.
        .map(|channel| data.join(app).join("db").join(channel).join("db.sqlite"))
        .filter(|p| p.is_file())
        .max_by_key(|p| written(p))
}

/// When the database at `db` was last written: its journal's time, else its own.
fn written(db: &Path) -> SystemTime {
    let time = |p: &Path| p.metadata().and_then(|m| m.modified()).ok();
    time(&journal(db))
        .or_else(|| time(db))
        .unwrap_or(SystemTime::UNIX_EPOCH)
}

/// The journal of the database at `db` (`db.sqlite-wal`): there while Zed runs (SQLite removes
/// it when the last connection closes). Allocated: its path.
fn journal(db: &Path) -> PathBuf {
    let mut name = db.as_os_str().to_owned();
    name.push("-wal");
    PathBuf::from(name)
}

fn open(db: &Path) -> Option<Connection> {
    let conn = Connection::open_with_flags(
        db,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(|e| tracing::debug!("zed: {e}"))
    .ok()?;
    conn.busy_timeout(std::time::Duration::from_millis(200))
        .ok()?;
    Some(conn)
}

/// The window to read for a conversation working in `folders`. None: Zed does not run, has no
/// window open, or its database does not read.
pub fn window(db: &Path, folders: &[PathBuf]) -> Option<Window> {
    if !journal(db).is_file() {
        return None;
    }
    let conn = open(db)?;
    let mut window = shown(&conn, folders)
        .map_err(|e| tracing::debug!("zed: {e}"))
        .ok()??;
    window.at = written(db);
    Some(window)
}

/// What `window` shows: Some(None) for no file there, None when it cannot be read (the
/// database, or the file its selections are in).
pub fn selection(db: &Path, window: &Window) -> Option<Option<Selection>> {
    let Some((editor, file)) = &window.editor else {
        return Some(None);
    };
    let conn = open(db)?;
    let ranges = ranges(&conn, *editor, window.workspace, file)
        .map_err(|e| tracing::debug!("zed: {e}"))
        .ok()??;
    Some(Some(Selection {
        // Copied: the selection owns its file, the window stays for the ranking.
        file: file.clone(),
        ranges,
    }))
}

/// The active item of each open window's active pane, and the window picked among them.
fn shown(conn: &Connection, folders: &[PathBuf]) -> rusqlite::Result<Option<Window>> {
    let mut query = conn.prepare(
        "SELECT i.kind = 'Editor', e.item_id, i.workspace_id, w.paths, e.buffer_path
         FROM items i
         JOIN panes p ON p.pane_id = i.pane_id AND p.workspace_id = i.workspace_id
         JOIN workspaces w ON w.workspace_id = i.workspace_id
         LEFT JOIN editors e ON e.item_id = i.item_id AND e.workspace_id = i.workspace_id
         WHERE i.active = 1 AND p.active = 1 AND w.session_id IS NOT NULL
         ORDER BY w.timestamp DESC",
    )?;
    let mut rows = query.query([])?;
    let mut best: Option<(usize, Window)> = None;
    while let Some(r) = rows.next()? {
        // Allocated: the workspace's folders, a line each, for each open window.
        let paths: Option<String> = r.get(3)?;
        let roots = paths.as_deref().map(roots).unwrap_or_default();
        let score = super::score(&roots, folders);
        // The rows come latest first: a later one wins only by a deeper match.
        if best.as_ref().is_some_and(|(s, _)| *s >= score) {
            continue;
        }
        let is_editor: bool = r.get(0)?;
        let editor: Option<i64> = r.get(1)?;
        // Allocated: the editor's file, kept for the window picked.
        let file: Option<String> = r.get(4)?;
        let editor = match (is_editor, editor, file) {
            (true, Some(id), Some(f)) if !f.is_empty() => Some((id, PathBuf::from(f))),
            _ => None,
        };
        let workspace = r.get(2)?;
        best = Some((
            score,
            Window {
                roots,
                at: SystemTime::UNIX_EPOCH,
                workspace,
                editor,
            },
        ));
    }
    Ok(best.map(|(_, w)| w))
}

/// A workspace's folders as Zed writes them: one a line (a JSON array in a few older versions).
/// Allocated: the folders.
fn roots(paths: &str) -> Vec<PathBuf> {
    if let Ok(list) = serde_json::from_str::<Vec<String>>(paths) {
        return list.into_iter().map(PathBuf::from).collect();
    }
    paths
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(PathBuf::from)
        .collect()
}

/// The selected pieces of editor `editor`, in the text Zed kept for it, else in its file (as
/// Zed holds it, `as_zed_holds`). None: that text cannot be read; empty: a caret, nothing
/// selected.
fn ranges(
    conn: &Connection,
    editor: i64,
    workspace: i64,
    file: &Path,
) -> rusqlite::Result<Option<Vec<Range>>> {
    let mut query = conn.prepare(
        "SELECT start, end FROM editor_selections
         WHERE editor_id = ?1 AND workspace_id = ?2 ORDER BY start, end",
    )?;
    // Allocated: the editor's selections, a handful.
    let offsets: Vec<(usize, usize)> = query
        .query_map(params![editor, workspace], |r| {
            let (a, b): (i64, i64) = (r.get(0)?, r.get(1)?);
            let (a, b) = (a.max(0) as usize, b.max(0) as usize);
            Ok((a.min(b), a.max(b)))
        })?
        .collect::<rusqlite::Result<_>>()?;
    if offsets.iter().all(|(a, b)| a == b) {
        return Ok(Some(Vec::new()));
    }
    // Allocated: the text Zed kept for an editor not saved, if any.
    let kept: Option<String> = match conn.query_row(
        "SELECT contents FROM editors WHERE item_id = ?1 AND workspace_id = ?2",
        params![editor, workspace],
        |r| r.get(0),
    ) {
        Ok(kept) => kept,
        Err(rusqlite::Error::QueryReturnedNoRows) => None,
        Err(e) => return Err(e),
    };
    // Allocated: the editor's text, read once per gesture to cut its pieces out.
    let text = match kept {
        Some(text) => text,
        None => match std::fs::read_to_string(file) {
            Ok(text) => as_zed_holds(text),
            Err(e) => {
                tracing::debug!("zed: {}: {e}", file.display());
                return Ok(None);
            }
        },
    };
    Ok(Some(cut(&text, &offsets)))
}

/// A file's text as Zed holds it in its editor: `\n` line ends, no byte order mark.
/// Allocated: a new text only where it had either.
pub(crate) fn as_zed_holds(text: String) -> String {
    let text = match text.strip_prefix('\u{feff}') {
        Some(rest) => rest.to_string(),
        None => text,
    };
    if text.contains('\r') {
        text.replace("\r\n", "\n")
    } else {
        text
    }
}

/// The pieces of `text` between each pair of byte offsets (an empty pair is a caret, left out),
/// with their lines. An offset past the end or inside a character is brought back to one.
pub(crate) fn cut(text: &str, offsets: &[(usize, usize)]) -> Vec<Range> {
    let at = |mut i: usize| {
        i = i.min(text.len());
        while !text.is_char_boundary(i) {
            i -= 1;
        }
        i
    };
    let line = |i: usize| text[..i].bytes().filter(|b| *b == b'\n').count() as u32 + 1;
    offsets
        .iter()
        .map(|&(a, b)| (at(a), at(b)))
        .filter(|(a, b)| a < b)
        .map(|(a, b)| {
            let first = line(a);
            // A piece that ends at the very start of a line stops on the line before it.
            let last = line(b) - u32::from(text[..b].ends_with('\n') && line(b) > first);
            Range {
                first,
                last,
                // Allocated: the piece, joined as its own file.
                text: text[a..b].to_string(),
            }
        })
        .collect()
}
