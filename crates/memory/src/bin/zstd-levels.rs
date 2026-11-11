//! zstd-levels (docs/STORAGE.md §7, phase stockage): on a real JSONL chat, how much comes from
//! the binary encoding and how much from compression, at several zstd levels, in independent
//! 64 KiB frames (what random reads need).
//!
//! Usage: zstd-levels <JSONL chat folder>   (only read)

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;

use alpaa_core::Kind;
use alpaa_memory::store::record::frame;
use alpaa_memory::store::{MsgRecord, NodeRecord};

fn day_files(dir: &Path) -> Vec<PathBuf> {
    let mut f: Vec<PathBuf> = fs::read_dir(dir)
        .map(|r| r.flatten().map(|e| e.path()).collect())
        .unwrap_or_default();
    f.sort();
    f
}

/// Compressed size and seconds, in independent frames of `frame` bytes cut on line or record
/// boundaries (`cuts`).
fn squeeze(data: &[u8], cuts: &[usize], frame_size: usize, level: i32) -> (usize, f64) {
    let t = Instant::now();
    let mut total = 0;
    let mut start = 0;
    let mut k = 0;
    while start < data.len() {
        let mut end = start;
        while k < cuts.len() && (cuts[k] - start <= frame_size || end == start) {
            end = cuts[k];
            k += 1;
        }
        if end == start {
            end = data.len();
        }
        total += zstd::bulk::compress(&data[start..end], level).map_or(end - start, |z| z.len());
        start = end;
    }
    (total, t.elapsed().as_secs_f64())
}

fn main() {
    let Some(dir) = std::env::args().nth(1).map(PathBuf::from) else {
        eprintln!("usage: zstd-levels <JSONL chat folder>");
        return;
    };
    // The JSONL as it is on disk, and our binary records of the same content.
    let mut jsonl = Vec::new();
    let mut jcuts = Vec::new();
    let mut binary = Vec::new();
    let mut bcuts = Vec::new();
    for (log, is_main) in [("main", true), ("tree", false)] {
        for f in day_files(&dir.join(log)) {
            let Ok(text) = fs::read_to_string(&f) else {
                continue;
            };
            for line in text.lines() {
                jsonl.extend_from_slice(line.as_bytes());
                jsonl.push(b'\n');
                jcuts.push(jsonl.len());
                let Ok(v) = serde_json::from_str::<serde_json::Value>(line) else {
                    continue;
                };
                let payload = if is_main {
                    let Some(i) = v.get("i").and_then(|i| i.as_u64()) else {
                        continue;
                    };
                    MsgRecord {
                        kind: Kind::from_tag(v.get("kind").and_then(|k| k.as_str()).unwrap_or(""))
                            .unwrap_or(Kind::Agent),
                        date: v
                            .get("date")
                            .and_then(|d| d.as_str())
                            .and_then(|d| chrono::DateTime::parse_from_rfc3339(d).ok())
                            .map_or(0, |d| d.timestamp_millis()),
                        text: v
                            .get("text")
                            .and_then(|t| t.as_str())
                            .unwrap_or("")
                            .to_string(),
                        line: None,
                        images: vec![],
                        imported: v.get("imported").and_then(|t| t.as_bool()).unwrap_or(false),
                        more: v.get("more").and_then(|t| t.as_bool()).unwrap_or(false),
                    }
                    .encode(i)
                } else {
                    let (Some(l), Some(i), Some(t)) = (
                        v.get("l").and_then(|x| x.as_u64()),
                        v.get("i").and_then(|x| x.as_u64()),
                        v.get("text").and_then(|x| x.as_str()),
                    ) else {
                        continue;
                    };
                    NodeRecord {
                        l: l as u32,
                        i,
                        text: t.to_string(),
                    }
                    .encode()
                };
                frame(&payload, &mut binary);
                bcuts.push(binary.len());
            }
        }
    }
    let mb = |b: usize| b as f64 / 1e6;
    println!("JSONL as stored:          {:>7.1} MB", mb(jsonl.len()));
    println!(
        "binary, not compressed:   {:>7.1} MB  ({:.0} % of the JSONL)",
        mb(binary.len()),
        100.0 * binary.len() as f64 / jsonl.len() as f64
    );
    for level in [3, 9, 15, 19] {
        let (bz, bt) = squeeze(&binary, &bcuts, 64 << 10, level);
        let (jz, jt) = squeeze(&jsonl, &jcuts, 64 << 10, level);
        println!(
            "zstd {level:>2}, 64 KiB frames:   binary {:>6.1} MB ({:>4.1} %) in {:>5.1} s   |   JSONL {:>6.1} MB ({:>4.1} %) in {:>5.1} s",
            mb(bz),
            100.0 * bz as f64 / jsonl.len() as f64,
            bt,
            mb(jz),
            100.0 * jz as f64 / jsonl.len() as f64,
            jt
        );
    }
}
