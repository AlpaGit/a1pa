//! The machine a scenario pretends to run on, for the meter at the foot of the list: the same
//! curves on every machine, never the user's own. Calm, or under load (`processes`, whose
//! machine is almost full).

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU32, Ordering};

use alpaa_connectors::machine::counters::{Counters, Memory, Processor};

use crate::machine::meter::KEPT;

/// What the scenario plays; none: the real machine is read.
static PLAYED: OnceLock<Played> = OnceLock::new();
/// The reads so far.
static READS: AtomicU32 = AtomicU32::new(0);

// Copy: a tag.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Played {
    Calm,
    Loaded,
}

pub(super) fn play(scenario: &str) {
    let played = match scenario {
        "processes" => Played::Loaded,
        _ => Played::Calm,
    };
    // The first scenario of a run stays: a process plays one.
    let _ = PLAYED.set(played);
}

pub(crate) fn plays() -> bool {
    PLAYED.get().is_some()
}

/// The next read of the pretended machine, two seconds or so after the last one.
pub(crate) fn next() -> Option<Counters> {
    let played = *PLAYED.get()?;
    let k = READS.fetch_add(1, Ordering::Relaxed);
    // The time worked so far, in thousandths of a read: each read adds its own share.
    let busy = (1..=k).map(|k| u64::from(processor(played, k))).sum();
    const TOTAL: u64 = 64 << 30;
    Some(Counters {
        processor: Some(Processor {
            busy,
            total: u64::from(k) * 1000,
        }),
        memory: Some(Memory {
            used: TOTAL / 1000 * u64::from(memory(played, k)),
            total: TOTAL,
        }),
    })
}

/// The pretended machine's memory in use now, in percent, as the curve last showed it.
pub(crate) fn load() -> Option<u8> {
    let played = *PLAYED.get()?;
    let k = READS.load(Ordering::Relaxed).saturating_sub(1);
    // INVARIANT: at most 1000 (`memory`), so at most 100.
    Some((memory(played, k) / 10) as u8)
}

/// A bump of `height` around read `at`, `wide` reads to each side.
fn bump(k: f32, at: f32, wide: f32, height: f32) -> f32 {
    height * (-((k - at) / wide).powi(2)).exp()
}

/// The processors' share at read `k`, in thousandths: a few percent, a build now and then; under
/// load, a build that takes them all.
fn processor(played: Played, k: u32) -> u32 {
    let k = k as f32;
    let still = 55. + 18. * (k * 0.9).sin() + 14. * (k * 2.3).cos();
    let work = [
        (9., 2.2, 240.),
        (24., 4.5, 420.),
        (29., 1.6, 230.),
        (45., 3., 310.),
    ]
    .into_iter()
    .map(|(at, wide, height)| bump(k % 60., at, wide, height))
    .sum::<f32>();
    let share = match played {
        Played::Calm => still + work,
        Played::Loaded => {
            let begun = KEPT as f32 * 0.45;
            let ramp = ((k - begun) / 6.).clamp(0., 1.);
            still + work * (1. - ramp) + ramp * (900. + 30. * (k * 1.7).sin())
        }
    };
    // In range by the clamp.
    share.clamp(0., 1000.) as u32
}

/// The memory's share at read `k`, in thousandths: slow, whatever the processors do.
fn memory(played: Played, k: u32) -> u32 {
    let k = k as f32;
    let share = match played {
        Played::Calm => 618. + 22. * (k * 0.09).sin() + bump(k % 60., 27., 7., 45.),
        Played::Loaded => 700. + 245. * (k / (KEPT as f32 * 0.8)).min(1.) + 2. * (k * 0.7).sin(),
    };
    share.clamp(0., 1000.) as u32
}
