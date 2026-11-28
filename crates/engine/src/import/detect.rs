//! What this computer holds: each local source's conversations, and which of them are imported
//! with nothing new since. Looking costs a folder listing and file sizes, never a read of the
//! logs (a compressed archive is measured once, an Antigravity database counted once as long as
//! it does not change).

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use super::write::Known;
use super::{Origin, Problem, SourceView, antigravity, codex, jsonl, logs};

/// A source conversation on this computer.
#[derive(Clone, Debug)]
pub(crate) struct Unit {
    pub origin: Origin,
    pub key: String,
    /// Its log, its database (Antigravity), or (JSONL memory) its folder.
    pub path: PathBuf,
    /// How far it goes: the bytes of a log's text, the index after an Antigravity conversation's
    /// last finished step (0 while the import does not know it: `units`; `UNREAD` when it could
    /// not be measured), the records of a JSONL memory.
    pub len: u64,
    pub modified: SystemTime,
}

/// The length of an Antigravity conversation the import knows but could not measure now (its
/// database busy, or failing): beyond any place read, so the import tries it, and says why it
/// fails if it does.
pub(crate) const UNREAD: u64 = u64::MAX;

/// An Antigravity conversation's length (`antigravity::len`), kept by path while its files keep
/// their stamp.
pub(crate) fn agy_len(path: &Path, stamp: u64, measured: &mut Measured) -> u64 {
    if let Some(&(s, len)) = measured.get(path)
        && s == stamp
    {
        return len;
    }
    match antigravity::len(path) {
        Ok(len) => {
            // Copied: the measure is kept by path for the next look.
            measured.insert(path.to_path_buf(), (stamp, len));
            len
        }
        Err(e) => {
            tracing::debug!("import: {e:?}");
            UNREAD
        }
    }
}

/// Where each local source keeps its conversations, under a home folder.
pub(crate) fn place(home: &Path, origin: Origin) -> PathBuf {
    match origin {
        Origin::ClaudeCode => home.join(".claude").join("projects"),
        Origin::Codex => home.join(".codex"),
        // Its app's and its CLI's folders are under it (`antigravity::folders`).
        Origin::Antigravity => home.join(".gemini"),
        _ => home.join(".unii").join("projects"),
    }
}

fn modified(path: &Path) -> SystemTime {
    fs::metadata(path)
        .and_then(|m| m.modified())
        .unwrap_or(SystemTime::UNIX_EPOCH)
}

fn files(dir: &Path, keep: impl Fn(&str) -> bool) -> Vec<PathBuf> {
    fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_file() && p.file_name().and_then(|n| n.to_str()).is_some_and(&keep))
        .collect()
}

pub(crate) fn dirs(dir: &Path) -> Vec<PathBuf> {
    fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_dir())
        .collect()
}

/// The text lengths of compressed logs, by path and compressed size, and the steps of
/// Antigravity's conversations, by path and stamp (`antigravity::stamp`): measured once.
pub(crate) type Measured = HashMap<PathBuf, (u64, u64)>;

/// A source's conversations, oldest first. `known`: whether the import knows a conversation by
/// its key (imported, or found to hold nothing). An Antigravity conversation it does not know is
/// not opened to be measured: its length says 0 until it is imported (`run::session` measures
/// it then), and nothing else reads that length (it is new whatever it holds).
pub(crate) fn units(
    home: &Path,
    origin: Origin,
    measured: &mut Measured,
    known: &dyn Fn(&str) -> bool,
) -> Vec<Unit> {
    let root = place(home, origin);
    let mut out = Vec::new();
    match origin {
        Origin::ClaudeCode => {
            // `<project>/<session>.jsonl`: a subagent's log is deeper, never a session.
            for project in dirs(&root) {
                for f in files(&project, |n| n.ends_with(".jsonl")) {
                    let Some(id) = f.file_stem().and_then(|s| s.to_str()) else {
                        continue;
                    };
                    out.push(Unit {
                        origin,
                        key: origin.key(id),
                        len: fs::metadata(&f).map_or(0, |m| m.len()),
                        modified: modified(&f),
                        path: f,
                    });
                }
            }
        }
        Origin::Codex => {
            let mut logs_found = Vec::new();
            for y in dirs(&root.join("sessions")) {
                for m in dirs(&y) {
                    for d in dirs(&m) {
                        logs_found.extend(files(&d, |n| {
                            n.starts_with("rollout-") && n.ends_with(".jsonl")
                        }));
                    }
                }
            }
            logs_found.extend(files(&root.join("archived_sessions"), |n| {
                n.starts_with("rollout-") && (n.ends_with(".jsonl") || n.ends_with(".jsonl.zst"))
            }));
            for f in logs_found {
                let Some(id) = codex::session_id(&f) else {
                    continue;
                };
                let size = fs::metadata(&f).map_or(0, |m| m.len());
                let len = if logs::zst(&f) {
                    match measured.get(&f) {
                        Some(&(s, len)) if s == size => len,
                        _ => {
                            let len = logs::text_len(&f).unwrap_or(0);
                            measured.insert(f.clone(), (size, len));
                            len
                        }
                    }
                } else {
                    size
                };
                out.push(Unit {
                    origin,
                    key: origin.key(&id),
                    len,
                    modified: modified(&f),
                    path: f,
                });
            }
        }
        Origin::Antigravity => {
            for dir in antigravity::folders(home) {
                for f in files(&dir, |n| n.ends_with(".db")) {
                    let Some(id) = f.file_stem().and_then(|s| s.to_str()) else {
                        continue;
                    };
                    // Allocated: the unit's key, which it owns.
                    let key = origin.key(id);
                    let (stamp, modified) = antigravity::stamp(&f);
                    let len = if known(&key) {
                        agy_len(&f, stamp, measured)
                    } else {
                        0
                    };
                    out.push(Unit {
                        origin,
                        key,
                        len,
                        modified,
                        path: f,
                    });
                }
            }
        }
        _ => {
            for dir in jsonl::folders(&root) {
                out.push(Unit {
                    origin,
                    key: origin.key(&jsonl::id(&dir)),
                    len: jsonl::count(&dir),
                    modified: modified(&dir.join("main.index")),
                    path: dir,
                });
            }
        }
    }
    // A session archived and still in its folder is one conversation: the longest copy counts.
    let mut by_key: HashMap<String, Unit> = HashMap::new();
    for u in out {
        match by_key.get(&u.key) {
            Some(had) if had.len >= u.len => {}
            _ => {
                by_key.insert(u.key.clone(), u);
            }
        }
    }
    let mut out: Vec<Unit> = by_key.into_values().collect();
    out.sort_by(|a, b| a.modified.cmp(&b.modified).then(a.key.cmp(&b.key)));
    out
}

/// The names the sources among `origins` gave their conversations, by id: Codex's threads'
/// (`codex::names`), Antigravity's titles (`antigravity::titles`). Their ids never meet (each
/// source draws its own random UUIDs).
pub(crate) fn names(
    home: &Path,
    origins: impl IntoIterator<Item = Origin>,
) -> HashMap<String, String> {
    let (mut codex, mut agy) = (false, false);
    for o in origins {
        codex |= o == Origin::Codex;
        agy |= o == Origin::Antigravity;
    }
    // Allocated: the names of one import or one look at the list, read once for all its rows.
    let mut out = HashMap::new();
    if codex {
        out.extend(codex::names(&place(home, Origin::Codex)));
    }
    if agy {
        out.extend(antigravity::titles(home));
    }
    out
}

/// Whether a file the user picked is one session's log rather than an export (by its name).
pub(crate) fn is_log(path: &Path) -> bool {
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    name.ends_with(".jsonl") || name.ends_with(".jsonl.zst")
}

/// One session's log the user picked, Claude Code's or Codex's, told by its first line.
pub(crate) fn log_unit(path: &Path) -> Result<Unit, Problem> {
    let first = {
        use std::io::BufRead;
        // Allocated: the log's first line, once.
        let mut line = String::new();
        let read = if logs::zst(path) {
            fs::File::open(path)
                .and_then(zstd::stream::read::Decoder::new)
                .map(|d| std::io::BufReader::new(d).read_line(&mut line))
        } else {
            fs::File::open(path).map(|f| std::io::BufReader::new(f).read_line(&mut line))
        };
        read.map_err(|e| Problem::Unreadable(e.to_string()))?
            .map_err(|e| Problem::Unreadable(e.to_string()))?;
        line
    };
    let v: serde_json::Value =
        serde_json::from_str(first.trim()).map_err(|_| Problem::NotExport)?;
    let codex = v["type"] == "session_meta" || v.get("instructions").is_some();
    let (origin, id) = if codex {
        let id = codex::session_id(path)
            .or_else(|| v["payload"]["id"].as_str().map(str::to_string))
            .ok_or(Problem::NotExport)?;
        (Origin::Codex, id)
    } else {
        let id = path
            .file_stem()
            .and_then(|s| s.to_str())
            .ok_or(Problem::NotExport)?
            // Owned: the unit keeps its key.
            .to_string();
        (Origin::ClaudeCode, id)
    };
    let len = logs::text_len(path).map_err(|e| Problem::Unreadable(e.to_string()))?;
    Ok(Unit {
        origin,
        key: origin.key(&id),
        // Owned: the unit keeps its path.
        path: path.to_path_buf(),
        len,
        modified: modified(path),
    })
}

/// Whether a unit has nothing to import: imported up to its end, or left out (its conversation in
/// the trash: the user put it there), or known to hold nothing to import at this length.
pub(crate) fn done(u: &Unit, known: &HashMap<String, Known>, empty: &HashMap<String, u64>) -> bool {
    match known.get(&u.key) {
        Some(k) => k.trashed || k.src.at >= u.len,
        None => empty.get(&u.key).is_some_and(|&len| len >= u.len),
    }
}

/// The local sources that exist, and their counts.
pub(crate) fn scan(
    home: &Path,
    known: &HashMap<String, Known>,
    empty: &HashMap<String, u64>,
    measured: &mut Measured,
) -> Vec<SourceView> {
    Origin::LOCAL
        .iter()
        .filter_map(|&origin| {
            let place = place(home, origin);
            if !place.is_dir() {
                return None;
            }
            let units = units(home, origin, measured, &|k| {
                known.contains_key(k) || empty.contains_key(k)
            });
            // Counted first: a source holding only what no import reads still says so.
            let locked = match origin {
                Origin::Antigravity => antigravity::locked(home),
                _ => 0,
            };
            if units.is_empty() && locked == 0 {
                return None;
            }
            let done = units.iter().filter(|u| done(u, known, empty)).count();
            Some(SourceView {
                origin,
                place,
                found: units.len(),
                done,
                locked,
            })
        })
        .collect()
}
