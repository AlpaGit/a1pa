//! The folders the user last worked in with a CLI (Claude Code, Codex), read in the head of their
//! newest session logs: offered on the empty state of a conversation without a folder ("Work in
//! ..."). A folder listing and short reads, never a whole log, never written anywhere.

use std::fs;
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use super::{Origin, detect};

/// Folders offered at most.
pub const OFFERED: usize = 3;
/// Codex logs listed at most, from the newest day back: one folder may fill many of them.
const CODEX_LOGS: usize = 200;
/// Bytes of a log's head read for its folder: Claude Code may put file snapshots before its first
/// line that names it (one resumed session here did, for 160 KB); Codex names it first.
const HEAD: u64 = 512 << 10;
/// Bytes read at most over all the logs, so a machine with many sessions stays quick.
const BUDGET: u64 = 16 << 20;

/// How long a read stands before a front end's look reads again.
const FRESH: std::time::Duration = std::time::Duration::from_secs(60);

/// What the engine last read of the folders worked in (`Engine::look_for_worked`), the one read
/// every front end is told.
#[derive(Default)]
pub(crate) struct Seen {
    pub(crate) folders: Vec<PathBuf>,
    /// When the last read began: a look within `FRESH` of it reads nothing.
    at: Option<std::time::Instant>,
    /// Set by a demo scenario: these folders, never the user's own (a capture never shows them).
    fixed: bool,
}

impl Seen {
    /// The folders a demo scenario offers, in place of the user's.
    pub(crate) fn fix(&mut self, folders: Vec<PathBuf>) {
        self.folders = folders;
        self.fixed = true;
    }
}

impl crate::Engine {
    /// The folders a CLI last worked in, read again off the caller's thread (a blocking task)
    /// unless read within the last minute, and told to every front end when they changed
    /// (`EngineEvent::Worked`). One read for all of them: the window, the terminal, the phone.
    pub fn look_for_worked(&self) {
        {
            let mut seen = self.inner.worked.lock();
            let fresh = seen.at.is_some_and(|at| at.elapsed() < FRESH);
            if seen.fixed || fresh {
                return;
            }
            seen.at = Some(std::time::Instant::now());
        }
        // Shared with the read, which outlives this call.
        let inner = std::sync::Arc::clone(&self.inner);
        self.inner.rt.spawn_blocking(move || {
            let found = inner.outside_all(worked_here(&inner.paths));
            let changed = {
                let mut seen = inner.worked.lock();
                // A demo fixed its own meanwhile: they stay.
                if seen.fixed {
                    return;
                }
                let changed = seen.folders != found;
                seen.folders = found;
                changed
            };
            if changed {
                inner.emit_worked();
            }
        });
    }

    /// What was last read (a front end that joins is told it).
    pub fn worked(&self) -> Vec<PathBuf> {
        // Copied: a few paths, out of the lock.
        self.inner.worked.lock().folders.clone()
    }
}

impl crate::Inner {
    /// Tells every front end the folders last read.
    pub(crate) fn emit_worked(&self) {
        // Copied: a few paths, out of the lock, into the event.
        let folders = self.worked.lock().folders.clone();
        self.emit(crate::EngineEvent::Worked(folders));
    }
}

/// `worked_in` for the home folder `paths` reach (the user's, never in a test), `OFFERED` at
/// most, a1pa's own scratch folders (under the system's temporary folder) left out; nothing
/// without a home folder.
pub fn worked_here(paths: &crate::config::Paths) -> Vec<PathBuf> {
    paths.home().map_or_else(Vec::new, |home| {
        worked_in(&home, &std::env::temp_dir(), OFFERED)
    })
}

/// The folders worked in last under `home`, newest first: `keep` at most, each an existing
/// folder, with its name as the disk spells it, once each; `home` itself, a drive's root and what
/// lies under `scratch` (the chats a1pa runs in a scratch folder, throwaway folders) left out.
pub fn worked_in(home: &Path, scratch: &Path, keep: usize) -> Vec<PathBuf> {
    let mut logs = claude_code(home);
    logs.extend(codex(home));
    logs.sort_by_key(|(at, _)| std::cmp::Reverse(*at));
    let (home, scratch) = (on_disk(home), on_disk(scratch));
    let mut budget = BUDGET;
    // Allocated: the folders found, `keep` at most.
    let mut out: Vec<PathBuf> = Vec::new();
    for (_, log) in logs {
        if out.len() >= keep || budget == 0 {
            break;
        }
        let Some(folder) = folder_of(&log, &mut budget) else {
            continue;
        };
        let Some(folder) = on_disk(&folder).filter(|f| f.is_dir()) else {
            continue;
        };
        let left_out = folder.parent().is_none()
            || home.as_ref() == Some(&folder)
            || scratch.as_ref().is_some_and(|s| folder.starts_with(s));
        if !left_out && !out.contains(&folder) {
            out.push(folder);
        }
    }
    out
}

/// Claude Code's newest session in each project folder: a project is one working folder.
fn claude_code(home: &Path) -> Vec<(SystemTime, PathBuf)> {
    let root = detect::place(home, Origin::ClaudeCode);
    // Collected: the logs of every project, sorted with Codex's after.
    detect::dirs(&root)
        .into_iter()
        .filter_map(|project| {
            files(&project, |n| n.ends_with(".jsonl"))
                .into_iter()
                .max_by_key(|(at, _)| *at)
        })
        .collect()
}

/// Codex's sessions, from the newest day back, until `CODEX_LOGS` are found (archives left aside:
/// they are old, and compressed).
fn codex(home: &Path) -> Vec<(SystemTime, PathBuf)> {
    let root = detect::place(home, Origin::Codex).join("sessions");
    // Allocated: the logs of the newest days, `CODEX_LOGS` or a day more.
    let mut out = Vec::new();
    for y in newest_first(detect::dirs(&root)) {
        for m in newest_first(detect::dirs(&y)) {
            for d in newest_first(detect::dirs(&m)) {
                out.extend(files(&d, |n| {
                    n.starts_with("rollout-") && n.ends_with(".jsonl")
                }));
                if out.len() >= CODEX_LOGS {
                    return out;
                }
            }
        }
    }
    out
}

/// The folder a session log names first (`cwd`, at the top level for Claude Code, in the
/// session's meta for Codex), in its head; what is read comes off `budget`.
fn folder_of(log: &Path, budget: &mut u64) -> Option<PathBuf> {
    let file = fs::File::open(log).ok()?;
    // Reused for each line of the head.
    let mut line = String::new();
    let mut head = BufReader::new(file.take(HEAD.min(*budget)));
    loop {
        let n = head.read_line(&mut line).ok()?;
        *budget = budget.saturating_sub(n as u64);
        if n == 0 {
            return None;
        }
        // Only a line that names a folder is parsed.
        if line.contains("\"cwd\"")
            && let Ok(v) = serde_json::from_str::<serde_json::Value>(&line)
            && let Some(cwd) = v["cwd"].as_str().or(v["payload"]["cwd"].as_str())
            && !cwd.is_empty()
        {
            // Owned: the folder outlives the line.
            return Some(PathBuf::from(cwd));
        }
        line.clear();
    }
}

/// `path` as the disk spells it (its case on Windows, without the `\\?\` prefix), so a folder is
/// the same path whichever way a shell typed it; None: it is not there.
fn on_disk(path: &Path) -> Option<PathBuf> {
    let full = fs::canonicalize(path).ok()?;
    #[cfg(windows)]
    {
        let s = full.to_string_lossy();
        if let Some(rest) = s.strip_prefix(r"\\?\")
            && !rest.starts_with("UNC\\")
        {
            // Owned: the path without the prefix the system adds.
            return Some(PathBuf::from(rest));
        }
    }
    Some(full)
}

/// The files of `dir` whose name `keep` takes, with their last change.
fn files(dir: &Path, keep: impl Fn(&str) -> bool) -> Vec<(SystemTime, PathBuf)> {
    // Collected: the caller takes the newest, or all of a day's.
    fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_name().to_str().is_some_and(&keep))
        .filter_map(|e| {
            let meta = e.metadata().ok().filter(|m| m.is_file())?;
            Some((meta.modified().ok()?, e.path()))
        })
        .collect()
}

/// Folders named by date (`2026`, `11`, `09`), the newest first.
fn newest_first(mut dirs: Vec<PathBuf>) -> Vec<PathBuf> {
    dirs.sort_by(|a, b| b.file_name().cmp(&a.file_name()));
    dirs
}

#[cfg(test)]
mod tests {
    use super::*;

    fn log(path: &Path, text: &str, age_s: u64) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
        let at = SystemTime::now() - std::time::Duration::from_secs(age_s);
        fs::File::options()
            .write(true)
            .open(path)
            .unwrap()
            .set_modified(at)
            .unwrap();
    }

    /// Both CLIs' folders, newest first, each once; one gone, the home itself, a scratch folder
    /// and a log that names none are left aside, and a folder named past a long preamble is
    /// found; nothing found says nothing.
    #[test]
    fn the_folders_worked_in_come_newest_first() {
        let home = tempfile::tempdir().unwrap();
        let h = home.path();
        let work = |n: &str| {
            let p = h.join("work").join(n);
            fs::create_dir_all(&p).unwrap();
            on_disk(&p).unwrap()
        };
        let scratch = h.join("scratch");
        assert!(worked_in(h, &scratch, OFFERED).is_empty());
        let (api, site, cli, chat) = (work("api"), work("site"), work("cli"), work("chat"));
        let scratch_chat = scratch.join("a1pa-claude-chat");
        fs::create_dir_all(&scratch_chat).unwrap();
        let line = |cwd: &Path| {
            serde_json::json!({"type": "user", "cwd": cwd.to_string_lossy()}).to_string() + "\n"
        };
        let projects = h.join(".claude").join("projects");
        log(&projects.join("p-api").join("a.jsonl"), &line(&api), 300);
        log(&projects.join("p-api").join("b.jsonl"), &line(&api), 100);
        log(&projects.join("p-home").join("c.jsonl"), &line(h), 10);
        log(
            &projects.join("p-gone").join("d.jsonl"),
            &line(&h.join("gone")),
            20,
        );
        log(
            &projects.join("p-none").join("e.jsonl"),
            "{\"type\":\"summary\"}\n",
            30,
        );
        log(
            &projects.join("p-scratch").join("f.jsonl"),
            &line(&scratch_chat),
            5,
        );
        let preamble = "{\"type\":\"file-history-snapshot\"}\n".repeat(4_000);
        let long = preamble + &line(&chat);
        log(&projects.join("p-chat").join("g.jsonl"), &long, 500);
        let meta = |cwd: &Path| {
            serde_json::json!({"type": "session_meta", "payload": {"cwd": cwd.to_string_lossy()}})
                .to_string()
                + "\n"
        };
        let day = h
            .join(".codex")
            .join("sessions")
            .join("2026")
            .join("11")
            .join("10");
        log(&day.join("rollout-1.jsonl"), &meta(&site), 50);
        log(&day.join("rollout-2.jsonl"), &meta(&api), 40);
        log(&day.join("rollout-3.jsonl"), &meta(&cli), 400);
        assert_eq!(
            worked_in(h, &scratch, 9),
            vec![api.clone(), site, cli, chat]
        );
        assert_eq!(worked_in(h, &scratch, 1), vec![api]);
    }
}
