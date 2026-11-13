//! Dictation in the terminal (`alpaa_engine::dictation`), with the microphone of the machine it
//! runs on: Alt+D or the palette listens; Alt+D again or Enter writes what was said at the
//! cursor (Enter again while it is written sends the message once it is in); Escape drops it.
//! The terminal listens as a window's pane does, whatever conversation it shows meanwhile: the
//! status line says so in each, and the words go to the one shown when they are asked for.
//! With no model here, the status line offers the one recommended for the language, with its
//! size, and Alt+D again fetches it (its only network call; the window's settings choose
//! another). The status line says where it is, a few bars showing how loud the sound comes.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use alpaa_engine::dictation::catalog::Model;
use alpaa_engine::dictation::store::FetchError;
use alpaa_engine::dictation::{Failure, Heard, ModelState, Start};

use super::App;
use crate::port::Port;
use crate::texts;

/// The readings the meter shows, the newest last.
pub const LEVELS: usize = 5;

/// How often the meter reads the microphone (the window's pace), and four times a second when
/// the animations are reduced.
const READ_EVERY: Duration = Duration::from_millis(80);
const READ_CALM: Duration = Duration::from_millis(250);

/// What went wrong.
pub enum Trouble {
    Dictation(Failure),
    Fetch(FetchError),
}

/// Where the terminal's dictation is.
#[derive(Default)]
pub struct Dictating {
    /// The dictation listening, and the conversation it began in.
    listening: Option<(u64, String)>,
    /// The dictations being written: the conversation each began in, and whether its message
    /// goes once its words are in.
    writing: HashMap<u64, (String, bool)>,
    /// The model offered for a fetch, in the conversation that asked to dictate.
    offer: Option<(String, &'static Model)>,
    /// A model being fetched: bytes got, of how many.
    fetching: Option<(u64, u64)>,
    /// What went wrong last, and in which conversation (None: a fetch, said wherever).
    failed: Option<(Option<String>, Trouble)>,
    /// Nothing was heard in that conversation, until its next dictation.
    nothing: Option<String>,
    /// How loud the microphone was at its last readings.
    pub levels: [f32; LEVELS],
    /// When the meter reads the microphone next: on its own pace, whatever else wakes the
    /// screen (a key read early would shorten a bar).
    next_read: Option<Instant>,
}

impl<P: Port> App<P> {
    /// Whether the microphone listens, whatever conversation shows.
    pub fn listening(&self) -> bool {
        self.dictating.listening.is_some()
    }

    /// The projects' names of the conversation shown: hints to the model.
    fn project_names(&self) -> Vec<String> {
        // Owned: a few names, handed to the dictation's thread.
        self.folders()
            .iter()
            .filter_map(|f| f.file_name())
            .map(|n| n.to_string_lossy().into_owned())
            .collect()
    }

    /// Alt+D: listens in the conversation shown, or writes what was heard; with no model here,
    /// the offer to fetch one, which the same key again takes.
    pub(super) fn dictate(&mut self) {
        let Some(id) = self.current.clone() else {
            return;
        };
        if self.finish_dictation() {
            return;
        }
        let Some(d) = self.port.dictation() else {
            return;
        };
        let state = &mut self.dictating;
        state.failed = None;
        state.nothing = None;
        let offered = state.offer.take();
        match d.start() {
            Start::Listening(n) => {
                state.listening = Some((n, id));
                state.levels = [0.0; LEVELS];
            }
            // On its way: its progress is said on the status line.
            Start::NeedsModel(_) if state.fetching.is_some() => {}
            Start::NeedsModel(m) if offered.is_some_and(|(c, o)| c == id && o.id == m.id) => {
                d.fetch(&m.id);
                state.fetching = Some((0, m.size));
            }
            Start::NeedsModel(m) => state.offer = Some((id, m)),
        }
    }

    /// Enter while it listens: what was said is written, in the conversation shown. Whether it
    /// listened.
    pub(super) fn finish_dictation(&mut self) -> bool {
        let Some((n, began)) = self.dictating.listening.take() else {
            return false;
        };
        // Copied: the conversation the words go to, kept until they come.
        let id = self.current.clone().unwrap_or(began);
        let projects = self.project_names();
        self.dictating.writing.insert(n, (id, false));
        if let Some(d) = self.port.dictation() {
            d.finish(projects);
        }
        true
    }

    /// Enter in the conversation shown while its words are written: the message goes once
    /// they are in. Whether some were.
    pub(super) fn send_when_written(&mut self) -> bool {
        let Some(id) = self.current.as_deref() else {
            return false;
        };
        let mut any = false;
        for (c, send) in self.dictating.writing.values_mut() {
            if c == id {
                *send = true;
                any = true;
            }
        }
        // The cards it answers are decided now, as Enter was pressed.
        if any {
            // Copied: the id outlives the borrow of the conversation shown.
            let id = id.to_string();
            self.decide_cards(&id, std::time::Instant::now());
        }
        any
    }

    /// Escape while it listens, or while its offer shows: dropped. Whether there was one.
    pub(super) fn cancel_dictation(&mut self) -> bool {
        let here = self.current.as_deref();
        // What was said being written here: abandoned, and the engine's process ends.
        let before = self.dictating.writing.len();
        let d = self.port.dictation();
        self.dictating.writing.retain(|&n, (c, _)| {
            let here = Some(c.as_str()) == here;
            if here && let Some(d) = d {
                d.abandon(n);
            }
            !here
        });
        if self.dictating.writing.len() < before {
            return true;
        }
        // An offer leaves Escape to a turn that runs: Stop works at once, always.
        let offer = self
            .dictating
            .offer
            .as_ref()
            .is_some_and(|(c, _)| Some(c.as_str()) == here)
            && !self.thread().is_some_and(|t| t.running());
        if !self.listening() && !offer {
            return false;
        }
        self.dictating.offer = None;
        if self.dictating.listening.take().is_some()
            && let Some(d) = self.port.dictation()
        {
            d.cancel();
        }
        true
    }

    /// How loud the microphone is, read at its pace while it listens.
    pub(super) fn read_level(&mut self, now: Instant) {
        if self.dictating.listening.is_none() {
            self.dictating.next_read = None;
            return;
        }
        if self.dictating.next_read.is_some_and(|at| now < at) {
            return;
        }
        let every = if self.setup.still {
            READ_CALM
        } else {
            READ_EVERY
        };
        self.dictating.next_read = Some(now + every);
        let level = self.port.dictation().map_or(0.0, |d| d.level());
        let levels = &mut self.dictating.levels;
        levels.rotate_left(1);
        levels[LEVELS - 1] = level;
    }

    /// When the meter reads the microphone next, while it listens.
    pub(super) fn next_level_read(&self) -> Option<Instant> {
        self.dictating
            .listening
            .as_ref()
            .and(self.dictating.next_read)
    }

    /// How loud the microphone was at its last readings, the newest last; nothing once it no
    /// longer listens.
    pub fn dictation_levels(&self) -> [f32; LEVELS] {
        if self.listening() {
            self.dictating.levels
        } else {
            [0.0; LEVELS]
        }
    }

    /// What the dictation said.
    pub(super) fn heard(&mut self, h: Heard) {
        let state = &mut self.dictating;
        match h {
            Heard::Listening(_) | Heard::Writing(_) => {}
            Heard::Text(n, text) => {
                let Some((id, send)) = state.writing.remove(&n) else {
                    return;
                };
                if text.trim().is_empty() {
                    state.nothing = Some(id);
                    return;
                }
                let c = self.drafts.entry(id.clone()).or_default();
                let glued = c
                    .text
                    .chars()
                    .next_back()
                    .is_some_and(|ch| !ch.is_whitespace());
                // Allocated: the words with their space, once per dictation.
                let words = if glued { format!(" {text}") } else { text };
                c.insert(&words);
                // Words written are no keystroke of the user's: what a held send decided at
                // Enter stays.
                let decided = self.card_decided.take();
                self.typed(&id);
                self.card_decided = decided;
                if send && self.current.as_deref() == Some(id.as_str()) {
                    self.send();
                }
            }
            Heard::Failed(n, f) => {
                let id = match state.listening.take() {
                    Some((l, id)) if l == n => Some(id),
                    other => {
                        state.listening = other;
                        state.writing.remove(&n).map(|(id, _)| id)
                    }
                };
                // A dictation abandoned, or cancelled, says nothing.
                if id.is_some() {
                    state.failed = Some((id, Trouble::Dictation(f)));
                }
            }
            Heard::Unfetched { why, .. } => state.failed = Some((None, Trouble::Fetch(why))),
            Heard::Model { state: model, .. } => match model {
                ModelState::Fetching { got, of } => state.fetching = Some((got, of)),
                ModelState::Here | ModelState::Absent => state.fetching = None,
            },
        }
    }

    /// The status line's words while the user speaks, the words are written in the conversation
    /// shown, or a model is offered there, and whether the meter goes before them (low while
    /// the words are written, as in the window). Allocated: the line.
    pub fn dictation_line(&self) -> Option<(bool, String)> {
        let here = self.current.as_deref()?;
        let state = &self.dictating;
        if self.listening() {
            return Some((true, texts::dictation_listening().to_string()));
        }
        if state.writing.values().any(|(c, _)| c == here) {
            return Some((true, texts::dictation_writing().to_string()));
        }
        if let Some((c, m)) = &state.offer
            && c == here
        {
            let size = texts::megabytes().replace("{n}", &(m.size / 1_000_000).to_string());
            let line = texts::dictation_offer_key()
                .replace("{model}", &m.name)
                .replace("{size}", &size);
            return Some((false, line));
        }
        None
    }

    /// What dictation has to say in the conversation shown once it is done (a failure, a model
    /// coming, nothing heard): after what the conversation itself says. Allocated: the line.
    pub fn dictation_note(&self) -> Option<String> {
        let here = self.current.as_deref()?;
        let state = &self.dictating;
        if let Some((at, trouble)) = &state.failed
            && at.as_deref().is_none_or(|c| c == here)
            && let Some(line) = failed(trouble)
        {
            return Some(line);
        }
        if let Some((got, of)) = state.fetching {
            let pct = (got.saturating_mul(100) / of.max(1)).min(100);
            return Some(texts::dictation_fetching().replace("{pct}", &pct.to_string()));
        }
        (state.nothing.as_deref() == Some(here))
            .then(|| texts::dictation_heard_nothing().to_string())
    }
}

/// What went wrong, in a line (a stop the user asked says nothing).
fn failed(t: &Trouble) -> Option<String> {
    // Owned: the line's words.
    Some(match t {
        Trouble::Dictation(Failure::NoMicrophone) => texts::dictation_no_mic().to_string(),
        Trouble::Dictation(Failure::Microphone(why)) => {
            texts::dictation_mic_failed().replace("{why}", why)
        }
        Trouble::Dictation(Failure::Model(why)) => {
            texts::dictation_model_failed().replace("{why}", why)
        }
        Trouble::Dictation(Failure::Stopped) => texts::dictation_stopped().to_string(),
        Trouble::Dictation(Failure::Unstarted(why)) => {
            texts::dictation_unstarted().replace("{why}", why)
        }
        Trouble::Fetch(FetchError::Fingerprint) => texts::dictation_fetch_bad().to_string(),
        Trouble::Fetch(FetchError::Network(why)) => {
            texts::dictation_fetch_failed().replace("{why}", why)
        }
        Trouble::Fetch(FetchError::Disk(why)) => {
            texts::dictation_disk_failed().replace("{why}", why)
        }
        Trouble::Fetch(FetchError::Stopped) => return None,
    })
}
