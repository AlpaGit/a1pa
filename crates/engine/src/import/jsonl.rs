//! Legacy JSONL journals in `~/.unii/projects/<project>/users/<user>/`.
//! Every page is marked `imported`. The source agent and unknown kinds become `ai`.
//! As before, only the text of messages with images is imported.

use std::fs::{self, File};
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};

use alpaa_core::Kind;
use alpaa_memory::store::MsgRecord;
use serde_json::Value;

use super::Problem;
use super::map::{About, TITLE_GIVEN, iso};

/// Records handed over in one step.
const STEP: usize = 4096;

/// A conversation's daily journals, oldest first.
fn day_files(dir: &Path) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = fs::read_dir(dir)
        .map(|r| {
            r.filter_map(|e| e.ok().map(|e| e.path()))
                .filter(|p| p.extension().is_some_and(|e| e == "jsonl"))
                .collect()
        })
        .unwrap_or_default();
    files.sort();
    files
}

/// Its messages, as its index counts them (16 bytes each): cheap enough to look at every scan.
pub(crate) fn count(dir: &Path) -> u64 {
    fs::metadata(dir.join("main.index")).map_or(0, |m| m.len() / 16)
}

/// Its last message's date: the last line of its last day's log, read at its end only.
pub(crate) fn last_date(dir: &Path) -> Option<i64> {
    use std::io::{Read, Seek, SeekFrom};
    let file = day_files(&dir.join("main")).pop()?;
    let mut f = File::open(&file).ok()?;
    let len = f.metadata().ok()?.len();
    f.seek(SeekFrom::Start(len.saturating_sub(64 << 10))).ok()?;
    // Allocated: the log's last 64 KiB at most, once per look.
    let mut tail = Vec::new();
    f.read_to_end(&mut tail).ok()?;
    tail.split(|&b| b == b'\n').rev().find_map(|line| {
        let v: Value = serde_json::from_slice(line).ok()?;
        v["date"].as_str().and_then(iso)
    })
}

/// What the conversation is called: its project's folder, without the id after it.
pub(crate) fn about(dir: &Path) -> About {
    let mut about = About::default();
    let user = dir.file_name().and_then(|n| n.to_str()).unwrap_or("");
    let project = dir
        .parent()
        .and_then(Path::parent)
        .and_then(|p| p.file_name())
        .and_then(|n| n.to_str())
        .unwrap_or("");
    let name = match project.rsplit_once('-') {
        Some((name, id)) if id.len() >= 8 && id.chars().all(|c| c.is_ascii_hexdigit()) => name,
        _ => project,
    };
    let title = if user == "1" || user.is_empty() {
        name.to_string()
    } else {
        format!("{name} ({user})")
    };
    about.titled(TITLE_GIVEN, &title);
    about
}

fn kind(tag: &str) -> Kind {
    match Kind::from_tag(tag) {
        Some(Kind::Agent) | None => Kind::Ai,
        Some(k) => k,
    }
}

/// Reads the messages from record `from` on, in order, until one is missing: each step's
/// records, with the index of the record after them, go to `step`.
pub(crate) fn messages(
    dir: &Path,
    from: u64,
    stopped: &dyn Fn() -> bool,
    step: &mut dyn FnMut(Vec<MsgRecord>, u64) -> Result<(), Problem>,
) -> Result<(), Problem> {
    let mut next = from;
    let mut out = Vec::new();
    let mut images = 0usize;
    'files: for file in day_files(&dir.join("main")) {
        let f = File::open(&file)
            .map_err(|e| Problem::Unreadable(format!("{}: {e}", file.display())))?;
        for line in BufReader::new(f).lines() {
            let Ok(line) = line else { break };
            let Ok(v) = serde_json::from_str::<Value>(&line) else {
                continue;
            };
            let Some(i) = v["i"].as_u64() else { continue };
            if i < next {
                continue;
            }
            if i > next {
                tracing::warn!(
                    "import {}: message {next} missing; stopped there",
                    dir.display()
                );
                break 'files;
            }
            images += v["images"].as_array().map_or(0, Vec::len);
            let date = v["date"].as_str().and_then(iso).unwrap_or(0);
            out.push(MsgRecord {
                kind: kind(v["kind"].as_str().unwrap_or("")),
                date,
                text: v["text"].as_str().unwrap_or("").to_string(),
                images: Vec::new(),
                imported: true,
                more: v["more"].as_bool().unwrap_or(false),
            });
            next += 1;
            // Each step releases the journal for a live chat. Keep a message's pages together.
            if out.len() >= STEP && !out.last().is_some_and(|r| r.more) {
                step(std::mem::take(&mut out), next)?;
                if stopped() {
                    return Ok(());
                }
            }
        }
    }
    if images > 0 {
        tracing::info!(
            "import {}: {images} legacy images not imported",
            dir.display()
        );
    }
    step(out, next)
}

/// The conversations in a folder of projects: `<project>/users/<user>/`, each with its log.
pub(crate) fn folders(projects: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for p in fs::read_dir(projects).into_iter().flatten().flatten() {
        for u in fs::read_dir(p.path().join("users"))
            .into_iter()
            .flatten()
            .flatten()
        {
            if u.path().join("main").is_dir() {
                out.push(u.path());
            }
        }
    }
    out.sort();
    out
}

/// A folder's key: its project and user.
pub(crate) fn id(dir: &Path) -> String {
    let user = dir.file_name().and_then(|n| n.to_str()).unwrap_or("");
    let project = dir
        .parent()
        .and_then(Path::parent)
        .and_then(|p| p.file_name())
        .and_then(|n| n.to_str())
        .unwrap_or("");
    format!("{project}/{user}")
}
