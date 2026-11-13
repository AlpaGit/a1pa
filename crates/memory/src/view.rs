//! Views: which lines merge, and how a view is rendered (docs/MEMORY.md §5).

use std::cmp::Ordering;
use std::collections::BinaryHeap;
use std::fmt::Write;

use alpaa_core::{Block, Part};

use crate::text::{flat, flat_into};

/// Lines per cache block in a rendered view.
pub const BLOCK: usize = 4;

/// What a view needs to know of the tree: which nodes are built, and their texts.
pub trait Texts {
    fn text(&self, part: Part) -> Option<&str>;

    fn built(&self, part: Part) -> bool {
        self.text(part).is_some()
    }

    /// A line's bytes as calls get it: none until built.
    fn size(&self, part: Part) -> u64 {
        self.text(part).map_or(0, |t| t.len() as u64)
    }
}

/// Nodes covering the chat to its end, oldest first.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct View {
    pub parts: Vec<Part>,
    /// Bytes of its built lines.
    pub size: u64,
    /// A batch is under way: it goes on at each message until the view is down to half.
    pub batch: bool,
    /// Past this many bytes, a batch starts.
    pub high: u64,
}

/// A merge's outcome.
pub struct Merged {
    pub parts: Vec<Part>,
    pub size: u64,
    /// Nodes merged away.
    pub gone: Vec<Part>,
}

#[derive(Clone, Copy)]
struct Pair {
    due: f64,
    k: usize,
    a: Part,
    b: Part,
}

impl PartialEq for Pair {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}

impl Eq for Pair {}

impl PartialOrd for Pair {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Pair {
    /// Most due first; at a tie, the oldest (leftmost).
    fn cmp(&self, other: &Self) -> Ordering {
        self.due
            .total_cmp(&other.due)
            .then_with(|| other.k.cmp(&self.k))
    }
}

impl View {
    pub fn new(high: u64) -> View {
        View {
            parts: Vec::new(),
            size: 0,
            batch: false,
            high,
        }
    }

    /// The message after its last line.
    pub fn end(&self) -> u64 {
        self.parts.last().map_or(0, |p| p.last() + 1)
    }

    /// The index of the line holding message `id` (its length when past the end).
    pub fn cover(&self, id: u64) -> usize {
        self.parts.partition_point(|p| p.last() < id)
    }

    /// The view to message `end`: its lines from it dropped, the messages up to it appended.
    pub fn reach(&mut self, texts: &impl Texts, end: u64) {
        let k = self.cover(end);
        for part in self.parts.drain(k..) {
            self.size -= texts.size(part);
        }
        for i in self.end()..end {
            let part = Part::leaf(i);
            self.parts.push(part);
            self.size += texts.size(part);
        }
    }

    /// Whether it holds `part` or a node under it, or will (past its end).
    pub fn holds(&self, part: Part) -> bool {
        let k = self.cover(part.first());
        k == self.parts.len() || self.parts[k].l <= part.l
    }

    /// Its most due pairs merged down to `low` bytes, as their built parents allow.
    ///
    /// A pair's due is `(T + 1) / 2^l − i`, `T` the view's end: its age since its **last**
    /// message, in its own line size. Measured from its first message, old pairs won near ties
    /// and merges rewrote old lines that should stay (docs/MEMORY.md §5.1). A heap of pairs over
    /// the view as a linked list: a view of thousands of lines merges in milliseconds.
    pub fn merge(&self, texts: &impl Texts, low: u64) -> Merged {
        self.merge_by(texts, low, |t, p| {
            (t + 1) as f64 / (1u64 << p.l) as f64 - p.i as f64
        })
    }

    /// `merge`, with any due: tests compare against the wrong one.
    pub fn merge_by(&self, texts: &impl Texts, low: u64, due: impl Fn(u64, Part) -> f64) -> Merged {
        let t = self.end();
        let n = self.parts.len();
        let mut view: Vec<Option<Part>> = self.parts.iter().copied().map(Some).collect();
        let mut next: Vec<usize> = (1..=n).collect();
        let mut prev: Vec<Option<usize>> = (0..n).map(|k| k.checked_sub(1)).collect();
        let mut heap = BinaryHeap::new();
        let mut gone = Vec::new();
        let offer = |heap: &mut BinaryHeap<Pair>,
                     view: &[Option<Part>],
                     next: &[usize],
                     k: Option<usize>| {
            let Some(k) = k else { return };
            let (Some(Some(a)), Some(Some(b))) =
                (view.get(k), next.get(k).and_then(|&j| view.get(j)))
            else {
                return;
            };
            let (a, b) = (*a, *b);
            if a.i % 2 != 0 || b.l != a.l || b.i != a.i + 1 || !texts.built(a.parent()) {
                return;
            }
            heap.push(Pair {
                due: due(t, a),
                k,
                a,
                b,
            });
        };
        for k in 0..n {
            offer(&mut heap, &view, &next, Some(k));
        }
        let mut size = self.size;
        while size > low {
            let Some(Pair { k, a, b, .. }) = heap.pop() else {
                break;
            };
            let j = next[k];
            if view[k] != Some(a) || view.get(j).copied().flatten() != Some(b) {
                continue;
            }
            let up = a.parent();
            size = size + texts.size(up) - texts.size(a) - texts.size(b);
            view[k] = Some(up);
            view[j] = None;
            next[k] = next[j];
            if let Some(p) = prev.get_mut(next[j]) {
                *p = Some(k);
            }
            gone.push(a);
            gone.push(b);
            offer(&mut heap, &view, &next, prev[k]);
            offer(&mut heap, &view, &next, Some(k));
        }
        Merged {
            parts: view.into_iter().flatten().collect(),
            size,
            gone,
        }
    }
}

/// A line of a view: `id+n|text`, newlines as spaces.
pub fn line(part: Part, text: &str) -> String {
    format!("{part}|{}", flat(text))
}

/// The view's lines built before message `end`, in blocks (docs/MEMORY.md §5.4): `<chat>`, then
/// blocks of `BLOCK` lines, the last whole one marked (else the opening one), then the rest with
/// `</chat>`, unmarked. One mark only.
pub fn render(texts: &impl Texts, parts: &[Part], end: u64) -> Vec<Block> {
    // Allocated: the call's blocks, each line written in its block in place (a view is rendered
    // at every call; a string per line, then their copy into the block, cost a sixth of the
    // engine's cache test, docs/MEMORY.md §12.2).
    let mut blocks = Vec::with_capacity(parts.len() / BLOCK + 2);
    blocks.push(Block::new("<chat>\n", false));
    let mut block = String::new();
    let mut lines = 0;
    for &p in parts.iter().filter(|p| p.last() < end) {
        let Some(text) = texts.text(p) else { continue };
        // A line's head, then its text flattened, as `line` writes it (a write into a string
        // never fails).
        block.reserve(text.len() + 24);
        let _ = write!(block, "{p}|");
        flat_into(&mut block, text);
        block.push('\n');
        lines += 1;
        if lines % BLOCK == 0 {
            blocks.push(Block::new(std::mem::take(&mut block), false));
        }
    }
    // The last whole block, else the opening one.
    blocks[lines / BLOCK].mark = true;
    block.push_str("</chat>\n");
    blocks.push(Block::new(block, false));
    blocks
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;

    struct All(HashMap<Part, String>);

    impl Texts for All {
        fn text(&self, part: Part) -> Option<&str> {
            self.0.get(&part).map(String::as_str)
        }
    }

    #[test]
    fn render_marks_the_last_whole_block() {
        let texts = All((0..10)
            .map(|i| (Part::leaf(i), format!("m{i}\nnext")))
            .collect());
        let parts: Vec<Part> = (0..10).map(Part::leaf).collect();
        let blocks = render(&texts, &parts, 10);
        assert_eq!(blocks.len(), 4);
        assert_eq!(blocks[0], Block::new("<chat>\n", false));
        assert_eq!(
            blocks[1].text,
            "0+1|m0 next\n1+1|m1 next\n2+1|m2 next\n3+1|m3 next\n"
        );
        assert!(!blocks[1].mark && blocks[2].mark && !blocks[3].mark);
        assert_eq!(blocks[3].text, "8+1|m8 next\n9+1|m9 next\n</chat>\n");
        assert_eq!(blocks.iter().filter(|b| b.mark).count(), 1);
        // Few lines: the opening block carries the mark.
        let blocks = render(&texts, &parts[..2], 2);
        assert!(blocks[0].mark);
        assert_eq!(blocks.len(), 2);
    }

    #[test]
    fn unbuilt_lines_and_lines_past_the_end_are_left_out() {
        let texts = All([(Part::leaf(0), "a".to_string())].into());
        let parts = vec![Part::leaf(0), Part::leaf(1), Part::leaf(2)];
        let blocks = render(&texts, &parts, 3);
        assert_eq!(
            blocks.last().map(|b| b.text.as_str()),
            Some("0+1|a\n</chat>\n")
        );
    }
}
