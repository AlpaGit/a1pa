//! A conversation that wakes up on its own: a wake-up, set by its agent (the `set_wake` tool) or
//! by the user (`/wake`), brings an instruction back at its cadence as a message `work`
//! "[Wake name] ..." that opens a turn. One due while a turn works waits for its end, and never
//! piles up: one message per wake-up at most. One missed while a1pa was closed comes back once
//! when it opens again, and its line says so. Kept in the conversation's meta (`Meta::wakes`),
//! nothing written without one; one wake-up armed for the soonest of all, on the wall clock.

pub mod cadence;
pub mod prompt;
pub mod said;
#[cfg(test)]
mod tests;
pub mod words;

use std::sync::Arc;

use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use tokio_util::sync::CancellationToken;

use crate::conversations::{Meta, now_ms};
use crate::{Engine, Inner};
pub use cadence::Every;

/// Past its time by more than this when it runs: it was missed (a1pa closed, the machine
/// asleep), and its line says it came late.
const LATE_MS: i64 = 2 * 60_000;

/// A wake-up of a conversation. Cloned with the meta it is part of.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Wake {
    /// Its name: one set again under it takes its place.
    pub name: String,
    pub every: Every,
    /// The instruction that comes back.
    pub text: String,
    /// Runs left; None: no end by count.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub left: Option<u32>,
    /// No run after this moment (ms); None: none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub until: Option<i64>,
    /// When it comes back next (ms).
    pub next: i64,
    /// Due while a turn worked: it goes when the turn ends, once. Never written: after a
    /// restart, no turn works any more, and it is due again at once (a run missed, said late).
    #[serde(default, skip_serializing)]
    pub waiting: bool,
    /// Its last run came late, missed while a1pa was closed: said on its line until the next.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub late: bool,
    /// Paused by the user: it wakes nothing and keeps nothing open until resumed, then goes on
    /// at its next time from then (nothing missed meanwhile is caught up).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub paused: bool,
}

/// The wake-ups as this version reads them: one of another shape is left out (logged), and the
/// rest of the meta still reads.
pub(crate) fn lenient<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<Wake>, D::Error> {
    let serde_json::Value::Array(list) = serde_json::Value::deserialize(d)? else {
        tracing::warn!("the wake-ups of a conversation do not read: no list");
        return Ok(Vec::new());
    };
    // Owned: the meta keeps them.
    Ok(list
        .into_iter()
        .filter_map(|v| match serde_json::from_value::<Wake>(v) {
            Ok(w) if w.every != Every::Minutes(0) => Some(w),
            Ok(_) => None,
            Err(e) => {
                tracing::warn!("a wake-up of a conversation does not read: {e}");
                None
            }
        })
        .collect())
}

/// A wake-up asked for: its name, cadence as written, instruction, and its end.
pub struct Asked<'a> {
    pub name: &'a str,
    pub every: &'a str,
    pub text: &'a str,
    pub runs: Option<u32>,
    pub until: Option<i64>,
}

/// Why a wake-up asked for is not set.
#[derive(Debug, PartialEq, Eq)]
pub enum Refused {
    NoName,
    NoText,
    /// The cadence does not read.
    Cadence,
    /// It would never run (a cron line that never matches, an end already past).
    Never,
    NoChat,
}

/// The wake-up `asked` makes at `now`, in `zone`.
pub(crate) fn make(
    asked: &Asked<'_>,
    now: i64,
    zone: &impl cadence::Zone,
) -> Result<Wake, Refused> {
    let text = asked.text.trim();
    if text.is_empty() {
        return Err(Refused::NoText);
    }
    let name = asked.name.trim();
    if name.is_empty() {
        return Err(Refused::NoName);
    }
    let every = cadence::parse(asked.every).ok_or(Refused::Cadence)?;
    let next = cadence::next(&every, now, zone).ok_or(Refused::Never)?;
    if asked.until.is_some_and(|u| next > u) || asked.runs == Some(0) {
        return Err(Refused::Never);
    }
    Ok(Wake {
        // Owned: the meta keeps them.
        name: name.to_string(),
        every,
        text: text.to_string(),
        left: asked.runs,
        until: asked.until,
        next,
        waiting: false,
        late: false,
        paused: false,
    })
}

/// Why `/wake` words (`words::read`) would set nothing, in the interface's words; None: they
/// would set one. An interface that hands them on without an answer says it at once (the
/// terminal).
pub fn refusal(words: &str) -> Option<&'static str> {
    let now = now_ms();
    let Some(w) = words::read(words, now, &cadence::System) else {
        return Some(said::wake_bad_cadence());
    };
    make(&w.asked(), now, &cadence::System)
        .err()
        .map(|why| said::refused(&why))
}

/// When the soonest wake-up across borrowed metas is due, excluding those waiting for a turn to
/// end, those paused, and conversations not `here` (another engine holds them: it wakes them).
/// Checks `!m.wakes.is_empty()` before calling `here` so idle conversations avoid locking
/// `elsewhere`.
pub(crate) fn soonest_iter<'a>(
    list: impl Iterator<Item = &'a Meta>,
    here: impl Fn(&str) -> bool,
) -> Option<i64> {
    list.filter(|m| m.trashed.is_none() && !m.wakes.is_empty() && here(&m.id))
        .flat_map(|m| &m.wakes)
        .filter(|w| !w.waiting && !w.paused)
        .map(|w| w.next)
        .min()
}

/// Every wake-up of `list` but those of conversations in the trash, each with its conversation:
/// those that run first, the soonest first, then those paused.
pub fn all(list: &[Meta]) -> Vec<(&Meta, &Wake)> {
    // Borrowed: the list's own metas, gathered and sorted once per drawing.
    let mut all: Vec<(&Meta, &Wake)> = list
        .iter()
        .filter(|m| m.trashed.is_none())
        .flat_map(|m| m.wakes.iter().map(move |w| (m, w)))
        .collect();
    all.sort_by_key(|(_, w)| (w.paused, w.next));
    all
}

#[cfg(test)]
pub(crate) fn soonest(list: &[Meta], here: impl Fn(&str) -> bool) -> Option<i64> {
    soonest_iter(list.iter(), here)
}

/// Wake-up `w` runs at `now`, in an engine that began at `since`: the message it brings back
/// (none past its end: a run caught up after it never comes), and what it becomes (None: it
/// ended: its count spent, its end past, its cron line done). It came late when it was due
/// before this engine began (missed while a1pa was closed).
pub(crate) fn run(
    w: &Wake,
    now: i64,
    since: i64,
    zone: &impl cadence::Zone,
) -> (Option<String>, Option<Wake>) {
    if w.until.is_some_and(|u| now > u) {
        return (None, None);
    }
    let text = Some(prompt::message(w));
    let left = w.left.map(|n| n.saturating_sub(1));
    let next = cadence::after(&w.every, w.next, now, zone);
    let ended = left == Some(0) || next.is_none_or(|n| w.until.is_some_and(|u| n > u));
    let after = (!ended).then(|| Wake {
        left,
        next: next.unwrap_or(now),
        waiting: false,
        late: w.next < since && now - w.next > LATE_MS,
        // Cloned: the wake-up stays in the meta, its run's message apart.
        ..w.clone()
    });
    (text, after)
}

/// Wake-up `w` paused, or resumed at `now`: resumed, it goes on at its next time from now (what
/// came due while it was paused is not caught up). False: resumed past its end, it ended.
pub(crate) fn pause(w: &mut Wake, paused: bool, now: i64, zone: &impl cadence::Zone) -> bool {
    (w.paused, w.waiting) = (paused, false);
    if paused {
        return true;
    }
    w.late = false;
    if w.next <= now {
        match cadence::after(&w.every, w.next, now, zone) {
            Some(next) => w.next = next,
            None => return false,
        }
    }
    w.until.is_none_or(|u| w.next <= u)
}

/// Who sets a wake-up again under the name of one already there: the user's gesture makes it
/// run; an agent's leaves the user's pause in place (it says so in its answer).
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Setter {
    User,
    Agent,
}

/// The armed wake-up for the soonest wake-up of all, and what cancels it; and when this engine
/// began (a run due before it was missed while a1pa was closed).
pub(crate) struct Alarm(Mutex<Option<(i64, CancellationToken)>>, i64);

impl Default for Alarm {
    fn default() -> Alarm {
        Alarm(Mutex::new(None), now_ms())
    }
}

impl Inner {
    /// Arms the wake-up for `soonest` (a time already past runs at once: one missed while a1pa
    /// was closed), unless it is armed for that time already.
    pub(crate) fn arm_wakes(&self, soonest: Option<i64>) {
        let mut armed = self.wakes.0.lock();
        if armed.as_ref().map(|(at, _)| *at) == soonest {
            return;
        }
        if let Some((_, old)) = armed.take() {
            old.cancel();
        }
        let Some(at) = soonest else {
            return;
        };
        // A weak handle: an engine shut down meanwhile is not kept alive by a wake-up days away.
        let Some(me) = self.me.get().cloned() else {
            return;
        };
        let token = CancellationToken::new();
        // Cloned: the armed wake-up and its task each hold the token.
        *armed = Some((at, token.clone()));
        self.rt.spawn(async move {
            tokio::select! {
                _ = crate::limits::sleep_until_system(at) => {}
                _ = token.cancelled() => return,
            }
            if let Some(inner) = me.upgrade() {
                inner.wakes_due();
            }
        });
    }

    /// The wake-ups due now run: each one at rest brings its message back, each one whose
    /// conversation works waits for its turn to end.
    fn wakes_due(self: &Arc<Self>) {
        *self.wakes.0.lock() = None;
        // Held for a move: they stay due, for whoever takes them.
        if self.holds() {
            return;
        }
        let now = now_ms();
        // Allocated: only the due `(id, name)` pairs, collected from borrowed metas without
        // cloning the full conversation list.
        let due: Vec<(String, String)> = {
            let convs = self.convs.lock();
            convs
                .iter()
                .filter(|m| {
                    m.trashed.is_none() && !m.wakes.is_empty() && !self.shared.is_elsewhere(&m.id)
                })
                .flat_map(|m| {
                    m.wakes
                        .iter()
                        // Those that wait are looked at again: their turn may be over.
                        .filter(|w| !w.paused && (w.waiting || w.next <= now))
                        // Cloned: short conversation id and wake name outlive `convs`'s lock.
                        .map(|w| (m.id.clone(), w.name.clone()))
                })
                .collect()
        };
        if !due.is_empty() {
            for (id, name) in due {
                if self.free_for_wake(&id) {
                    self.run_wake(&id, &name, now);
                } else {
                    self.convs.lock().update(&id, |m| {
                        if let Some(w) = m.wakes.iter_mut().find(|w| w.name == name) {
                            w.waiting = true;
                        }
                    });
                }
            }
            self.emit_conversations();
        }
        // If nothing modified `convs` (e.g. a wake moved elsewhere or vanished concurrently),
        // `emit_conversations` returned early without re-arming: re-arm for any remaining wakes.
        if self.wakes.0.lock().is_none() {
            let soonest =
                soonest_iter(self.convs.lock().iter(), |id| !self.shared.is_elsewhere(id));
            self.arm_wakes(soonest);
        }
    }

    /// Whether conversation `id` takes a wake-up's message now: no turn at work or queued,
    /// nothing waiting for a call (a limit, an outage), no mail on its way (one that does not
    /// open), not held after the user's Stop. Else the wake-up waits for the end of the next turn
    /// (the user's next message, after a Stop): it never piles up.
    fn free_for_wake(&self, id: &str) -> bool {
        if self.at_work(id) || self.subchats.held.lock().contains(id) {
            return false;
        }
        if self
            .convs
            .lock()
            .get(id)
            .is_some_and(|m| !m.mail.is_empty())
        {
            return false;
        }
        // Shared: the conversation's handle, read past the chats' lock.
        let chat = self.chats.lock().get(id).map(Arc::clone);
        chat.is_none_or(|c| c.st.lock().wait.is_empty())
    }

    /// Wake-up `name` of conversation `id` runs: its message on its way to the journal (as a
    /// report is, never lost, never logged twice), then its next time, or its end.
    fn run_wake(self: &Arc<Self>, id: &str, name: &str, now: i64) {
        let mut text = None;
        self.convs.lock().update(id, |m| {
            let Some(at) = m.wakes.iter().position(|w| w.name == name) else {
                return;
            };
            let (said, after) = run(&m.wakes[at], now, self.wakes.1, &cadence::System);
            text = said;
            match after {
                Some(w) => m.wakes[at] = w,
                None => {
                    m.wakes.remove(at);
                }
            }
        });
        if let Some(text) = text {
            self.post_mail(id, text);
        }
    }

    /// A turn of conversation `id` ended: the wake-ups that waited for it run now, but after
    /// the user's Stop, where they wait for their next time.
    pub(crate) fn wakes_after_turn(self: &Arc<Self>, id: &str, stopped: bool) {
        let waiting: Vec<String> = match self.convs.lock().get(id) {
            // Copied: the names of those that wait, a few.
            Some(m) => m
                .wakes
                .iter()
                .filter(|w| w.waiting)
                .map(|w| w.name.clone())
                .collect(),
            None => return,
        };
        if waiting.is_empty() {
            return;
        }
        let now = now_ms();
        for name in &waiting {
            if !stopped && !self.free_for_wake(id) {
                // Another turn comes at once (the queue): it waits for that one's end.
                continue;
            }
            if stopped {
                self.convs.lock().update(id, |m| {
                    if let Some(w) = m.wakes.iter_mut().find(|w| &w.name == name) {
                        w.waiting = false;
                        w.next =
                            cadence::after(&w.every, w.next, now, &cadence::System).unwrap_or(now);
                    }
                });
            } else {
                self.run_wake(id, name, now);
            }
        }
        self.emit_conversations();
    }

    /// Sets wake-up `asked` on conversation `id`, in the place of one of its name (an agent's
    /// keeps that one's pause): what it is now, or why not.
    pub(crate) fn set_wake(
        &self,
        id: &str,
        asked: &Asked<'_>,
        by: Setter,
    ) -> Result<Wake, Refused> {
        let mut w = make(asked, now_ms(), &cadence::System)?;
        let mut found = false;
        self.convs.lock().update(id, |m| {
            found = true;
            if by == Setter::Agent {
                w.paused = m.wakes.iter().any(|x| x.name == w.name && x.paused);
            }
            m.wakes.retain(|x| x.name != w.name);
            // Cloned: the meta and the answer each keep it.
            m.wakes.push(w.clone());
        });
        if !found {
            return Err(Refused::NoChat);
        }
        self.emit_conversations();
        Ok(w)
    }

    /// Removes wake-up `name` of conversation `id`: where it stood and what it was, for an undo.
    pub(crate) fn remove_wake(&self, id: &str, name: &str) -> Option<(usize, Wake)> {
        let mut gone = None;
        self.convs.lock().update(id, |m| {
            if let Some(at) = m.wakes.iter().position(|w| w.name == name) {
                gone = Some((at, m.wakes.remove(at)));
            }
        });
        if gone.is_some() {
            self.emit_conversations();
        }
        gone
    }

    /// Pauses or resumes wake-up `name` of conversation `id` (one resumed past its end ends):
    /// whether it was there.
    pub(crate) fn pause_wake(&self, id: &str, name: &str, paused: bool) -> bool {
        let now = now_ms();
        let mut found = false;
        self.convs.lock().update(id, |m| {
            if let Some(at) = m.wakes.iter().position(|w| w.name == name) {
                found = true;
                if !pause(&mut m.wakes[at], paused, now, &cadence::System) {
                    m.wakes.remove(at);
                }
            }
        });
        if found {
            self.emit_conversations();
        }
        found
    }
}

impl Engine {
    /// The user sets a wake-up by its `/wake` words (`words::read`): nothing, or why it is not
    /// set, in the interface's language.
    pub fn set_wake(&self, id: &str, words: &str) -> Result<(), String> {
        let Some(w) = words::read(words, now_ms(), &cadence::System) else {
            // Owned: the answer travels to the interface.
            return Err(said::wake_bad_cadence().to_string());
        };
        match self.inner.set_wake(id, &w.asked(), Setter::User) {
            Ok(_) => Ok(()),
            // Owned: the answer travels to the interface.
            Err(why) => Err(said::refused(&why).to_string()),
        }
    }

    /// Removes wake-up `name` of conversation `id` (its line's "Stop"): what an undo puts back.
    pub fn remove_wake(&self, id: &str, name: &str) -> Option<(usize, Wake)> {
        self.inner.remove_wake(id, name)
    }

    /// Pauses wake-up `name` of conversation `id`, or resumes it at its next time from now.
    pub fn pause_wake(&self, id: &str, name: &str, paused: bool) {
        self.inner.pause_wake(id, name, paused);
    }

    /// Puts back a wake-up removed (an undo) at its place, its next time as it was or, past, the
    /// next one from now; nothing when one of its name came meanwhile.
    pub fn put_wake(&self, id: &str, at: usize, mut wake: Wake) {
        let now = now_ms();
        if wake.every == Every::Minutes(0) || wake.left == Some(0) {
            return;
        }
        if wake.next <= now {
            let Some(next) = cadence::after(&wake.every, wake.next, now, &cadence::System) else {
                return;
            };
            wake.next = next;
        }
        if wake.until.is_some_and(|u| wake.next > u) {
            return;
        }
        (wake.waiting, wake.late) = (false, false);
        self.inner.convs.lock().update(id, |m| {
            if !m.wakes.iter().any(|w| w.name == wake.name) {
                let at = at.min(m.wakes.len());
                m.wakes.insert(at, wake);
            }
        });
        self.inner.emit_conversations();
    }
}
