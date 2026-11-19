//! The memory's state and its synchronous steps: the tree's queues, the views' fitting
//! (docs/MEMORY.md §3, §4.1, §5).

use std::collections::{HashMap, HashSet};
use std::time::Duration;

use alpaa_core::{Admission, Part};
use tokio::sync::oneshot;
// The runtime's clock, not the system's: a paused clock (tests) moves the retries with it.
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

use super::root::Root;
use crate::store::{KeptView, NodeRecord, Store};
use crate::text::{LOST, NODE, flat};
use crate::view::{Texts, View};

/// The views' nodes and those above them, by slot.
pub struct Nodes<'a>(pub &'a HashMap<u64, String>);

impl Texts for Nodes<'_> {
    fn text(&self, part: Part) -> Option<&str> {
        self.0.get(&part.slot()).map(String::as_str)
    }
}

pub type Waiter = (u64, oneshot::Sender<Result<(), String>>);

/// Nodes with their sources.
pub type Sourced = Vec<(Part, String)>;

/// A node building: its side, what stops its calls (a stop, or its side paused), and its call's
/// admission: while it waits for room in its connector's queue, it holds no place for a node a
/// turn waits on.
pub struct Job {
    pub side: usize,
    pub token: CancellationToken,
    pub admission: Admission,
}

/// A node asked again after failures: not before `at`. A wait set while no turn waited on it is
/// skipped as soon as one does; one set while a turn waited holds (no loop on a dead fallback).
#[derive(Clone, Copy, Debug)]
pub struct Retry {
    pub at: Instant,
    pub failures: u32,
    pub urgent: bool,
}

/// What a node is made from.
pub enum Source {
    Text(String),
    /// Its message is damaged on disk: a placeholder stands in, so the tree goes on.
    Lost,
    /// Its message could not be read now (an IO error): asked again later.
    Unreadable(std::io::Error),
}

pub struct State {
    pub store: Store,
    /// Messages logged whole; `open`: pages after them, not whole yet.
    pub count: u64,
    pub open: u64,
    /// The texts of the views' nodes built and of those above them.
    pub nodes: HashMap<u64, String>,
    /// Nodes built whose record a write failed to log: logged again with the next nodes.
    pub unsaved: HashMap<u64, NodeRecord>,
    /// The chat's view (turns') and the compactions'.
    pub view: View,
    pub seen: View,
    /// Nodes not built whose halves are, by side and level, in order.
    pub ready: [Vec<Vec<u64>>; 2],
    /// Nodes building, by slot.
    pub busy: HashMap<u64, Job>,
    /// Nodes whose last try failed, by slot.
    pub retry: HashMap<u64, Retry>,
    /// Lines too long a node got so far, by slot: kept when its slot is let go.
    pub tries: HashMap<u64, Vec<String>>,
    /// The side of nodes not built, by their last message.
    pub sides: HashMap<u64, usize>,
    /// Why each side is held (None: it builds). Only the user holds a side: an import paused,
    /// or an imported conversation nothing has been written in since.
    pub hold: [Option<String>; 2],
    /// Smart-Compact off (docs/MEMORY.md §9 bis): nothing builds, on any side, and no turn
    /// waits.
    pub off: bool,
    /// Messages before this one were logged while Smart-Compact was off: their nodes build in
    /// the background, as an import's (side 1), and no turn waits for them.
    pub behind: u64,
    pub done: bool,
    /// Turns waiting until the chat's messages before an end are built.
    pub waiters: Vec<Waiter>,
    /// The conversation's own state, saved with the views.
    pub blob: Vec<u8>,
    /// When the pending timer pumps again, if one is set.
    pub timer: Option<Instant>,
}

impl State {
    pub fn texts(&self) -> Nodes<'_> {
        Nodes(&self.nodes)
    }

    /// Of a node a view or a node above it may need.
    pub fn built(&self, part: Part) -> bool {
        self.nodes.contains_key(&part.slot())
    }

    /// Node `part`'s text, kept or from its log; None: not built (or unreadable, logged).
    pub fn node(&self, part: Part) -> Option<String> {
        if let Some(t) = self.nodes.get(&part.slot()) {
            return Some(t.clone());
        }
        if let Some(r) = self.unsaved.get(&part.slot()) {
            return Some(r.text.clone());
        }
        self.store.node(part).unwrap_or_else(|e| {
            tracing::error!("reading node {part}: {e}");
            None
        })
    }

    /// Message `i`; None past the last whole one; an error if it can't be read.
    pub fn read(&self, i: u64) -> std::io::Result<Option<Root>> {
        if i >= self.count {
            return Ok(None);
        }
        Ok(self.store.message(i)?.map(|r| Root::from_record(i, r)))
    }

    /// Message `i`; None if it is not in the chat or can't be read (logged).
    pub fn message(&self, i: u64) -> Option<Root> {
        self.read(i).unwrap_or_else(|e| {
            tracing::error!("reading message {i}: {e}");
            None
        })
    }

    /// What node `part` is made from: its message (or the line it was logged with), or its
    /// halves' lines joined by a newline.
    pub fn source(&self, part: Part) -> Source {
        match part.halves() {
            None => match self.read(part.i) {
                Ok(Some(r)) => Source::Text(r.line.clone().unwrap_or_else(|| r.show())),
                Ok(None) => Source::Lost,
                Err(e) if e.kind() == std::io::ErrorKind::InvalidData => Source::Lost,
                Err(e) => Source::Unreadable(e),
            },
            Some([a, b]) => {
                let half = |h: Part| self.node(h).unwrap_or_else(|| LOST.to_string());
                Source::Text(flat(&half(a)) + "\n" + &flat(&half(b)))
            }
        }
    }

    /// The view under `part`, down from it, keeping the built nodes met: those of `keys`
    /// (None: any built), or messages.
    pub fn down(&mut self, part: Part, keys: Option<&HashSet<u64>>, out: &mut Vec<Part>) {
        let slot = part.slot();
        let text = self.node(part);
        let built = text.is_some();
        if let Some(t) = text {
            self.nodes.insert(slot, t);
        }
        if part.l == 0 || (built && keys.is_none_or(|k| k.contains(&slot))) {
            out.push(part);
            return;
        }
        if let Some([a, b]) = part.halves() {
            self.down(a, keys, out);
            self.down(b, keys, out);
        }
    }

    /// A view as kept (None: the highest nodes built).
    pub fn open(&mut self, kept: Option<&KeptView>) -> (Vec<Part>, u64, bool) {
        let keys: Option<HashSet<u64>> = kept.map(|k| k.parts.iter().map(|p| p.slot()).collect());
        let mut parts = Vec::new();
        for root in Part::roots(self.count) {
            self.down(root, keys.as_ref(), &mut parts);
        }
        let texts = self.texts();
        let size = parts.iter().map(|&p| texts.size(p)).sum();
        (parts, size, kept.is_some_and(|k| k.batch))
    }

    /// The nodes under `part` not built whose sources are: only nodes not built and their
    /// halves are visited.
    pub fn todo(&self, part: Part, out: &mut Vec<Part>) {
        if self.built(part) {
            return;
        }
        match part.halves() {
            None => out.push(part),
            Some(halves) => {
                if halves.iter().all(|&h| self.built(h)) {
                    out.push(part);
                }
                for h in halves {
                    self.todo(h, out);
                }
            }
        }
    }

    /// Node `part`'s side: 1 if its last message is imported, or was logged while Smart-Compact
    /// was off (`behind`), else 0.
    pub fn side(&mut self, part: Part) -> usize {
        let last = part.last();
        // Behind: known without a read, and kept nowhere (a memory opened off holds many).
        if last < self.behind {
            return 1;
        }
        if let Some(&s) = self.sides.get(&last) {
            return s;
        }
        let s = usize::from(self.message(last).is_some_and(|r| r.imported));
        self.sides.insert(last, s);
        s
    }

    /// A node ready (on), or no more (built).
    pub fn ready(&mut self, part: Part, on: bool) {
        let side = self.side(part);
        let levels = &mut self.ready[side];
        let l = part.l as usize;
        if levels.len() <= l {
            levels.resize(l + 1, Vec::new());
        }
        let q = &mut levels[l];
        let a = q.partition_point(|&x| x < part.i);
        let present = q.get(a) == Some(&part.i);
        if on && !present {
            q.insert(a, part.i);
        } else if !on && present {
            q.remove(a);
        }
    }

    /// The message of the (k+1)th message not built of a side, else the count.
    pub fn first(&self, k: usize, side: usize) -> u64 {
        self.ready[side]
            .first()
            .and_then(|q| q.get(k))
            .copied()
            .unwrap_or(self.count)
    }

    /// The side's summaries in flight, queued or running.
    pub fn in_flight(&self, side: usize) -> usize {
        self.busy.values().filter(|j| j.side == side).count()
    }

    /// The side's summaries that run: not those waiting for room in their connector's queue.
    pub fn running(&self, side: usize) -> usize {
        self.busy
            .values()
            .filter(|j| j.side == side && !j.admission.queued())
            .count()
    }

    /// Whether node `p` finds every place taken. A node a turn waits on counts only the
    /// summaries that run, so it starts beside those queued behind other conversations' calls
    /// (docs/MEMORY.md §4.1); the others count every summary in flight, which bounds what a
    /// conversation queues, and holds in RAM.
    fn full(&mut self, p: Part, side: usize, jobs: usize) -> bool {
        let taken = if self.urgent(p) {
            self.running(side)
        } else {
            self.in_flight(side)
        };
        taken >= jobs
    }

    /// The call node `p` runs now: what tells whether it waits for room.
    pub fn track(&mut self, p: Part, admission: &Admission) {
        if let Some(job) = self.busy.get_mut(&p.slot()) {
            // Shared: the memory reads the mark that the connector sets.
            job.admission = admission.clone();
        }
    }

    /// Of each side not held, the nodes ready up to its `jobs`-th message not built, in the
    /// order the messages came (`ctx`; at a tie, a merge first; while a turn waits on a leaf
    /// without a place, its leaves before any merge). Answers the nodes whose source
    /// fits (built at once, no call; merges even while every slot is taken) and the jobs to
    /// start while a place is free (`full`; marked busy, each with its token, a child of
    /// `stop`). A node asked again after a failure waits for its time, unless a turn waits on
    /// it.
    pub fn starts(
        &mut self,
        jobs: usize,
        stop: &CancellationToken,
        again: Duration,
    ) -> (Sourced, Vec<(Part, String, CancellationToken)>) {
        let now = Instant::now();
        let mut free = Vec::new();
        let mut started = Vec::new();
        for side in 0..2 {
            if self.off || self.hold[side].is_some() {
                continue;
            }
            let end = self.first(jobs.saturating_sub(1), side);
            let mut next = Vec::new();
            for (l, q) in self.ready[side].iter().enumerate() {
                for &i in q {
                    let p = Part::new(l as u32, i);
                    if p.ctx() > end {
                        break;
                    }
                    next.push(p);
                }
            }
            next.sort_by(|a, b| a.ctx().cmp(&b.ctx()).then(b.l.cmp(&a.l)));
            // A turn waits on a leaf that holds no place yet: the places that free go to the
            // leaves it waits on, and a merge waits for them, whatever its `ctx` (docs/MEMORY.md
            // §4.1). Each leaf built readies a merge of a smaller `ctx` than the next leaf: in
            // `ctx` order, those merges would take every place, and the turn would wait for them.
            // Only while the view holds in its budget: past `high`, or in a batch, the merges it
            // needs go in `ctx` order again, so that a long backlog never leaves the view over
            // its budget by all of its leaves.
            let in_budget = !self.view.batch && self.view.size <= self.view.high;
            let leaf_waits = in_budget
                && next.iter().any(|&p| {
                    p.l == 0
                        && !self.busy.contains_key(&p.slot())
                        && self
                            .retry
                            .get(&p.slot())
                            .is_none_or(|r| r.at <= now || !r.urgent)
                        && self.urgent(p)
                });
            for p in next {
                if self.done {
                    break;
                }
                let slot = p.slot();
                if self.busy.contains_key(&slot) {
                    continue;
                }
                if let Some(r) = self.retry.get(&slot).copied()
                    && r.at > now
                    && (r.urgent || !self.urgent(p))
                {
                    continue;
                }
                // A merge's source is in RAM, a message's on disk: with every slot taken, only
                // merges are looked at (those that fit need none).
                if p.l == 0 && self.full(p, side, jobs) {
                    continue;
                }
                match self.source(p) {
                    Source::Text(text) if text.len() <= NODE => free.push((p, text)),
                    Source::Text(text) => {
                        if (!leaf_waits || p.l == 0) && !self.full(p, side, jobs) {
                            let token = stop.child_token();
                            self.busy.insert(
                                slot,
                                Job {
                                    side,
                                    token: token.clone(),
                                    // Holds a place until its call says it waits for room.
                                    admission: Admission::new(),
                                },
                            );
                            started.push((p, text, token));
                        }
                    }
                    Source::Lost => {
                        tracing::warn!(
                            "node {p}: its message is damaged on disk; a placeholder line stands in"
                        );
                        free.push((p, LOST.to_string()));
                    }
                    Source::Unreadable(e) => {
                        tracing::warn!(
                            "node {p}: its message can't be read now ({e}); asked again later"
                        );
                        let failures = self.retry.get(&slot).map_or(0, |r| r.failures);
                        self.retry.insert(
                            slot,
                            Retry {
                                at: now + again,
                                failures,
                                urgent: false,
                            },
                        );
                    }
                }
            }
        }
        (free, started)
    }

    /// The earliest time a node waiting after a failure may start, past now.
    pub fn next_retry(&self) -> Option<Instant> {
        let now = Instant::now();
        self.retry
            .iter()
            .filter(|(slot, r)| r.at > now && !self.busy.contains_key(slot))
            .map(|(_, r)| r.at)
            .min()
    }

    /// Nodes built: logged in one write (with any a failed write left), kept. Answers them. A
    /// node whose write fails is built all the same (the tree goes on) and logged again with the
    /// next nodes; the inspector counts it as unsaved.
    pub fn store_nodes(&mut self, parts: Vec<(Part, String)>) -> Vec<Part> {
        let mut recs: Vec<NodeRecord> = self.unsaved.drain().map(|(_, r)| r).collect();
        recs.extend(parts.iter().map(|(p, t)| NodeRecord {
            l: p.l,
            i: p.i,
            text: t.clone(),
        }));
        if let Err(e) = self.store.append_nodes(&recs) {
            tracing::error!(
                "logging {} nodes: {e}; kept in memory until a later write logs them",
                recs.len()
            );
            self.unsaved = recs
                .into_iter()
                .map(|r| (Part::new(r.l, r.i).slot(), r))
                .collect();
        }
        for (p, text) in &parts {
            self.ready(*p, false);
            let bytes = text.len() as u64;
            self.nodes.insert(p.slot(), text.clone());
            // A right half ends where its parent ends: the parent's side is its own, kept for
            // it rather than read back from the disk. A left half's last message ends no node
            // still to build.
            if p.i % 2 == 0 {
                self.sides.remove(&p.last());
            }
            self.retry.remove(&p.slot());
            self.tries.remove(&p.slot());
            if p.l == 0 {
                for view in [&mut self.view, &mut self.seen] {
                    if p.i < view.end() {
                        view.size += bytes;
                    }
                }
            }
        }
        for (p, _) in &parts {
            let up = p.parent();
            if self.built(p.sibling()) && !self.built(up) {
                self.ready(up, true);
            }
        }
        parts.into_iter().map(|(p, _)| p).collect()
    }

    /// Each view to its end; a batch starts as a view passes `high`, or goes on at a message
    /// (`next`) if a missing parent stopped it. Between messages, only a whole batch, to half or,
    /// as parents not built keep it over, by `high`: each change makes every call after write the
    /// view anew. A node merged away that no view holds, nor one under it, is let go.
    ///
    /// The views are saved when a merge changes them (or a batch starts or ends): lines appended
    /// at the end are messages, which loading restores on its own.
    pub fn fit(&mut self, next: bool) {
        let mut gone = Vec::new();
        let mut changed = false;
        let seen_end = (0..2)
            .filter(|&s| self.hold[s].is_none())
            .map(|s| self.first(0, s))
            .fold(self.count, u64::min);
        let count = self.count;
        {
            let texts = Nodes(&self.nodes);
            self.view.reach(&texts, count);
            self.seen.reach(&texts, seen_end);
        }
        for which in 0..2 {
            let texts = Nodes(&self.nodes);
            let view = if which == 0 {
                &mut self.view
            } else {
                &mut self.seen
            };
            let batch = view.batch;
            if view.size > view.high || (next && view.batch) {
                let merged = view.merge(&texts, view.high / 2);
                if next || merged.size <= (view.high / 2).max(view.size.saturating_sub(view.high)) {
                    changed |= !merged.gone.is_empty();
                    view.parts = merged.parts;
                    view.size = merged.size;
                    gone.extend(merged.gone);
                }
                view.batch = view.size > view.high / 2;
            }
            changed |= view.batch != batch;
        }
        for p in gone {
            if !self.view.holds(p) && !self.seen.holds(p) {
                self.nodes.remove(&p.slot());
            }
        }
        if changed {
            self.save();
        }
        self.check_waiters();
    }

    /// Saves the views and the conversation's state.
    pub fn save(&self) {
        let kept = |v: &View| KeptView {
            parts: v.parts.clone(),
            batch: v.batch,
        };
        if let Err(e) = self
            .store
            .save(kept(&self.view), kept(&self.seen), self.blob.clone())
        {
            tracing::error!("saving the views: {e}");
        }
    }

    /// Answers the turns whose messages are all built (or the memory stopped).
    pub fn check_waiters(&mut self) {
        let first = self.first(0, 0);
        let (done, off) = (self.done, self.off);
        let mut keep = Vec::new();
        for (end, tx) in self.waiters.drain(..) {
            if done {
                let _ = tx.send(Err("Stopped.".into()));
            } else if first >= end || off {
                let _ = tx.send(Ok(()));
            } else if !tx.is_closed() {
                keep.push((end, tx));
            }
        }
        self.waiters = keep;
    }

    /// A turn waits on this leaf, or on a running merge occupying the slot its first leaf needs.
    /// One merge gets rescue: freeing one slot lets the queued leaf start, without doubling
    /// every merge at once. The smallest slot makes this choice deterministic. A merge waiting
    /// for room in its connector's queue holds no place: rescuing it would free none.
    pub fn urgent(&mut self, part: Part) -> bool {
        let first = self.first(0, 0);
        let blocks_leaf = part.l > 0
            && self.busy.contains_key(&part.slot())
            && !self.busy.contains_key(&Part::leaf(first).slot())
            // Part::slot is even for leaves and odd for merges; no tree traversal is needed.
            && self.busy.iter()
                .filter(|(slot, job)| **slot % 2 == 1 && job.side == 0 && !job.admission.queued())
                .map(|(slot, _)| *slot)
                .min() == Some(part.slot());
        (part.l == 0 || blocks_leaf)
            && self.waiters.iter().any(|(end, tx)| {
                !tx.is_closed()
                    && if part.l == 0 {
                        part.first() < *end
                    } else {
                        first < *end
                    }
            })
            && self.side(part) == 0
    }
}
