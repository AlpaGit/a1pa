//! The fake Anthropic: its cache by its rules (docs/MEMORY.md §12.2), its calls as long as real
//! ones, each request after its turn in the connectors' single flight.

use std::collections::hash_map::RandomState;
use std::collections::{HashMap, VecDeque};
use std::hash::{BuildHasher, BuildHasherDefault, Hasher};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use alpaa_connectors::{FLIGHT_WAIT, Flights, Prefix};
use alpaa_core::{
    Ask, Block, BoxFuture, CacheCaps, Caps, End, Event, Kind, Provider, Say, Stop, Usage,
};
use parking_lot::Mutex;
use sha2::{Digest, Sha256};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender};
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

pub const LOOKBACK: usize = 20;
pub const TTL: Duration = Duration::from_secs(300);
/// From a request sent to its response's first byte: when the entry it writes is served.
pub const FIRST: Duration = Duration::from_millis(1_500);

#[derive(Default, Clone, Copy, Debug)]
pub struct Use {
    pub read: u64,
    pub write: u64,
    pub input: u64,
    pub n: u64,
}

impl Use {
    pub fn share(&self) -> f64 {
        self.read as f64 / (self.read + self.write + self.input).max(1) as f64
    }

    /// What the prefix cost, in units of an uncached byte: a read at `read` (0.05 or 0.1 of the
    /// input, as each model prices it), a write at `write` (1.25 for five minutes, 2 for an hour
    /// on Anthropic; 1.25 for thirty minutes, 2.5 for twelve hours on OpenAI), the rest at 1.
    pub fn cost(&self, read: f64, write: f64) -> f64 {
        self.read as f64 * read + self.write as f64 * write + self.input as f64
    }

    fn add(&mut self, read: u64, write: u64, input: u64) {
        self.read += read;
        self.write += write;
        self.input += input;
        self.n += 1;
    }
}

/// A unit of a request as the cache sees it: the system prompt or a block.
#[derive(Clone, Copy)]
struct Unit {
    digest: [u8; 16],
    size: u64,
    mark: bool,
}

impl Unit {
    fn of(text: &str, mark: bool) -> Unit {
        // SHA-256 runs in its own crate, built optimized: hashing every byte of every prefix in
        // this test's unoptimized build took a quarter of its time.
        let mut digest = [0; 16];
        digest.copy_from_slice(&Sha256::digest(text.as_bytes())[..16]);
        Unit {
            digest,
            size: text.len() as u64,
            mark,
        }
    }
}

/// What the last request of a lane (the compactions, the turns) sent, unit by unit: a unit
/// sending the same text at the same place takes its digest again instead of hashing it anew.
/// A view's blocks are the same from one request to the next, and hashing every byte of every
/// prefix took a seventh of the test.
#[derive(Default)]
struct Sent {
    system: Option<(Arc<str>, Unit)>,
    blocks: Vec<(String, Unit)>,
}

/// The lanes of `Sent`.
const COMPACTIONS: usize = 0;
const TURNS: usize = 1;

/// A key already as random as its hash: the cache's keys are chained digests.
#[derive(Default)]
struct Keyed(u64);

impl Hasher for Keyed {
    fn finish(&self) -> u64 {
        self.0
    }

    fn write(&mut self, _bytes: &[u8]) {
        unreachable!("the cache is keyed by u64 only")
    }

    fn write_u64(&mut self, key: u64) {
        self.0 = key;
    }
}

/// A response's length: 3 to 9 s, log-uniform, drawn from its input's digest.
fn length(digest: [u8; 16], salt: u8) -> Duration {
    let d = digest;
    let f = f64::from(u32::from_le_bytes([d[0] ^ salt, d[1], d[2], d[3]])) / f64::from(u32::MAX);
    Duration::from_secs_f64(3.0 * 3f64.powf(f))
}

/// What the cache holds and what the requests used.
#[derive(Default)]
pub struct Cache {
    /// Each prefix key's entry: served from, until.
    entries: HashMap<u64, (Instant, Instant), BuildHasherDefault<Keyed>>,
    pub turns: Use,
    pub compactions: Use,
    /// The goal's reviews (`alpaa_engine::goal`): their task, never in a cache, not counted.
    pub reviews: Use,
    /// Compactions in flight, now and at most.
    flying: usize,
    pub peak: usize,
    /// Requests single flight held back behind a leader, and the longest hold.
    pub held: usize,
    pub longest: Duration,
    /// When each compaction came, to tell what still runs while the chat rests.
    pub compacted_at: Vec<Instant>,
}

/// A turn as the chat plays it: what its call logs (its tool steps' calls and results, then the
/// reply), each at a time after the user's message.
pub struct Plan {
    pub at: Instant,
    pub entries: Vec<(Duration, Kind, String)>,
}

pub struct Anthropic {
    /// The goal's rounds still asked for by its reviewer.
    pub rounds: AtomicUsize,
    /// Turns played that no plan foresaw (a goal's relaunches).
    unplanned: AtomicUsize,
    pub cache: Mutex<Cache>,
    /// What each lane last sent (`Sent`).
    sent: Mutex<[Sent; 2]>,
    flights: Arc<Flights>,
    pub plans: Mutex<VecDeque<Plan>>,
    seed: RandomState,
    /// Simulated time per real time: 1 on a paused clock, more on a real one compressed.
    scale: u32,
    /// How long an entry lives past its last read: `TTL`, or another life (an hour, thirty
    /// minutes, twelve hours) for the longer caches it is measured against.
    ttl: Duration,
    /// The tools a turn's requests carry, counted in its prefix by their bytes (first, as
    /// Anthropic's prefix holds them), with these definitions more (None: counted in the key
    /// only, as the replay does by default).
    tools: Option<String>,
}

impl Anthropic {
    /// Its entries living `ttl` past their last read (docs/CONNECTORS.md §6.20).
    pub fn lasting(scale: u32, ttl: Duration) -> Arc<Anthropic> {
        Anthropic::with_tools(scale, ttl, None)
    }

    /// The same, a turn's tools counted by their bytes, `more` definitions added to them (a
    /// deviation measured before it is offered: docs/MEMORY.md §7).
    pub fn with_tools(scale: u32, ttl: Duration, more: Option<String>) -> Arc<Anthropic> {
        Arc::new(Anthropic {
            rounds: AtomicUsize::new(0),
            unplanned: AtomicUsize::new(0),
            cache: Mutex::new(Cache::default()),
            sent: Mutex::new(Default::default()),
            flights: Flights::new(FLIGHT_WAIT / scale),
            plans: Mutex::new(VecDeque::new()),
            seed: RandomState::new(),
            scale,
            ttl,
            tools: more,
        })
    }

    /// `d` of simulated time on this clock.
    pub fn time(&self, d: Duration) -> Duration {
        d / self.scale
    }

    /// A request's units: its system prompt (marked), then its blocks, each hashed unless lane
    /// `lane` last sent the same text at its place.
    fn units(&self, ask: &Ask, lane: usize) -> Vec<Unit> {
        let sent = &self.sent.lock()[lane];
        let mut out = Vec::with_capacity(ask.blocks.len() + 1);
        out.push(match &sent.system {
            Some((text, unit)) if **text == *ask.system => *unit,
            _ => Unit::of(&ask.system, true),
        });
        out.extend(
            ask.blocks
                .iter()
                .enumerate()
                .map(|(k, b)| match sent.blocks.get(k) {
                    Some((text, unit)) if *text == b.text => Unit {
                        mark: b.mark,
                        ..*unit
                    },
                    _ => Unit::of(&b.text, b.mark),
                }),
        );
        out
    }

    /// Lane `lane` sent `system` and `blocks`, as `units` (theirs, in order).
    fn remember(&self, lane: usize, system: Arc<str>, blocks: Vec<Block>, units: &[Unit]) {
        self.sent.lock()[lane] = Sent {
            system: units.first().map(|u| (system, *u)),
            blocks: blocks
                .into_iter()
                .map(|b| b.text)
                .zip(units.iter().skip(1).copied())
                .collect(),
        };
    }

    /// Accounts one request as Anthropic would: what it read from the cache, what it wrote to
    /// it, and what it sent past its last mark; and the entries it wrote, with when they serve.
    fn account(&self, ask: &Ask, units: &[Unit]) -> ((u64, u64, u64), Vec<(u64, Instant)>) {
        // A key names the whole prefix up to its unit: what it runs on (the tools come first in
        // Anthropic's prefix), then each unit's digest, chained.
        let mut h = self.seed.build_hasher();
        h.write(ask.pick.model.as_bytes());
        h.write_u8(u8::from(ask.tools.is_some()));
        // Each digest folded into the key before it: they are random already, so a multiply
        // mixes them as well as a keyed hash would.
        let mut key = h.finish();
        let keys: Vec<u64> = units
            .iter()
            .map(|u| {
                let (a, b) = u.digest.split_at(8);
                let half = |x: &[u8]| u64::from_le_bytes(x.try_into().unwrap());
                key = (key.rotate_left(23) ^ half(a)).wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ half(b);
                key
            })
            .collect();
        let marks: Vec<usize> = (0..units.len()).filter(|&k| units[k].mark).collect();
        let upto = |k: usize| -> u64 { units[..=k].iter().map(|u| u.size).sum() };
        let total = upto(units.len() - 1);
        let now = Instant::now();
        let (first, ttl) = (self.time(FIRST), self.time(self.ttl));
        let mut c = self.cache.lock();
        let served = |e: Option<&(Instant, Instant)>| {
            e.is_some_and(|&(from, until)| from <= now && now < until)
        };
        // The longest entry served within LOOKBACK of a mark.
        let mut hit: Option<usize> = None;
        for &m in &marks {
            for k in (m.saturating_sub(LOOKBACK - 1)..=m).rev() {
                if served(c.entries.get(&keys[k])) {
                    hit = Some(hit.map_or(k, |h| h.max(k)));
                    break;
                }
            }
        }
        if let Some(e) = hit.and_then(|h| c.entries.get_mut(&keys[h])) {
            e.1 = now + ttl;
        }
        let read = hit.map_or(0, upto);
        let last = marks.last().copied().unwrap_or(0);
        let write = upto(last).saturating_sub(read);
        // Each mark past the hit writes its entry, served once this response begins; one still
        // live there (written, or being written) stays as it is.
        let mut wrote = Vec::new();
        for &m in marks.iter().filter(|&&m| hit.is_none_or(|h| m > h)) {
            if c.entries
                .get(&keys[m])
                .is_none_or(|&(_, until)| until <= now)
            {
                c.entries.insert(keys[m], (now + first, now + ttl));
                wrote.push((keys[m], now + first));
            }
        }
        ((read, write, total - upto(last)), wrote)
    }

    /// The request's place in single flight, counting how long it was held behind a leader.
    async fn enter(&self, prefix: &Prefix) -> alpaa_connectors::Flight {
        let asked = Instant::now();
        let flight = self.flights.enter(prefix, self.time(self.ttl)).await;
        let held = asked.elapsed();
        if !held.is_zero() {
            let mut c = self.cache.lock();
            c.held += 1;
            c.longest = c.longest.max(held);
        }
        flight
    }

    /// A request stopped before its response began wrote nothing: its entries go.
    fn unwrite(&self, wrote: &[(u64, Instant)]) {
        let mut c = self.cache.lock();
        for (key, from) in wrote {
            if c.entries.get(key).is_some_and(|e| e.0 == *from) {
                c.entries.remove(key);
            }
        }
    }

    /// A compaction: one request. Its task is its own, never in a cache: not counted. Its line is
    /// dense, near the limit, as a real compactor writes it.
    async fn compaction(self: Arc<Self>, ask: Ask, stop: CancellationToken) -> End {
        let review = ask
            .blocks
            .iter()
            .find(|b| b.text.starts_with("Goal review: this call"));
        let Some(task) = ask
            .blocks
            .iter()
            .find(|b| b.text.starts_with("Compaction:"))
            .or(review)
        else {
            return End::ok("ok");
        };
        let review = review.is_some();
        let lost = || End::failed(Stop::Lost, "Stopped.");
        let prefix = Prefix::of(&ask, &[]);
        let mut flight = tokio::select! {
            f = self.enter(&prefix) => f,
            _ = stop.cancelled() => return lost(),
        };
        let units = self.units(&ask, COMPACTIONS);
        let ((read, write, input), wrote) = self.account(&ask, &units);
        let task_len = task.text.len();
        self.remember(COMPACTIONS, Arc::clone(&ask.system), ask.blocks, &units);
        {
            let mut c = self.cache.lock();
            let task = task_len as u64;
            if review {
                c.reviews.add(read, write, input.saturating_sub(task));
            } else {
                c.compactions.add(read, write, input.saturating_sub(task));
                c.compacted_at.push(Instant::now());
                c.flying += 1;
                c.peak = c.peak.max(c.flying);
            }
        }
        let digest = units.last().map_or([0; 16], |u| u.digest);
        let mut begun = false;
        let answered = tokio::select! {
            _ = async {
                tokio::time::sleep(self.time(FIRST)).await;
                flight.begun();
                begun = true;
                tokio::time::sleep(self.time(length(digest, 0) - FIRST)).await;
            } => true,
            _ = stop.cancelled() => false,
        };
        if !review {
            self.cache.lock().flying -= 1;
        }
        if !answered {
            if !begun {
                self.unwrite(&wrote);
            }
            return lost();
        }
        if review {
            // Not met yet while rounds are asked for (a goal working on its own, relaunch after
            // relaunch); then blocked: the user's next message resumes it, so every turn of a
            // chat reads the whole goal's block after its view, and every turn's end is
            // reviewed.
            let more = self
                .rounds
                .fetch_update(Ordering::SeqCst, Ordering::SeqCst, |n| n.checked_sub(1))
                .is_ok();
            return End::ok(if more {
                r#"{"verdict":"continue","reason":"the test still fails","next_step":"fix the test"}"#
            } else {
                r#"{"verdict":"blocked","reason":"the user's next message decides"}"#
            });
        }
        End::ok("x".repeat(380 + task_len % 120))
    }

    /// A turn: its agent loop sends one request per tool step, each its input so far (its end
    /// marked) after its turn in single flight, while the call logs what its plan says. Each step
    /// adds a zoom and the summary lines it gives, about 480 bytes.
    async fn turn(self: Arc<Self>, ask: Ask, events: UnboundedSender<Event>) -> End {
        // A turn the chat did not plan (a goal's relaunch): a few steps of work, then its reply.
        let plan = self.plans.lock().pop_front().unwrap_or_else(|| {
            let at = Instant::now();
            let k = self.unplanned.fetch_add(1, Ordering::SeqCst);
            let step = |s: u64, kind: Kind, text: String| (Duration::from_secs(s), kind, text);
            Plan {
                at,
                entries: vec![
                    step(4, Kind::Tool, format!("tool {k} run the tests")),
                    step(
                        6,
                        Kind::Echo,
                        format!("echo {k} {}", "test output ".repeat(60)),
                    ),
                    step(
                        9,
                        Kind::Agent,
                        format!("a1pa {k} {}", "a fix and its proof ".repeat(20)),
                    ),
                ],
            }
        });
        let logs = async {
            for (after, kind, text) in &plan.entries {
                tokio::time::sleep_until(plan.at + self.time(*after)).await;
                let _ = events.send(Event::Entry {
                    kind: *kind,
                    text: text.clone(),
                });
            }
        };
        let requests = async {
            // As the API connectors make them: once per call, from the call's own tools.
            let tools = ask.tools.as_ref().map(|t| t.specs()).unwrap_or_default();
            let prefix = Prefix::of(&ask, &tools);
            let sent = self.units(&ask, TURNS);
            let mut units = sent.clone();
            if let Some(more) = &self.tools {
                let defs = serde_json::to_string(&tools.iter().map(|t| {
                    serde_json::json!({ "name": t.name, "description": t.description, "input_schema": t.schema })
                }).collect::<Vec<_>>()).unwrap_or_default();
                units.insert(0, Unit::of(&format!("{defs}{more}"), false));
            }
            let seed = units.last().map_or([0; 16], |u| u.digest);
            let steps = plan.entries.iter().filter(|e| e.1 == Kind::Tool).count();
            for j in 0..=steps {
                if j > 0 {
                    // Only the request's end keeps its mark: the step before is no longer it.
                    if let Some(prev) = units.last_mut().filter(|_| j > 1) {
                        prev.mark = false;
                    }
                    let step = format!(
                        "tool_use zoom {{\"id\": {j}}} -> {}",
                        "a summary line ".repeat(30)
                    );
                    units.push(Unit::of(&step, true));
                }
                let mut flight = self.enter(&prefix).await;
                let ((read, write, input), _) = self.account(&ask, &units);
                self.cache.lock().turns.add(read, write, input);
                tokio::time::sleep(self.time(FIRST)).await;
                flight.begun();
                tokio::time::sleep(self.time(length(seed, j as u8 + 1) - FIRST)).await;
            }
            sent
        };
        let ((), sent) = tokio::join!(logs, requests);
        self.remember(TURNS, Arc::clone(&ask.system), ask.blocks, &sent);
        let _ = events.send(Event::Usage(Usage::default()));
        End::ok("")
    }
}

/// The fake Anthropic, shared with the calls it serves.
pub struct Fake(pub Arc<Anthropic>);

impl Provider for Fake {
    fn caps(&self, _model: &str) -> Caps {
        Caps {
            vision: true,
            tools: true,
            reasoning: true,
            context: 1_000_000,
            cache: CacheCaps {
                explicit: true,
                marks: 4,
                lookback: LOOKBACK as u32,
                ttl_ms: self.0.time(self.0.ttl).as_millis() as u64,
            },
            concurrency: 64,
            images: alpaa_core::ImageCaps::ANY,
            pdf_bytes: 0,
        }
    }

    fn call(
        &self,
        ask: Ask,
        events: UnboundedSender<Event>,
        _inbox: UnboundedReceiver<Say>,
        stop: CancellationToken,
    ) -> BoxFuture<'static, End> {
        let me = self.0.clone();
        if ask.tools.is_none() {
            Box::pin(me.compaction(ask, stop))
        } else {
            Box::pin(me.turn(ask, events))
        }
    }
}
