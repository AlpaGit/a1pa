//! What every call consumed, day by day: its tokens (input, read from the cache, written to it,
//! output) as its provider reported them, its cost where a price is known, its model, its
//! connector, its conversation, its speed, and what it was for (a turn, a Smart-Compact summary,
//! something else: a title, a side question, a commit message); the agents' time that day, by
//! part (`timing`); and the reviews a1pa started (`reviews`). The Analytics page and the month's
//! spending of a key read it (`query`).
//!
//! On disk (docs/STORAGE.md §8, "Relevé de la consommation"): `tally/day.bin` holds the day under
//! way, rewritten a moment after calls come (a few hundred bytes); each day gone by is appended
//! once to its year's file (`tally/<year>.bin`), compressed, and never written again. A call that
//! reports no usage adds nothing: nothing is estimated. Nothing leaves the machine.

mod codec;
mod count;
mod days;
mod disk;
mod query;
mod reviews;
pub mod said;
mod time;
mod used;

use std::collections::BTreeMap;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use alpaa_core::Usage;
use chrono::Datelike;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use tokio::runtime::Handle;

use codec::{Day, MAGIC};
pub(crate) use count::About;
pub use days::{DayNo, date, day_of, day_start_ms, month_of, month_start, today, weekday};
use disk::{append, month_days};
pub(crate) use query::PriceSource;
pub use query::{
    Analytics, Cell, ConversationShare, DayTotal, Grouping, ModelShare, TOP, cells, first_shown,
    shade, span, steps,
};
pub use reviews::Reviews;
pub use used::Used;
pub(crate) use used::Whose;

/// How long the day's file waits for more calls before it is written: a turn's requests in a
/// burst cost one write.
const GATHER: Duration = Duration::from_secs(2);
/// How long a write that failed waits before it is tried again.
const AGAIN: Duration = Duration::from_secs(10);

/// What a call was for.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize,
)]
pub enum Purpose {
    /// A turn of a conversation (its calls, tool steps included).
    #[default]
    Turn,
    /// A summary of the memory (Smart-Compact), or the one an agent's own context waits on.
    Summary,
    /// A title, a side question, a commit message.
    Other,
}

impl Purpose {
    fn from_u64(v: u64) -> Option<Purpose> {
        match v {
            0 => Some(Purpose::Turn),
            1 => Some(Purpose::Summary),
            2 => Some(Purpose::Other),
            _ => None,
        }
    }
}

/// Tokens by kind, as providers report them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tokens {
    /// Input neither read from the cache nor written to it.
    pub input: u64,
    pub cache_read: u64,
    pub cache_write: u64,
    pub output: u64,
}

impl Tokens {
    pub fn total(&self) -> u64 {
        self.input + self.cache_read + self.cache_write + self.output
    }

    /// The input the model read fresh: what was neither in the cache before nor read from it
    /// (written to the cache counts: it was read fresh too).
    pub fn fresh_input(&self) -> u64 {
        self.input + self.cache_write
    }

    pub fn add(&mut self, o: Tokens) {
        self.input = self.input.saturating_add(o.input);
        self.cache_read = self.cache_read.saturating_add(o.cache_read);
        self.cache_write = self.cache_write.saturating_add(o.cache_write);
        self.output = self.output.saturating_add(o.output);
    }
}

impl From<Usage> for Tokens {
    fn from(u: Usage) -> Tokens {
        Tokens {
            input: u.input,
            cache_read: u.cache_read,
            cache_write: u.cache_write,
            output: u.output,
        }
    }
}

/// Tokens and what they cost (micro-USD; 0: no price known, an account's plan or a server's).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Share {
    pub tokens: Tokens,
    pub micros: u64,
}

impl Share {
    pub fn add(&mut self, o: Share) {
        self.tokens.add(o.tokens);
        self.micros = self.micros.saturating_add(o.micros);
    }
}

/// A row's key: names by their number in the day (`Day::name`); a conversation or a speed 0
/// is none (a commit message; the normal speed), else its number plus one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(crate) struct Key {
    conversation: u32,
    connector: u32,
    model: u32,
    speed: u32,
    purpose: Purpose,
}

/// One call's report, as the tally takes it.
pub(crate) struct Spent<'a> {
    pub conversation: Option<&'a str>,
    pub connector: &'a str,
    pub model: &'a str,
    /// The speed it ran at; None: normal.
    pub speed: Option<&'a str>,
    pub purpose: Purpose,
    pub usage: Usage,
    pub micros: u64,
}

/// What a connector spent: its cost, and each faster speed's share of it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Spend {
    pub micros: u64,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub speeds: BTreeMap<String, u64>,
}

impl Spend {
    pub fn is_empty(&self) -> bool {
        self.micros == 0 && self.speeds.is_empty()
    }

    fn add_day(&mut self, connector: &str, day: &Day) {
        for (k, s) in &day.rows {
            if day.named(k.connector) != connector || s.micros == 0 {
                continue;
            }
            self.micros += s.micros;
            if k.speed > 0 {
                // Keyed by the speed's word: two at most.
                *self
                    .speeds
                    .entry(day.named(k.speed - 1).to_string())
                    .or_default() += s.micros;
            }
        }
    }
}

/// The month's days gone by, as their year's file holds them.
#[derive(Default)]
struct Month {
    /// Which month (`month_of`); None until the file was read.
    of: Option<i32>,
    /// The days of that month the file holds, and their rows: a month holds 31 small days.
    days: Vec<Day>,
}

struct State {
    today: Day,
    /// Days gone by, not yet in their year's file, oldest first.
    sealing: Vec<Day>,
    month: Month,
    /// Changes not written yet, and whether a write is on its way.
    dirty: bool,
    queued: bool,
    /// The engine let the data folder go (a quit, another process taking over): what still
    /// comes is not written over the next host's files.
    closed: bool,
    /// The day's file as this tally last wrote it (a few hundred bytes; None: not written, or
    /// gone): a write that would change nothing leaves it as it is. Seconds of work that round
    /// to none change nothing in it.
    written: Option<Vec<u8>>,
}

impl State {
    /// Day `now` begins: the day before goes to its year's file, if anything was counted.
    fn roll_to(&mut self, now: DayNo) {
        if self.today.day != now {
            let gone = std::mem::replace(&mut self.today, Day::new(now));
            if !gone.is_empty() {
                self.sealing.push(gone);
            }
        }
    }
}

pub(crate) struct Tally {
    dir: PathBuf,
    rt: Handle,
    st: Mutex<State>,
    /// Held while the disk is written: one writer at a time.
    disk: Mutex<()>,
}

impl Tally {
    /// The tally of a data folder: the day under way read now (a few hundred bytes, before any
    /// window shows); an earlier day found there is sealed by the first write.
    pub(crate) fn load(data: &Path, rt: Handle) -> Arc<Tally> {
        let dir = data.join("tally");
        let today = today();
        let mut day = Day::new(today);
        let mut sealing = Vec::new();
        match std::fs::read(dir.join("day.bin")) {
            // The day under way, and days a failed seal left there for their year's file.
            Ok(bytes) => {
                for read in codec::read(&bytes).days {
                    if read.day >= today {
                        day = read;
                    } else {
                        sealing.push(read);
                    }
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => tracing::warn!("tally: the day under way: {e}"),
        }
        let dirty = !sealing.is_empty();
        let tally = Arc::new(Tally {
            dir,
            rt,
            st: Mutex::new(State {
                today: day,
                sealing,
                month: Month::default(),
                dirty,
                queued: false,
                closed: false,
                written: None,
            }),
            disk: Mutex::new(()),
        });
        if dirty {
            tally.queue(Duration::ZERO);
        }
        tally
    }

    /// Reads the month's days gone by from their year's file (once at the start, off the
    /// start's path): the month's spending counts them from then on.
    pub(crate) fn read_month(&self) {
        // Read under the disk's lock: a seal under way would leave its day out.
        let _disk = self.disk.lock();
        let now = self.st.lock().today.day;
        let days = month_days(&self.dir, now);
        let mut st = self.st.lock();
        st.month = Month {
            of: Some(month_of(now)),
            days,
        };
    }

    /// One call's report.
    pub(crate) fn add(self: &Arc<Self>, spent: &Spent<'_>) {
        self.add_on(today(), spent);
    }

    /// One call's report, on day `now`.
    pub(crate) fn add_on(self: &Arc<Self>, now: DayNo, spent: &Spent<'_>) {
        let tokens = Tokens::from(spent.usage);
        if tokens.total() == 0 && spent.micros == 0 {
            return;
        }
        let queue = {
            let mut st = self.st.lock();
            if st.closed {
                tracing::info!("tally: a call ended after the folder was let go: not counted");
                return;
            }
            st.roll_to(now);
            let day = &mut st.today;
            let key = Key {
                conversation: spent.conversation.map_or(0, |c| day.name(c) + 1),
                connector: day.name(spent.connector),
                model: day.name(spent.model),
                speed: spent.speed.map_or(0, |s| day.name(s) + 1),
                purpose: spent.purpose,
            };
            day.rows.entry(key).or_default().add(Share {
                tokens,
                micros: spent.micros,
            });
            st.dirty = true;
            !std::mem::replace(&mut st.queued, true)
        };
        if queue {
            self.queue(GATHER);
        }
    }

    /// What `connector` spent this month, faster speeds' shares apart: the days its year's file
    /// holds, those on their way there, and today.
    pub(crate) fn month(&self, connector: &str) -> Spend {
        self.month_on(today(), connector)
    }

    /// The same, as of day `now`.
    pub(crate) fn month_on(&self, now: DayNo, connector: &str) -> Spend {
        let month = month_of(now);
        let st = self.st.lock();
        let mut spend = Spend::default();
        let filed: &[Day] = if st.month.of == Some(month) {
            &st.month.days
        } else {
            &[]
        };
        for d in filed {
            spend.add_day(connector, d);
        }
        for d in st.sealing.iter().chain([&st.today]) {
            let counted = filed.iter().any(|f| f.day == d.day);
            if month_of(d.day) == month && !counted {
                spend.add_day(connector, d);
            }
        }
        spend
    }

    fn queue(self: &Arc<Self>, after: Duration) {
        // Shared with the task that writes: it outlives this call.
        let me = Arc::clone(self);
        self.rt.spawn(async move {
            tokio::time::sleep(after).await;
            let _ = tokio::task::spawn_blocking(move || me.write()).await;
        });
    }

    /// Writes what changed now, on the caller's thread: at a quit, or when the folder is let go.
    pub(crate) fn flush(self: &Arc<Self>) {
        self.write();
    }

    /// Written for the last time: the data folder goes to another process, or a1pa quits.
    pub(crate) fn close(self: &Arc<Self>) {
        self.write();
        // Under the disk's lock: a write under way ends first, and one that waits on it finds it
        // closed (nothing written once this returns).
        let _disk = self.disk.lock();
        self.st.lock().closed = true;
    }

    /// The days gone by appended to their years' files, then the day under way written whole.
    /// A day whose append failed stays on its way, and the write is tried again a moment later.
    fn write(self: &Arc<Self>) {
        let _disk = self.disk.lock();
        let (sealing, today, now) = {
            let mut st = self.st.lock();
            st.queued = false;
            if !st.dirty || st.closed {
                return;
            }
            // Encoded under the lock, written outside it: a few hundred bytes each.
            let sealing: Option<Vec<(DayNo, Vec<u8>)>> = st
                .sealing
                .iter()
                .map(|d| d.encode().map(|b| (d.day, b)))
                .collect();
            let today = match st.today.is_empty() {
                true => Some(None),
                false => st.today.encode().map(|b| Some((st.today.day, b))),
            };
            let (Some(sealing), Some(today)) = (sealing, today) else {
                // A day could not be compressed (no memory): nothing written, all of it kept
                // and tried again a moment later.
                if !std::mem::replace(&mut st.queued, true) {
                    drop(st);
                    self.queue(AGAIN);
                }
                return;
            };
            st.dirty = false;
            (sealing, today, st.today.day)
        };
        let mut failed = false;
        let mut sealed = Vec::with_capacity(sealing.len());
        // Each year's days at once, oldest first.
        for year in sealing.chunk_by(|a, b| date(a.0).year() == date(b.0).year()) {
            match append(&self.dir, year) {
                Ok(()) => sealed.extend(year.iter().map(|(d, _)| *d)),
                Err(e) => {
                    tracing::warn!("tally: sealing days: {e}");
                    failed = true;
                    break;
                }
            }
        }
        // The day under way, and the days their year's file did not take yet: kept in the day's
        // file until it does (a restart seals them then), whatever the year's file did.
        // Borrowed from the blocks above: a handful of slices.
        let left: Vec<&[u8]> = sealing
            .iter()
            .filter(|(d, _)| !sealed.contains(d))
            .chain(&today)
            .map(|(_, b)| b.as_slice())
            .collect();
        let path = self.dir.join("day.bin");
        let done = if left.is_empty() {
            self.st.lock().written = None;
            match std::fs::remove_file(&path) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
                _ => Ok(()),
            }
        } else {
            // The header, then the blocks: one buffer of their size.
            let mut bytes =
                Vec::with_capacity(MAGIC.len() + left.iter().map(|b| b.len()).sum::<usize>());
            bytes.extend_from_slice(MAGIC);
            for block in left {
                bytes.extend_from_slice(block);
            }
            if self.st.lock().written.as_deref() == Some(bytes.as_slice()) {
                Ok(())
            } else {
                let done = crate::saver::write_atomic(&path, &bytes);
                // Kept only once on disk: a failed write is tried again whole.
                self.st.lock().written = done.is_ok().then_some(bytes);
                done
            }
        };
        if let Err(e) = done {
            tracing::warn!("tally: the day under way: {e}");
            failed = true;
        }
        // The month's days gone by read again once some reached their year's file.
        let month = (!sealed.is_empty()).then(|| month_days(&self.dir, now));
        let mut st = self.st.lock();
        st.sealing.retain(|d| !sealed.contains(&d.day));
        if let Some(days) = month {
            st.month = Month {
                of: Some(month_of(now)),
                days,
            };
        }
        if failed {
            st.dirty = true;
            if !std::mem::replace(&mut st.queued, true) {
                drop(st);
                self.queue(AGAIN);
            }
        }
    }

    /// Every day of `[from, to]` that has a report, in order: from the years' files, those on
    /// their way there, and today. Runs on the caller's thread (reads files).
    pub(crate) fn days(&self, from: DayNo, to: DayNo) -> Vec<Day> {
        let first = date(from).year();
        let last = date(to).year();
        let mut days: Vec<Day> = Vec::new();
        for year in first..=last {
            let path = self.dir.join(format!("{year}.bin"));
            let Ok(bytes) = std::fs::read(&path) else {
                continue;
            };
            days.extend(
                codec::read(&bytes)
                    .days
                    .into_iter()
                    .filter(|d| (from..=to).contains(&d.day)),
            );
        }
        let st = self.st.lock();
        for d in st.sealing.iter().chain([&st.today]) {
            if (from..=to).contains(&d.day) && !days.iter().any(|f| f.day == d.day) {
                // Copied: today's rows (a few dozen) and names, once per query.
                days.push(d.clone());
            }
        }
        drop(st);
        days.sort_by_key(|d| d.day);
        days
    }
}

#[cfg(test)]
mod tests;
