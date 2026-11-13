//! Single flight per cached prefix (docs/MEMORY.md §6).
//!
//! A marked block ends a prefix the provider caches. A call whose prefix no call cached within
//! the TTL leads; a call whose prefix a leader is writing waits until the leader's response
//! begins (only then can it read the entry), else both would pay the write. A call leads only
//! once it is actually sent. Entries live the TTL from their last read and go least lately used
//! first. a1pa bounds the wait: a leader whose response has not begun after `wait` (stuck,
//! or failed without saying so) no longer holds anyone back.

use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, LazyLock, Mutex, MutexGuard};
use std::time::Duration;

use alpaa_core::{Ask, ToolSpec};
use tokio::sync::watch;
use tokio::time::Instant;

/// How long a call waits on a leader whose response has not begun, at most.
pub const WAIT: Duration = Duration::from_secs(8);

static SHARED: LazyLock<Arc<Flights>> = LazyLock::new(|| Flights::new(WAIT));

/// The prefixes cached and being written, shared by every call of a process (each key holds
/// the connector, so accounts never share an entry).
pub struct Flights {
    cache: Mutex<Cache>,
    wait: Duration,
}

#[derive(Default)]
struct Cache {
    entries: HashMap<u64, Entry>,
    /// Least lately used first: sequence number to key.
    order: BTreeMap<u64, u64>,
    seq: u64,
}

struct Entry {
    until: Instant,
    /// While its leader's response has not begun: what waiters wait on.
    ready: Option<watch::Receiver<bool>>,
    seq: u64,
    leader: u64,
}

impl Cache {
    fn live(&self, key: u64, now: Instant) -> bool {
        self.entries
            .get(&key)
            .is_some_and(|e| e.ready.is_some() || e.until > now)
    }

    fn touch(&mut self, key: u64) {
        self.seq += 1;
        let seq = self.seq;
        if let Some(e) = self.entries.get_mut(&key) {
            self.order.remove(&e.seq);
            e.seq = seq;
            self.order.insert(seq, key);
        }
    }

    fn remove(&mut self, key: u64) {
        if let Some(e) = self.entries.remove(&key) {
            self.order.remove(&e.seq);
        }
    }
}

/// A request's place in single flight: its response began, or it ended. Dropped, it ends: a
/// leader dropped at once frees its waiters before writing anything.
#[must_use]
pub struct Flight {
    lead: Option<Lead>,
}

struct Lead {
    flights: Arc<Flights>,
    key: u64,
    id: u64,
    ttl: Duration,
    tx: watch::Sender<bool>,
}

impl Flight {
    fn none() -> Flight {
        Flight { lead: None }
    }

    /// Its response began: the entry is readable now.
    pub fn begun(&mut self) {
        if let Some(lead) = self.lead.take() {
            let mut cache = lead.flights.lock();
            if let Some(e) = cache
                .entries
                .get_mut(&lead.key)
                .filter(|e| e.leader == lead.id)
            {
                e.ready = None;
                e.until = Instant::now() + lead.ttl;
            }
            drop(cache);
            lead.tx.send_replace(true);
        }
    }

    /// It ended without a response: the entry was never written.
    pub fn end(&mut self) {
        if let Some(lead) = self.lead.take() {
            let mut cache = lead.flights.lock();
            if cache
                .entries
                .get(&lead.key)
                .is_some_and(|e| e.leader == lead.id && e.ready.is_some())
            {
                cache.remove(lead.key);
            }
            drop(cache);
            lead.tx.send_replace(true);
        }
    }

    #[cfg(test)]
    pub(crate) fn leads(&self) -> bool {
        self.lead.is_some()
    }
}

impl Drop for Flight {
    fn drop(&mut self) {
        self.end();
    }
}

impl Flights {
    /// A cache of its own (tests, or an engine that wants one per something).
    pub fn new(wait: Duration) -> Arc<Flights> {
        Arc::new(Flights {
            cache: Mutex::new(Cache::default()),
            wait,
        })
    }

    /// The process's cache, which connectors use unless given another.
    pub fn shared() -> Arc<Flights> {
        SHARED.clone()
    }

    fn lock(&self) -> MutexGuard<'_, Cache> {
        // A panic while holding the lock leaves a consistent map: every mutation is one step.
        self.cache
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Waits while a leader writes the longest live part of the prefix `keys`; then leads,
    /// unless the whole prefix is cached (or has no mark at all).
    pub(crate) async fn wait(self: &Arc<Self>, keys: &[u64], ttl: Duration) -> Flight {
        let deadline = Instant::now() + self.wait;
        loop {
            let mut ready = {
                let mut cache = self.lock();
                let now = Instant::now();
                let k = keys.iter().rposition(|&key| cache.live(key, now));
                let writing = k
                    .and_then(|k| cache.entries.get(&keys[k]))
                    .and_then(|e| e.ready.clone());
                match writing {
                    Some(ready) => ready,
                    None => {
                        if let Some(k) = k {
                            if let Some(e) = cache.entries.get_mut(&keys[k]) {
                                e.until = now + ttl;
                            }
                            cache.touch(keys[k]);
                        }
                        let Some(&last) = keys.last() else {
                            return Flight::none();
                        };
                        if k == Some(keys.len() - 1) {
                            return Flight::none();
                        }
                        return self.lead(&mut cache, last, ttl, now);
                    }
                }
            };
            if tokio::time::timeout_at(deadline, ready.wait_for(|began| *began))
                .await
                .is_err()
            {
                tracing::debug!("single flight: a leader is late, going anyway");
                return Flight::none();
            }
        }
    }

    /// A request's place in single flight, taken right before it is sent: the API connectors'
    /// way in, and a fake provider's (the engine's cache test runs this one, docs/MEMORY.md
    /// §12.2).
    pub async fn enter(self: &Arc<Self>, prefix: &Prefix, ttl: Duration) -> Flight {
        self.wait(&prefix.0, ttl).await
    }

    /// The call writing `key`; old entries go as a new one comes, least lately used first, up
    /// to the first still live.
    fn lead(self: &Arc<Self>, cache: &mut Cache, key: u64, ttl: Duration, now: Instant) -> Flight {
        while let Some((&seq, &old)) = cache.order.first_key_value() {
            if cache
                .entries
                .get(&old)
                .is_some_and(|e| e.ready.is_some() || e.until >= now)
            {
                break;
            }
            cache.order.remove(&seq);
            cache.entries.remove(&old);
        }
        cache.remove(key);
        let (tx, rx) = watch::channel(false);
        cache.seq += 1;
        let (seq, id) = (cache.seq, cache.seq);
        cache.entries.insert(
            key,
            Entry {
                until: now,
                ready: Some(rx),
                seq,
                leader: id,
            },
        );
        cache.order.insert(seq, key);
        Flight {
            lead: Some(Lead {
                flights: self.clone(),
                key,
                id,
                ttl,
                tx,
            }),
        }
    }

    #[cfg(test)]
    fn len(&self) -> usize {
        self.lock().entries.len()
    }
}

/// A call's prefix as single flight keys it (`keys`): made once per call, entered before each
/// of its requests (`Flights::enter`).
pub struct Prefix(Vec<u64>);

impl Prefix {
    pub fn of(ask: &Ask, tools: &[ToolSpec]) -> Prefix {
        Prefix(keys(ask, tools))
    }
}

/// The keys of a call's prefix at each block end through its last mark before its end: what
/// it runs on (connector, model, effort, speed), its system prompt and tools, then each block,
/// each key seeded by the one before.
pub(crate) fn keys(ask: &Ask, tools: &[ToolSpec]) -> Vec<u64> {
    let blocks = &ask.blocks[..ask.blocks.len().saturating_sub(1)];
    let Some(last) = blocks.iter().rposition(|b| b.mark) else {
        return Vec::new();
    };
    let pick = &ask.pick;
    // Each part's length is in its hash (`chain`): two splits of the same bytes never meet.
    let mut key = 0;
    for part in [
        Some(&pick.connector),
        Some(&pick.model),
        pick.effort.as_ref(),
        pick.speed.as_ref(),
    ] {
        key = chain(key, part.map_or("", String::as_str).as_bytes());
    }
    key = chain(key, ask.system.as_bytes());
    for t in tools {
        key = chain(key, t.name.as_bytes());
        key = chain(key, t.description.as_bytes());
        // Allocated: a schema's bytes as a request carries them, a few hundred, once per call.
        key = chain(key, t.schema.to_string().as_bytes());
    }
    // The provider's own web search is a tool of the request too: two calls apart by it never
    // share a prefix.
    key = chain(
        key,
        &[u8::from(ask.tools.as_ref().is_some_and(|t| t.web_search()))],
    );
    blocks[..=last]
        .iter()
        .map(|b| {
            key = chain(key, b.text.as_bytes());
            key
        })
        .collect()
}

/// `bytes` hashed after `seed`, eight bytes at a time, each word folded in by a full 64 by 64 bit
/// multiply (the high half xored into the low), its length last. A call's prefix is hashed whole
/// at each call, a view of up to 128 KB: SipHash, which keys hash maps against crafted inputs,
/// took a tenth of the engine's cache test (docs/MEMORY.md §12.2) in a debug build. A prefix's
/// keys never leave the process, and two prefixes that met on a key (a page a tool read, made
/// to) would only cost a wait bounded by `WAIT` or a cache entry not read.
fn chain(seed: u64, bytes: &[u8]) -> u64 {
    const K: [u64; 3] = [
        0x9e37_79b9_7f4a_7c15,
        0xc2b2_ae3d_27d4_eb4f,
        0x1656_67b1_9e37_79f9,
    ];
    let fold = |a: u64, b: u64| {
        let m = u128::from(a).wrapping_mul(u128::from(b));
        (m as u64) ^ ((m >> 64) as u64)
    };
    let (words, rest) = bytes.as_chunks::<8>();
    let mut h = fold(seed ^ K[0], K[1]);
    for w in words {
        h = fold(h ^ u64::from_le_bytes(*w), K[1]);
    }
    let mut tail = [0u8; 8];
    tail[..rest.len()].copy_from_slice(rest);
    h = fold(h ^ u64::from_le_bytes(tail), K[2]);
    fold(h ^ bytes.len() as u64, K[0])
}

#[cfg(test)]
mod tests {
    use super::*;
    use alpaa_core::{Block, Pick};

    fn ask(blocks: &[(&str, bool)]) -> Ask {
        Ask {
            pick: Pick {
                connector: "a".into(),
                model: "m".into(),
                effort: None,
                speed: None,
            },
            system: "sys".into(),
            blocks: blocks.iter().map(|(t, m)| Block::new(*t, *m)).collect(),
            imgs: Vec::new(),
            tools: None,
            foreground: false,
        }
    }

    #[test]
    fn keys_stop_at_the_last_mark_before_the_end() {
        assert!(keys(&ask(&[("view", false), ("end", true)]), &[]).is_empty());
        let a = keys(
            &ask(&[("view", true), ("state", false), ("end", true)]),
            &[],
        );
        let b = keys(&ask(&[("view", true), ("other", false), ("x", true)]), &[]);
        assert_eq!(a.len(), 1);
        assert_eq!(a, b);
        let c = keys(
            &ask(&[("v1", false), ("v2", true), ("s", false), ("t", false)]),
            &[],
        );
        assert_eq!(c.len(), 2);
        let mut other = ask(&[("view", true), ("end", true)]);
        other.pick.connector = "b".into();
        assert_ne!(keys(&other, &[]), a);
        // The same bytes cut at another place are another prefix.
        let ab = keys(&ask(&[("ab", false), ("c", true), ("end", true)]), &[]);
        let bc = keys(&ask(&[("a", false), ("bc", true), ("end", true)]), &[]);
        assert_ne!(ab.last(), bc.last());
    }

    #[tokio::test(start_paused = true)]
    async fn waiters_wait_for_the_leader_to_begin() {
        let flights = Flights::new(WAIT);
        let ttl = Duration::from_secs(300);
        let mut leader = flights.wait(&[1, 2], ttl).await;
        assert!(leader.leads());
        let f = flights.clone();
        let waiter = tokio::spawn(async move { f.wait(&[1, 2], ttl).await.leads() });
        tokio::time::sleep(Duration::from_secs(1)).await;
        assert!(!waiter.is_finished());
        leader.begun();
        assert!(
            !waiter.await.unwrap(),
            "the whole prefix is cached: nobody leads"
        );
        // A longer prefix leads for its own key only once the shared part is cached.
        let mut longer = flights.wait(&[1, 2, 3], ttl).await;
        assert!(longer.leads());
        longer.end();
        assert_eq!(flights.len(), 1);
    }

    #[tokio::test(start_paused = true)]
    async fn a_failed_leader_hands_over_and_a_stuck_one_is_bounded() {
        let flights = Flights::new(WAIT);
        let ttl = Duration::from_secs(300);
        let leader = flights.wait(&[7], ttl).await;
        let f = flights.clone();
        let next = tokio::spawn(async move { f.wait(&[7], ttl).await.leads() });
        tokio::time::sleep(Duration::from_millis(10)).await;
        drop(leader);
        assert!(next.await.unwrap(), "the next caller leads in its place");

        let stuck = flights.wait(&[9], ttl).await;
        let start = Instant::now();
        let f = flights.clone();
        let late = tokio::spawn(async move { f.wait(&[9], ttl).await.leads() });
        assert!(!late.await.unwrap());
        assert_eq!(start.elapsed(), WAIT);
        drop(stuck);
    }

    #[tokio::test(start_paused = true)]
    async fn entries_expire_after_the_ttl() {
        let flights = Flights::new(WAIT);
        let ttl = Duration::from_secs(300);
        flights.wait(&[5], ttl).await.begun();
        assert!(!flights.wait(&[5], ttl).await.leads());
        tokio::time::sleep(Duration::from_secs(299)).await;
        assert!(
            !flights.wait(&[5], ttl).await.leads(),
            "a read refreshes the entry"
        );
        tokio::time::sleep(Duration::from_secs(301)).await;
        assert!(flights.wait(&[5], ttl).await.leads());
    }
}
