//! What turns, tools and the inspector read from the memory (docs/MEMORY.md §5.4, §7).

use alpaa_core::{Block, Part};

use super::{HIGH, Line, Memory, PICS, Pending, Root, Snapshot, Status};
use crate::store::ImageId;
use crate::text::{LOST, WAIT, flat, page_from};
use crate::view::{line, render};

fn pending(st: &super::state::State, end: u64) -> Pending {
    let mut pending = Pending {
        leaves: st.ready[0]
            .first()
            .map_or(0, |q| q.partition_point(|&i| i < end)),
        ..Pending::default()
    };
    for (&slot, job) in &st.busy {
        if job.side != 0 {
            continue;
        }
        if slot % 2 == 1 {
            pending.building_merges += 1;
        } else if slot / 2 < end {
            pending.building_leaves += 1;
        }
    }
    pending
}

/// Pages `[start, end)`, one message, that a call gets `less` bytes smaller than the journal
/// holds them (`Memory::whole_sent`). Copied: three plain numbers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sent {
    pub start: u64,
    pub end: u64,
    pub less: u64,
}

impl Memory {
    /// Message `i`; None past the last one or if it can't be read (`try_message` says why).
    pub fn message(&self, i: u64) -> Option<Root> {
        self.shared().state.lock().message(i)
    }

    /// Message `i`; None past the last one; an error (`InvalidData`: damaged on disk) if it can't
    /// be read, for the app to show a placeholder in its place.
    pub fn try_message(&self, i: u64) -> std::io::Result<Option<Root>> {
        self.shared().state.lock().read(i)
    }

    /// The first message from `from` on from which those to the end go whole in a call: `HIGH`
    /// bytes and `PICS` images at most (the last always).
    pub fn whole(&self, from: u64) -> u64 {
        self.whole_sent(from, &[])
    }

    /// `whole`, for a call that gets some messages at another size than the journal's: each of
    /// `sent` says its pages go `less` bytes smaller (a large file named by where it is kept,
    /// for a coding agent), and so go whole or not at all. With none, `whole` itself.
    pub fn whole_sent(&self, from: u64, sent: &[Sent]) -> u64 {
        let st = self.shared().state.lock();
        let (mut k, mut size, mut pics) = (st.count, 0u64, 0usize);
        while k > from {
            let unit = sent
                .iter()
                .find(|s| s.end == k && s.start >= from && s.start < s.end);
            if let Some(unit) = unit {
                // Its pages read until it is known not to fit, then whole or none of it.
                let (mut bytes, mut images, mut fits) = (0u64, 0usize, true);
                for i in unit.start..k {
                    let Some(root) = st.message(i) else {
                        return k;
                    };
                    bytes += root.size();
                    images += root.images.len();
                    if size + bytes.saturating_sub(unit.less) > HIGH || pics + images > PICS {
                        fits = false;
                        break;
                    }
                }
                if fits {
                    size += bytes.saturating_sub(unit.less);
                    pics += images;
                    k = unit.start;
                    continue;
                }
                if k < st.count {
                    return k;
                }
                // The last message, still past the call's room: by its pages, as the journal
                // holds them, as any message.
            }
            let Some(root) = st.message(k - 1) else {
                return k;
            };
            size += root.size();
            pics += root.images.len();
            if k < st.count && (size > HIGH || pics > PICS) {
                return k;
            }
            k -= 1;
        }
        k
    }

    /// The pages `[a, b)` as a model gets them: one text, their images. A page damaged on disk
    /// reads as a placeholder.
    pub fn say(&self, a: u64, b: u64) -> (String, Vec<ImageId>) {
        let st = self.shared().state.lock();
        let mut text = String::new();
        let mut images = Vec::new();
        for i in a..b.min(st.count) {
            match st.read(i) {
                Ok(Some(r)) => {
                    text.push_str(&r.text);
                    images.extend(r.images);
                }
                Ok(None) => {}
                Err(e) => {
                    tracing::error!("reading message {i}: {e}");
                    text.push_str(LOST);
                }
            }
        }
        (text, images)
    }

    /// The chat's view before message `end`, in cache blocks (docs/MEMORY.md §5.4).
    pub fn view(&self, end: u64) -> Vec<Block> {
        let st = self.shared().state.lock();
        render(&st.texts(), &st.view.parts, end)
    }

    /// The chat's view before `end`, coarser so as to fit in `budget` bytes, for a model whose
    /// context can't hold the view (docs/MEMORY.md §7): a copy of the view merged further, as
    /// built parents allow, in the same order as batches. Never saved; the view itself is
    /// untouched. If even the coarsest lines built pass the budget, those are answered.
    pub fn view_within(&self, end: u64, budget: u64) -> Vec<Block> {
        let st = self.shared().state.lock();
        let texts = st.texts();
        let bytes = |blocks: &[Block]| blocks.iter().map(|b| b.text.len() as u64).sum::<u64>();
        let blocks = render(&texts, &st.view.parts, end);
        if bytes(&blocks) <= budget {
            return blocks;
        }
        let mut copy = st.view.clone();
        copy.parts.retain(|p| p.last() < end);
        copy.size = copy
            .parts
            .iter()
            .map(|&p| crate::view::Texts::size(&texts, p))
            .sum();
        // Sizes count line texts; rendering adds heads and newlines: aim lower until it fits.
        let mut low = budget;
        let mut best = blocks;
        for _ in 0..16 {
            let merged = copy.merge(&texts, low);
            let blocks = render(&texts, &merged.parts, end);
            let got = bytes(&blocks);
            // Over the target after merging: no pair left has its parent built.
            let stuck = merged.size > low;
            copy.parts = merged.parts;
            copy.size = merged.size;
            best = blocks;
            if got <= budget || stuck {
                break;
            }
            low = low.saturating_sub(got - budget + 64);
        }
        best
    }

    /// The zoom tool: a message whole (n = 1, a long one a page from character `at`), else the
    /// two lines under `id+n` (docs/MEMORY.md §7.1).
    pub fn zoom(&self, id: u64, n: u64, at: usize) -> String {
        let st = self.shared().state.lock();
        // Checked before any arithmetic: `id + n` may be anything a model writes.
        let valid =
            n.is_power_of_two() && id.is_multiple_of(n) && id < st.count && n <= st.count - id;
        let Some(part) = Part::named(id, n).filter(|_| valid) else {
            let roots: Vec<String> = Part::roots(st.count).iter().map(Part::to_string).collect();
            return format!(
                "No line {id}+{n}: n is a power of 2, id a multiple of n. The tree's roots: {}.",
                roots.join(", ")
            );
        };
        match part.halves() {
            None => match st.read(id) {
                Ok(Some(mut root)) => {
                    root.text = page_from(&root.text, at);
                    if at > 0 {
                        root.images.clear();
                    }
                    format!("{id}+0|{}", root.show())
                }
                Ok(None) => format!("No message {id}."),
                Err(e) => {
                    tracing::error!("reading message {id}: {e}");
                    format!("{id}+0|{LOST}")
                }
            },
            Some(halves) => halves
                .iter()
                .map(|&h| line(h, &st.node(h).unwrap_or_else(|| WAIT.to_string())))
                .collect::<Vec<_>>()
                .join("\n"),
        }
    }

    /// The date tool: when message `id` was written, local time.
    pub fn date(&self, id: u64) -> String {
        match self.message(id) {
            Some(r) => match chrono::DateTime::from_timestamp_millis(r.date) {
                Some(utc) => utc
                    .with_timezone(&chrono::Local)
                    .format("%Y-%m-%d %H:%M:%S")
                    .to_string(),
                None => format!("No date for message {id}."),
            },
            None => format!("No message {id}."),
        }
    }

    /// Missing conversation-side leaves before `end`, and the work occupying its slots.
    /// Reads the sorted ready queue and running jobs only, without walking the tree or disk.
    pub fn pending(&self, end: u64) -> Pending {
        let st = self.shared().state.lock();
        pending(&st, end)
    }

    /// The oldest live wait and its missing summaries, or all pending leaves without a wait.
    /// One lock, no allocation, disk read or tree traversal, even for a long conversation.
    pub fn status(&self) -> Status {
        let st = self.shared().state.lock();
        let waiting_before = st
            .waiters
            .iter()
            .filter(|(_, tx)| !tx.is_closed())
            .map(|(end, _)| *end)
            .min();
        Status {
            count: st.count,
            waiting_before,
            pending: pending(&st, waiting_before.unwrap_or(st.count)),
            queued_nodes: st.ready.iter().flatten().map(Vec::len).sum(),
            view_bytes: st.view.size,
            seen_bytes: st.seen.size,
        }
    }

    pub fn snapshot(&self) -> Snapshot {
        let st = self.shared().state.lock();
        Snapshot {
            count: st.count,
            view: st
                .view
                .parts
                .iter()
                .map(|&p| Line {
                    part: p,
                    text: st.nodes.get(&p.slot()).cloned(),
                })
                .collect(),
            view_bytes: st.view.size,
            seen_lines: st.seen.parts.len(),
            seen_bytes: st.seen.size,
            building: st.busy.len(),
            waiting: st.ready.iter().flatten().map(Vec::len).sum(),
            held: st.nodes.len(),
            unsaved: st.unsaved.len(),
        }
    }

    /// What this chat's memory says of it, for another conversation the user joins it to: each
    /// line's text alone, oldest first, without the names that open it (they would open nothing
    /// there). `coarsest`: the compactions' view (16 to 32 KB), the coarsest the memory keeps,
    /// which covers the whole chat in lines already summarized (its key points: no model call);
    /// else the turns' view (64 to 128 KB). Both are kept up to date as the chat goes, so neither
    /// walks the tree, and a line not built yet says nothing. Reads only: neither view changes,
    /// and what is read from the disk is not kept in RAM.
    pub fn lines_for(&self, coarsest: bool) -> Vec<String> {
        let st = self.shared().state.lock();
        let view = if coarsest { &st.seen } else { &st.view };
        // Allocated: the lines handed out, one per view line (a few dozen to a few hundred).
        view.parts
            .iter()
            .filter_map(|&p| st.node(p))
            .map(|t| flat(&t))
            .collect()
    }

    /// The nodes of level `l` built, in order, from the `from`-th (memory inspector).
    pub fn level(&self, l: u32, from: u64, limit: usize) -> Vec<(Part, String)> {
        let st = self.shared().state.lock();
        if l >= 64 {
            return Vec::new();
        }
        // Nodes of level l wholly in the chat: the arithmetic below never overflows.
        let whole = st.count >> l;
        let mut out = Vec::new();
        let mut i = from;
        while out.len() < limit && i < whole {
            let p = Part::new(l, i);
            if let Some(t) = st.node(p) {
                out.push((p, t));
            }
            i += 1;
        }
        out
    }
}
