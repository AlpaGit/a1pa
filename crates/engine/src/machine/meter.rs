//! The machine at a glance: the share of its processors and of its memory in use, as the foot of
//! the window's list draws them over the last two minutes. For the user only, never told to an
//! agent (AGENTS.md §3). The system is read when the view asks, never on a timer of the
//! engine's; the samples live in a ring of a fixed size, in the view.

use std::time::{Duration, Instant};

use alpaa_connectors::machine::counters::{self, Memory, Processor};
pub use alpaa_connectors::machine::counters::{Counters, processors};

use super::PRESSED;

/// How many samples are kept: at one every two seconds or so, two minutes.
pub const KEPT: usize = 60;

/// How many samples in a row the processors stay from `PRESSED` up before it is said: a program
/// that starts takes them all for a moment, which is no news.
const HELD: usize = 3;

/// A share of a whole, in thousandths: one curve step finer than a pixel of the drawing.
// Copy: a number.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Share(u16);

impl Share {
    /// `part` of `whole`, never above it. None: there is no whole.
    pub fn of(part: u64, whole: u64) -> Option<Share> {
        let thousandths =
            u128::from(part.min(whole)) * 1000 / u128::from((whole > 0).then_some(whole)?);
        u16::try_from(thousandths).ok().map(Share)
    }

    /// In percent, rounded down as the machine's memory load is everywhere else.
    pub fn percent(self) -> u8 {
        // INVARIANT: at most 1000 (`of`), so at most 100.
        (self.0 / 10) as u8
    }

    /// From 0 to 1.
    pub fn fraction(self) -> f32 {
        f32::from(self.0) / 1000.
    }
}

/// What a sample is of.
// Copy: a tag.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Of {
    Processor,
    Memory,
}

/// One sample; a part is None where nothing was read (the window was away, the system did not
/// say).
// Copy: two small numbers, in a fixed ring.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Sample {
    processor: Option<Share>,
    memory: Option<Share>,
}

/// The last samples and what the next one is measured against. No allocation: a fixed ring.
#[derive(Debug)]
pub struct Meter {
    ring: [Sample; KEPT],
    /// Where the next sample goes.
    next: usize,
    /// The last read of the processors' time, and when.
    before: Option<(Instant, Processor)>,
    memory: Option<Memory>,
    /// The time between two samples.
    every: Duration,
}

impl Meter {
    /// Empty, for a sample `every` so often.
    pub fn new(every: Duration) -> Meter {
        Meter {
            ring: [Sample::default(); KEPT],
            next: 0,
            before: None,
            memory: None,
            every,
        }
    }

    /// A scenario's past (`demo`), for a capture to show the curves whole; nothing otherwise.
    /// Called as the samples start.
    pub fn play_past(&mut self) {
        if !crate::demo::meter::plays() {
            return;
        }
        let now = Instant::now();
        for ago in (0..=KEPT as u32).rev() {
            if let Some(at) = now.checked_sub(self.every * ago) {
                self.take(read(), at);
            }
        }
    }

    /// A read made at `at` becomes the latest sample; false: it is only what the next one is
    /// measured against (the first read, or one after a time nobody looked, which leaves a hole
    /// of its length in the past).
    pub fn take(&mut self, read: Counters, at: Instant) -> bool {
        self.memory = read.memory;
        let before = self.before;
        self.before = read.processor.map(|p| (at, p));
        // Three samples missed at most: over more, the share would be an average of a time
        // nobody saw.
        let apart = before.map(|(then, _)| at.saturating_duration_since(then));
        if let Some(apart) = apart.filter(|apart| *apart > self.every * 3) {
            let missed = apart.as_millis() / self.every.as_millis().max(1);
            for _ in 0..missed.min(KEPT as u128) {
                self.push(Sample::default());
            }
            return false;
        }
        if before.is_none() && read.processor.is_some() {
            return false;
        }
        self.push(Sample {
            processor: before
                .zip(read.processor)
                .and_then(|((_, a), b)| worked(a, b)),
            memory: read.memory.and_then(|m| Share::of(m.used, m.total)),
        });
        true
    }

    fn push(&mut self, sample: Sample) {
        self.ring[self.next] = sample;
        self.next = (self.next + 1) % KEPT;
    }

    /// The sample taken `ago` samples before the latest (0: the latest). None: not read, or
    /// older than what is kept.
    pub fn ago(&self, of: Of, ago: usize) -> Option<Share> {
        let sample = (ago < KEPT).then(|| self.ring[(self.next + KEPT - 1 - ago) % KEPT])?;
        match of {
            Of::Processor => sample.processor,
            Of::Memory => sample.memory,
        }
    }

    /// Whether it is said: from `PRESSED` up, at once for the memory, after `HELD` samples for
    /// the processors.
    pub fn pressed(&self, of: Of) -> bool {
        let held = match of {
            Of::Processor => HELD,
            Of::Memory => 1,
        };
        (0..held).all(|ago| self.ago(of, ago).is_some_and(|s| s.percent() >= PRESSED))
    }

    /// The machine's memory as last read, in bytes.
    pub fn memory(&self) -> Option<Memory> {
        self.memory
    }
}

/// The share of their time the processors worked between two reads. None: no time went by, or a
/// counter went back (it wrapped).
fn worked(before: Processor, now: Processor) -> Option<Share> {
    let busy = now.busy.checked_sub(before.busy)?;
    let total = now.total.checked_sub(before.total)?;
    Share::of(busy, total)
}

/// The machine as read now: calls of the system, off the interfaces' threads.
pub fn read() -> Counters {
    crate::demo::meter::next().unwrap_or_else(counters::read)
}

#[cfg(test)]
mod tests {
    use super::*;

    const EVERY: Duration = Duration::from_secs(2);

    fn counters(busy: u64, total: u64) -> Counters {
        Counters {
            processor: Some(Processor { busy, total }),
            memory: Some(Memory {
                used: 41,
                total: 64,
            }),
        }
    }

    fn percent(meter: &Meter, of: Of, ago: usize) -> Option<u8> {
        meter.ago(of, ago).map(Share::percent)
    }

    /// A sample is the time worked since the read before over the time gone; the first read has
    /// nothing to be measured against, and a counter that went back says nothing.
    #[test]
    fn a_sample_is_the_time_worked_since_the_last_read() {
        let t = Instant::now();
        let mut meter = Meter::new(EVERY);
        assert!(!meter.take(counters(500, 1_000), t));
        assert_eq!(percent(&meter, Of::Memory, 0), None, "no sample yet");
        assert!(meter.take(counters(530, 1_100), t + EVERY));
        assert_eq!(percent(&meter, Of::Processor, 0), Some(30));
        assert_eq!(percent(&meter, Of::Memory, 0), Some(64), "rounded down");
        assert!(meter.take(counters(10, 20), t + EVERY * 2));
        assert_eq!(percent(&meter, Of::Processor, 0), None, "went back");
        assert_eq!(percent(&meter, Of::Processor, 1), Some(30));
    }

    /// The ring keeps the last samples only, the latest first.
    #[test]
    fn the_ring_keeps_the_last_samples() {
        let t = Instant::now();
        let mut meter = Meter::new(EVERY);
        let mut busy = 0;
        meter.take(counters(0, 0), t);
        for k in 1..=KEPT as u32 + 5 {
            busy += u64::from(k);
            meter.take(counters(busy, u64::from(k) * 100), t + EVERY * k);
        }
        assert_eq!(percent(&meter, Of::Processor, 0), Some(65));
        assert_eq!(percent(&meter, Of::Processor, KEPT - 1), Some(6));
        assert_eq!(percent(&meter, Of::Processor, KEPT), None);
    }

    /// A time nobody looked is a hole of its length, never an average drawn over it.
    #[test]
    fn a_time_away_leaves_a_hole() {
        let t = Instant::now();
        let mut meter = Meter::new(EVERY);
        meter.take(counters(0, 0), t);
        meter.take(counters(50, 100), t + EVERY);
        assert!(!meter.take(counters(90, 600), t + EVERY * 6));
        assert!(meter.take(counters(100, 700), t + EVERY * 7));
        assert_eq!(percent(&meter, Of::Processor, 0), Some(10));
        assert!((1..=5).all(|ago| percent(&meter, Of::Memory, ago).is_none()));
        assert_eq!(percent(&meter, Of::Processor, 6), Some(50));
    }

    /// Almost full memory is said at once; the processors only once they stay so.
    #[test]
    fn the_processors_are_said_busy_once_they_stay_so() {
        let t = Instant::now();
        let mut meter = Meter::new(EVERY);
        let read = |k: u32| Counters {
            memory: Some(Memory {
                used: 95,
                total: 100,
            }),
            ..counters(u64::from(k) * 95, u64::from(k) * 100)
        };
        meter.take(read(0), t);
        for k in 1..=3 {
            assert!(!meter.pressed(Of::Processor), "{k}");
            meter.take(read(k), t + EVERY * k);
            assert!(meter.pressed(Of::Memory));
        }
        assert!(meter.pressed(Of::Processor));
    }
}
