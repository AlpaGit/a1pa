//! disk-report (docs/STORAGE.md §6): our format against the JSONL one on the same corpus.
//!
//! Usage:
//!   disk-report <JSONL chat folder>   main/, tree/ and their indexes (only read)
//!   disk-report                       a synthetic corpus, the same at every run (`synthetic`)
//!
//! Writes our copy under target/disk-report/, seals it, then reports bytes on disk by part, the
//! ratio to the JSONL files, write time per message, open time and random read latencies. The
//! corpus line ends with a CRC-32C of everything written, so that two reports say whether they
//! measured the same corpus.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;

use alpaa_core::{Kind, Part};
use alpaa_memory::store::{MsgRecord, NodeRecord, Store};

/// The words of the synthetic corpus, frozen: each line is a count and a word, the words of the
/// memory spec (docs/MEMORY.md) as they were on 2026-11-09, most frequent first, without the names
/// of the design it follows and of its author, and without the arrow of the compaction note (a
/// character tools/sweep.ps1 bans). Read from the doc itself, the corpus moved with every edit of
/// it, and the figures with it, for the same format. Never edit this table, nor `synthetic`: a
/// figure compares only with one measured on the same corpus (same CRC-32C on the corpus line).
const WORDS: &str = include_str!("words.txt");

/// A JSONL message's kind. Its agent's messages carry the agent's own name as their tag: a tag no
/// kind has is the agent's.
fn kind(tag: &str) -> Kind {
    Kind::from_tag(tag).unwrap_or(Kind::Agent)
}

fn day_files(dir: &Path) -> Vec<PathBuf> {
    // The day files, owned so that they can be sorted by name.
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

fn dir_bytes(path: &Path) -> u64 {
    match fs::metadata(path) {
        Ok(m) if m.is_file() => m.len(),
        Ok(_) => fs::read_dir(path)
            .map(|r| r.filter_map(|e| e.ok()).map(|e| dir_bytes(&e.path())).sum())
            .unwrap_or(0),
        Err(_) => 0,
    }
}

/// A JSONL chat's messages (by id, last write wins) and nodes.
fn read_jsonl(dir: &Path) -> (Vec<MsgRecord>, Vec<NodeRecord>) {
    // Slots by id, since a later line can rewrite an earlier message.
    let mut msgs: Vec<Option<MsgRecord>> = Vec::new();
    for file in day_files(&dir.join("main")) {
        // One day file at a time, read whole: the lines borrow from it.
        let Ok(text) = fs::read_to_string(&file) else {
            continue;
        };
        for line in text.lines() {
            let Ok(v) = serde_json::from_str::<serde_json::Value>(line) else {
                continue;
            };
            let Some(i) = v.get("i").and_then(|x| x.as_u64()) else {
                continue;
            };
            let date = v
                .get("date")
                .and_then(|d| d.as_str())
                .and_then(|d| chrono::DateTime::parse_from_rfc3339(d).ok())
                .map_or(0, |d| d.timestamp_millis());
            let rec = MsgRecord {
                kind: kind(v.get("kind").and_then(|k| k.as_str()).unwrap_or("note")),
                date,
                // The record owns its text and line: the file's text is dropped after the day.
                text: v
                    .get("text")
                    .and_then(|t| t.as_str())
                    .unwrap_or("")
                    .to_string(),
                line: v.get("line").and_then(|t| t.as_str()).map(str::to_string),
                // Empty: no allocation.
                images: Vec::new(),
                imported: v.get("imported").and_then(|t| t.as_bool()).unwrap_or(false),
                more: v.get("more").and_then(|t| t.as_bool()).unwrap_or(false),
            };
            let i = i as usize;
            if msgs.len() <= i {
                msgs.resize(i + 1, None);
            }
            msgs[i] = Some(rec);
        }
    }
    // The messages up to the first missing id, as the slice the store takes.
    let msgs: Vec<MsgRecord> = msgs.into_iter().map_while(|m| m).collect();
    // The nodes in the order they were written, as the slice the store takes.
    let mut nodes = Vec::new();
    for file in day_files(&dir.join("tree")) {
        // As for messages: one day file at a time.
        let Ok(text) = fs::read_to_string(&file) else {
            continue;
        };
        for line in text.lines() {
            let Ok(v) = serde_json::from_str::<serde_json::Value>(line) else {
                continue;
            };
            let (Some(l), Some(i), Some(t)) = (
                v.get("l").and_then(|x| x.as_u64()),
                v.get("i").and_then(|x| x.as_u64()),
                v.get("text").and_then(|x| x.as_str()),
            ) else {
                continue;
            };
            nodes.push(NodeRecord {
                l: l as u32,
                i,
                // Owned, as for messages.
                text: t.to_string(),
            });
        }
    }
    (msgs, nodes)
}

/// A seeded stream of 64-bit values (splitmix64), one per record: each text draws its words on
/// its own. Texts walked from one shared sequence of words were windows of one period that a
/// 64 KiB frame almost holds, so larger frames or a trained dictionary would have looked many
/// times better than on real text; and a step that depends on the number of words met its
/// divisors (seeds a multiple apart gave the same text).
struct Draws(u64);

impl Draws {
    /// The stream of record `seed`, its start mixed so that close seeds give unrelated streams.
    fn new(seed: u64) -> Draws {
        Draws(Draws::mix(seed))
    }

    fn mix(mut z: u64) -> u64 {
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        Draws::mix(self.0)
    }
}

/// A chat that looks like one: short user lines, long replies, tool calls, big tool outputs, each
/// text drawn word by word from the frozen table at the words' own frequency.
fn synthetic(n: usize) -> std::io::Result<(Vec<MsgRecord>, Vec<NodeRecord>)> {
    // Each word as many times as the table counts it, so that a draw meets words as often as the
    // spec uses them; built once, and every text borrows it.
    let mut words: Vec<&str> = Vec::new();
    for line in WORDS.lines() {
        let (count, word) = line
            .split_once(' ')
            .and_then(|(count, word)| Some((count.parse::<usize>().ok()?, word)))
            // The error's text is boxed, once, for a table that cannot be read.
            .ok_or_else(|| {
                std::io::Error::other("disk-report: a line of words.txt is not a count and a word")
            })?;
        words.extend(std::iter::repeat_n(word, count));
    }
    if words.is_empty() {
        // Boxed once, as above.
        return Err(std::io::Error::other("disk-report: words.txt is empty"));
    }
    let count = words.len() as u64;
    let longest = words.iter().map(|w| w.len()).max().unwrap_or(0);
    let text = |seed: u64, len: usize| -> String {
        // The record owns its text, so each one is built into its own string, sized for the last
        // word and its space.
        let mut s = String::with_capacity(len + longest + 1);
        let mut draws = Draws::new(seed);
        while s.len() < len {
            s.push_str(words[(draws.next() % count) as usize]);
            s.push(' ');
        }
        s
    };
    // The records the store takes as a slice, built once for the whole run.
    let msgs: Vec<MsgRecord> = (0..n)
        .map(|i| {
            let (kind, len) = match i % 6 {
                0 => (Kind::User, 120),
                1 => (Kind::Tool, 200),
                2 => (Kind::Echo, 6000),
                3 => (Kind::Tool, 180),
                4 => (Kind::Echo, 2500),
                _ => (Kind::Agent, 1500),
            };
            MsgRecord {
                kind,
                date: 1_760_000_000_000 + i as i64 * 7_000,
                text: text(i as u64, len),
                line: None,
                // Empty: no allocation.
                images: vec![],
                imported: false,
                more: false,
            }
        })
        .collect();
    // Every node of the tree over these messages, built once like the messages; a node's stream
    // is apart from every message's (bit 40) and from the other levels' (bits 32 and up).
    let mut nodes = Vec::new();
    let mut l = 0;
    while (1usize << l) <= n {
        for i in 0..(n >> l) {
            nodes.push(NodeRecord {
                l,
                i: i as u64,
                text: text((1 << 40) | ((l as u64) << 32) | i as u64, 480),
            });
        }
        l += 1;
    }
    Ok((msgs, nodes))
}

/// A CRC-32C of what the store is given: each message's kind, date, flags and text, then each
/// node's place and text.
fn fingerprint(msgs: &[MsgRecord], nodes: &[NodeRecord]) -> u32 {
    let mut crc = 0;
    for m in msgs {
        crc = crc32c::crc32c_append(crc, &[m.kind.code(), m.imported as u8, m.more as u8]);
        crc = crc32c::crc32c_append(crc, &m.date.to_le_bytes());
        crc = crc32c::crc32c_append(crc, m.text.as_bytes());
        crc = crc32c::crc32c_append(crc, m.line.as_deref().unwrap_or("").as_bytes());
    }
    for nd in nodes {
        crc = crc32c::crc32c_append(crc, &nd.l.to_le_bytes());
        crc = crc32c::crc32c_append(crc, &nd.i.to_le_bytes());
        crc = crc32c::crc32c_append(crc, nd.text.as_bytes());
    }
    crc
}

fn pct(xs: &mut [f64], p: f64) -> f64 {
    xs.sort_by(f64::total_cmp);
    xs[((xs.len() as f64 - 1.0) * p) as usize]
}

fn main() -> std::io::Result<()> {
    let arg = std::env::args().nth(1);
    let (msgs, nodes, theirs, name) = match &arg {
        Some(dir) => {
            let dir = PathBuf::from(dir);
            let (m, n) = read_jsonl(&dir);
            let theirs = ["main", "tree", "main.index", "tree.index", "view.json"]
                .iter()
                .map(|p| dir_bytes(&dir.join(p)))
                .sum::<u64>();
            // The corpus's name, printed once.
            (m, n, Some(theirs), dir.display().to_string())
        }
        None => {
            let (m, n) = synthetic(30_000)?;
            // As above.
            (m, n, None, "synthetic, 30,000 messages".to_string())
        }
    };
    let raw_text: u64 = msgs.iter().map(|m| m.text.len() as u64).sum::<u64>()
        + nodes.iter().map(|n| n.text.len() as u64).sum::<u64>();
    println!(
        "corpus: {name}: {} messages, {} nodes, {:.1} MB of text, CRC-32C {:08x}",
        msgs.len(),
        nodes.len(),
        raw_text as f64 / 1e6,
        fingerprint(&msgs, &nodes)
    );

    let out = PathBuf::from("target/disk-report/conversation");
    let _ = fs::remove_dir_all(&out);
    let t = Instant::now();
    {
        let (mut store, _, _) = Store::open(&out).map_err(std::io::Error::other)?;
        for chunk in msgs.chunks(64) {
            store.append_messages(chunk)?;
        }
        for chunk in nodes.chunks(64) {
            store.append_nodes(chunk)?;
        }
        let write = t.elapsed();
        println!(
            "write: {:.1} µs per message (records and nodes, before flush)",
            write.as_micros() as f64 / msgs.len() as f64
        );
        // An empty list of batches: no allocation.
        store.save(Default::default(), Default::default(), vec![])?;
        let before = store.disk_bytes()?;
        let t = Instant::now();
        store.roll(1)?;
        store.seal_all()?;
        println!(
            "seal: {:.1} s for {:.1} MB raw (background work)",
            t.elapsed().as_secs_f64(),
            before.total() as f64 / 1e6
        );
        // As above.
        store.save(Default::default(), Default::default(), vec![])?;
        let d = store.disk_bytes()?;
        println!("\nours on disk:");
        println!(
            "  messages  {:>12} B  (raw {}, sealed {})",
            d.main_raw + d.main_sealed,
            d.main_raw,
            d.main_sealed
        );
        println!(
            "  tree      {:>12} B  (raw {}, sealed {})",
            d.tree_raw + d.tree_sealed,
            d.tree_raw,
            d.tree_sealed
        );
        println!("  indexes   {:>12} B", d.main_index + d.tree_index);
        println!("  views     {:>12} B", d.view);
        println!(
            "  total     {:>12} B  = {:.1} bytes per message",
            d.total(),
            d.total() as f64 / msgs.len().max(1) as f64
        );
        if let Some(theirs) = theirs {
            println!(
                "  JSONL     {:>12} B  (main, tree, indexes, view.json)",
                theirs
            );
            println!(
                "  ratio     {:.1} % of the JSONL size",
                100.0 * d.total() as f64 / theirs as f64
            );
        }
    }

    let t = Instant::now();
    let (store, _, _) = Store::open(&out).map_err(std::io::Error::other)?;
    println!("\nopen: {:.1} ms", t.elapsed().as_secs_f64() * 1e3);
    let n = store.logged();
    let mut seed = 0x9e37_79b9_7f4a_7c15u64;
    let mut next = || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed
    };
    // The latencies of each kind of read, kept to take their percentiles.
    let mut cold = Vec::new();
    for _ in 0..2000 {
        let i = next() % n.max(1);
        let t = Instant::now();
        let _ = store.message(i)?;
        cold.push(t.elapsed().as_secs_f64() * 1e6);
    }
    // As above.
    let mut warm = Vec::new();
    // The 64 latest ids, read in turn so that their frame stays cached.
    let recent: Vec<u64> = (0..64).map(|k| n.saturating_sub(1 + k)).collect();
    for k in 0..4000 {
        let i = recent[k % recent.len()];
        let t = Instant::now();
        let _ = store.message(i)?;
        warm.push(t.elapsed().as_secs_f64() * 1e6);
    }
    // As above.
    let mut node_reads = Vec::new();
    for nd in nodes.iter().step_by((nodes.len() / 2000).max(1)) {
        let t = Instant::now();
        let _ = store.node(Part::new(nd.l, nd.i))?;
        node_reads.push(t.elapsed().as_secs_f64() * 1e6);
    }
    println!(
        "read a message, random (a frame to decompress): p50 {:.0} µs, p99 {:.0} µs",
        pct(&mut cold, 0.5),
        pct(&mut cold, 0.99)
    );
    println!(
        "read a message, recent (cached frame): p50 {:.1} µs, p99 {:.1} µs",
        pct(&mut warm, 0.5),
        pct(&mut warm, 0.99)
    );
    println!(
        "read a node (zoom): p50 {:.0} µs, p99 {:.0} µs",
        pct(&mut node_reads, 0.5),
        pct(&mut node_reads, 0.99)
    );
    subagents(&msgs)
}

/// The CLIs' own subagents' threads (`store::agents`, docs/STORAGE.md §8): the corpus's first
/// messages cut into threads of 20 entries, each kept as one file, against the same entries as
/// JSONL lines (the shape a CLI's own transcript has).
fn subagents(msgs: &[MsgRecord]) -> std::io::Result<()> {
    use alpaa_memory::store::agents::{self, Ending, Head};
    let (mut ours, mut with_usage, mut jsonl, mut entries) = (0u64, 0u64, 0u64, 0u64);
    let threads = msgs.iter().take(4_000).collect::<Vec<_>>();
    for chunk in threads.chunks(20) {
        // The thread as the engine holds it, once per file.
        let mut head = Head {
            started: chunk[0].date,
            ended: chunk[chunk.len() - 1].date,
            ending: Ending::Done,
            what: "Find the parser".into(),
            kind: "general-purpose".into(),
            cli: "Claude Code".into(),
            traffic: Vec::new(),
        };
        let thread = chunk.iter().map(|m| (m.kind, m.date, m.text.as_str()));
        ours += agents::encode(&head, thread)?.len() as u64;
        // Owned: compare the same thread with one model's compact counters, not new text.
        head.traffic.push(alpaa_core::ModelTraffic {
            model: "claude-sonnet-5-5".into(),
            traffic: alpaa_core::Traffic {
                requests: 20,
                first: 520_000,
                last: 530_000,
                peak: 530_000,
                incomplete: 0,
                usage: alpaa_core::Usage {
                    input: 20_000,
                    cache_read: 10_000_000,
                    cache_write: 50_000,
                    output: 15_000,
                    ..Default::default()
                },
            },
        });
        with_usage += agents::encode(
            &head,
            chunk.iter().map(|m| (m.kind, m.date, m.text.as_str())),
        )?
        .len() as u64;
        for e in chunk {
            let line = serde_json::json!({"type": "assistant", "message": {"content": [{"type": "text", "text": e.text}]}, "timestamp": e.date});
            jsonl += line.to_string().len() as u64 + 1;
        }
        entries += chunk.len() as u64;
    }
    println!(
        "\nsubagents: {} threads of 20 entries, {} B = {:.1} bytes per entry ({:.1} % of {} B as JSONL)",
        threads.len().div_ceil(20),
        ours,
        ours as f64 / entries.max(1) as f64,
        ours as f64 * 100.0 / jsonl.max(1) as f64,
        jsonl
    );
    println!(
        "subagents with usage: {} B, {} B more = {:.1} bytes per thread",
        with_usage,
        with_usage.saturating_sub(ours),
        with_usage.saturating_sub(ours) as f64 / threads.len().div_ceil(20).max(1) as f64
    );
    Ok(())
}
