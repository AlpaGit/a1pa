//! Which lines merge, and when (docs/MEMORY.md §5, §12.1, §12.3).

use alpaa_core::Part;
use alpaa_memory::view::{Texts, View};

/// Every node built, each line one unit: sizes count lines.
struct Unit;

impl Texts for Unit {
    fn text(&self, _part: Part) -> Option<&str> {
        Some("x")
    }
}

/// The rollback list's `push` with no life left (docs/MEMORY.md §5): newest first, one `keep`
/// bit each. A 0 absorbs, a 1 carries.
fn push(list: &mut Vec<(bool, u64)>, mut state: u64) {
    let mut k = 0;
    loop {
        if k == list.len() {
            list.push((false, state));
            return;
        }
        if !list[k].0 {
            list[k].0 = true;
            return;
        }
        let old = list[k].1;
        list[k] = (false, state);
        state = old;
        k += 1;
    }
}

fn starts(list: &[(bool, u64)]) -> Vec<u64> {
    let mut s: Vec<u64> = list.iter().map(|&(_, state)| state).collect();
    s.sort_unstable();
    s
}

/// Steps (of `steps + 1`) at which merging with `due` gives exactly push's lines.
fn matches(steps: u64, due: impl Fn(u64, Part) -> f64) -> u64 {
    let mut list = Vec::new();
    let mut view = View::new(u64::MAX);
    let mut same = 0;
    for t in 0..=steps {
        push(&mut list, t);
        view.reach(&Unit, t + 1);
        let merged = view.merge_by(&Unit, list.len() as u64, &due);
        view.parts = merged.parts;
        view.size = merged.size;
        let got: Vec<u64> = view.parts.iter().map(|p| p.first()).collect();
        if got == starts(&list) {
            same += 1;
        }
    }
    same
}

#[test]
fn push_reads_as_a_view_of_tree_nodes() {
    // At t = 9 the states 8, 4, 0 are the lines 8+2, 4+4, 0+4 (docs/MEMORY.md §5).
    let mut list = Vec::new();
    for t in 0..=9 {
        push(&mut list, t);
    }
    assert_eq!(list, vec![(true, 8), (true, 4), (false, 0)]);
}

#[test]
fn merging_by_due_from_the_last_message_is_the_rollback_push() {
    let steps = 20_000;
    let due = |t: u64, p: Part| (t + 1) as f64 / (1u64 << p.l) as f64 - p.i as f64;
    assert_eq!(matches(steps, due), steps + 1);
}

#[test]
fn measuring_from_the_first_message_is_wrong() {
    // docs/MEMORY.md §5.1: it matched push at only 481 of 20,001 steps.
    let steps = 20_000;
    let from_first = |t: u64, p: Part| (t as f64 - p.first() as f64) / (1u64 << p.l) as f64;
    let same = matches(steps, from_first);
    println!(
        "due from the first message matches push at {same} of {} steps",
        steps + 1
    );
    assert!(same < (steps + 1) / 10, "{same}");
}

/// Sizes that look like a chat's: leaves of 80..512 bytes, merged lines near the limit.
struct Bytes;

impl Texts for Bytes {
    fn text(&self, part: Part) -> Option<&str> {
        static PAD: [u8; 512] = [b'x'; 512];
        let n = if part.l == 0 {
            80 + (part.i * 7919 % 433) as usize
        } else {
            420 + (part.i * 104_729 % 92) as usize
        };
        std::str::from_utf8(&PAD[..n]).ok()
    }
}

/// Lines written anew at each message: from the first line that differs from the last call's
/// view to the end (the cache reads the common prefix).
fn rewritten(before: &[Part], after: &[Part]) -> usize {
    let common = before.iter().zip(after).take_while(|(a, b)| a == b).count();
    after.len() - common
}

#[test]
fn the_sawtooth_batches_merges_and_keeps_the_view_in_band() {
    let messages = 30_000u64;
    let high = 128_000u64;
    // Batched, as fit does: grow to high, then merge down to half at once.
    let mut view = View::new(high);
    let mut batched = 0usize;
    let mut primed = false;
    let mut counted = 0usize;
    for t in 0..messages {
        let before = view.parts.clone();
        view.reach(&Bytes, t + 1);
        if view.size > view.high || view.batch {
            let merged = view.merge(&Bytes, view.high / 2);
            view.parts = merged.parts;
            view.size = merged.size;
            view.batch = view.size > view.high / 2;
            primed = true;
        }
        assert!(view.size <= high, "over high at {t}: {}", view.size);
        if primed {
            assert!(
                view.size >= high / 2 - 1024,
                "under half at {t}: {}",
                view.size
            );
            batched += rewritten(&before, &view.parts);
            counted += 1;
        }
    }
    // Merging a little at each message, at a fixed size (push as is).
    let mut fixed = View::new(high);
    let mut each = 0usize;
    let mut counted_each = 0usize;
    for t in 0..messages {
        let before = fixed.parts.clone();
        fixed.reach(&Bytes, t + 1);
        if fixed.size > 96_000 {
            let merged = fixed.merge(&Bytes, 96_000);
            fixed.parts = merged.parts;
            fixed.size = merged.size;
        }
        if t >= messages / 10 {
            each += rewritten(&before, &fixed.parts);
            counted_each += 1;
        }
    }
    let per_batched = batched as f64 / counted as f64;
    let per_each = each as f64 / counted_each as f64;
    println!(
        "lines written anew per message: batched {per_batched:.1}, merged at each message {per_each:.1} ({} lines in the view at the end)",
        view.parts.len()
    );
    // docs/MEMORY.md §5.2: ~2 lines a message batched against ~53 merging at each one.
    assert!(
        per_batched * 10.0 <= per_each,
        "batched {per_batched:.1} vs each {per_each:.1}: under a tenth"
    );
    assert!(
        per_batched <= 3.0,
        "batched {per_batched:.1} lines a message"
    );
}
