//! A reply that comes in bursts shows at the pace it is written (AGENTS.md §3, "Streaming").
//!
//! Some sources hand over a reply in bursts: agy 1.5.17 sends about 140 bytes at once every
//! 165 ms or so. Drawn as they come, its words would jump twenty at a time, then stop
//! mid-sentence. Each burst is revealed instead over the gap seen between bursts and half as
//! much again, a frame at a time, as much as `ready_upto` shows of what arrived: whole words, never
//! half-formed Markdown. A steady stream (a gap of two frames at most) and words that come a few
//! at a time show as they come; so does the first burst of a conversation's source, before any
//! gap is known. A burst that comes while another is being revealed never slows what was
//! already there: no word waits much more than half again `SPREAD_MAX` after its arrival,
//! and the end of a reply, logged whole, never waits for its pace.

use std::time::{Duration, Instant};

use super::{ready_len, ready_upto};

/// How often a reply being written is drawn: smooth to read, cheap to lay out.
pub const FRAME: Duration = Duration::from_millis(50);

/// Gaps up to two frames are a steady stream's: each frame already shows its words as they come.
const STEADY: Duration = Duration::from_millis(100);

/// What is spread over a gap: more than a few words arrived at once, in bytes. Fewer show as they
/// come (a slow model's next word), and so does what a held line lets go.
const BURST: usize = 32;

/// The longest gap learned. A longer silence is the model's own (it thinks, a tool runs), not
/// the rhythm of its stream.
const SPREAD_MAX: Duration = Duration::from_millis(1000);

/// What of a reply being written shows, frame after frame. One per conversation drawn: its next
/// reply (another stream, or the same text gone) starts again (`restart`), with the rhythm kept.
#[derive(Debug, Default)]
pub struct Pace {
    /// The length of the text when last seen, and how much of it could show (`ready_len`).
    seen: usize,
    ready: usize,
    /// When the last burst began to arrive and how many bytes it brought, and the gap between
    /// bursts, smoothed (None: not seen yet).
    came: Option<Instant>,
    size: usize,
    gap: Option<Duration>,
    /// How much shows.
    shown: usize,
    /// The burst being revealed, while some of it is still to show.
    burst: Option<Burst>,
}

/// A reveal: from a place in the text to what may show, straight on from `at` for `over`.
#[derive(Debug)]
struct Burst {
    from: usize,
    at: Instant,
    over: Duration,
}

impl Burst {
    /// Where the reveal is due at `t`, toward `to`; None once all of it is.
    fn goal(&self, to: usize, t: Instant) -> Option<usize> {
        let into = t.saturating_duration_since(self.at);
        (into < self.over).then(|| {
            // Below `to - from` (`into < over`): it fits a usize.
            let more = (to - self.from) as u128 * into.as_nanos() / self.over.as_nanos();
            self.from + more as usize
        })
    }
}

impl Pace {
    /// How much of `text` shows at `now`: a length `ready_len` would give for a start of it,
    /// which only grows as `text` grows.
    pub fn show(&mut self, text: &str, now: Instant) -> usize {
        if text.len() < self.seen {
            self.restart();
        }
        if text.len() > self.seen {
            self.arrived(now, text.len() - self.seen);
            self.seen = text.len();
            let ready = ready_len(text);
            // Less than before: another text, of the same length or longer.
            if ready < self.ready {
                self.restart();
                self.seen = text.len();
            }
            if ready > self.ready {
                self.plan(ready, now);
            }
        }
        // What should show by the next frame.
        let Some(burst) = &self.burst else {
            return self.shown;
        };
        match burst.goal(self.ready, now + FRAME) {
            Some(goal) => {
                let goal = text.floor_char_boundary(goal);
                self.shown = ready_upto(text, goal).clamp(self.shown, self.ready);
            }
            None => {
                self.shown = self.ready;
                self.burst = None;
            }
        }
        self.shown
    }

    /// `grew` bytes arrived at `now`. Pieces less than a frame apart are one burst: the gap
    /// counts from its first piece.
    fn arrived(&mut self, now: Instant, grew: usize) {
        let since = self.came.map(|came| now.saturating_duration_since(came));
        if since.is_some_and(|s| s < FRAME) {
            self.size += grew;
            return;
        }
        if let Some(gap) = since.filter(|g| *g <= SPREAD_MAX) {
            self.gap = Some(self.gap.map_or(gap, |was| (was * 3 + gap) / 4));
        }
        self.came = Some(now);
        self.size = grew;
    }

    /// More may show, up to `ready`: revealed over the gap and a half when a burst arrived
    /// from a source that sends them, at once otherwise.
    fn plan(&mut self, ready: usize, now: Instant) {
        let ahead = now + FRAME;
        // The reveal under way goes on from where it is due by the next frame, and still ends
        // what it holds when it would have: never slower.
        let going = self.burst.as_ref().and_then(|old| {
            let goal = old.goal(self.ready, ahead)?;
            let end = (old.at + old.over).saturating_duration_since(ahead);
            Some((goal.max(self.shown), end))
        });
        // None under way, or done by the next frame: all it held shows then.
        let (from, at) = going.map_or((self.ready, now), |(goal, _)| (goal, ahead));
        let over = match self.gap {
            Some(gap) if gap > STEADY && self.size >= BURST => gap + gap / 2,
            _ => Duration::ZERO,
        };
        let over = match going {
            Some((goal, end)) if self.ready > goal => {
                let held = (self.ready - goal) as u128;
                let waiting = (ready - goal) as u128;
                // At the old pace, all that waits now; bounded by `over` (a long overflow too).
                let at_old_pace = end.as_nanos() * waiting / held;
                u64::try_from(at_old_pace).map_or(over, |n| over.min(Duration::from_nanos(n)))
            }
            _ => over,
        };
        self.ready = ready;
        self.burst = Some(Burst { from, at, over });
    }

    /// Another reply of the same source begins: it shows from its start, at the rhythm learned
    /// (the first burst of a turn's next reply, after a tool, is revealed too).
    pub fn restart(&mut self) {
        *self = Pace {
            gap: self.gap,
            ..Pace::default()
        };
    }

    /// When the next frame should come though nothing new arrives: while some of what may show
    /// is held back. Never past the burst's planned end, so that an interface that stopped
    /// drawing the reply (another page, a window far from the end) stops waking for it; the next
    /// frame drawn shows it all.
    pub fn next_frame(&self, now: Instant) -> Option<Duration> {
        let burst = self.burst.as_ref()?;
        (self.shown < self.ready && now < burst.at + burst.over).then_some(FRAME)
    }
}

#[cfg(test)]
#[path = "pace_tests.rs"]
mod tests;
