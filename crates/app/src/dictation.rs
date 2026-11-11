//! Dictation in the window (`alpaa_engine::dictation`): one for the window, the machine's
//! microphone, started from a pane's composer (its microphone button, Alt+D, Ctrl+D on macOS, the
//! palette), and what was said written back into the composer it began in, whatever began since
//! (each dictation is numbered). A scenario or a script dictates recorded sound into a set
//! sentence, and never opens the microphone nor the network.

use std::collections::HashMap;

use alpaa_engine::Engine;
use alpaa_engine::dictation::catalog::Model as SpeechModel;
use alpaa_engine::dictation::store::FetchError;
use alpaa_engine::dictation::{Dictation, Failure, Heard, ModelState, Seams, Start};
use gpui::{AppContext, Context, Entity, EventEmitter, Task};

/// What the window's dictation tells the composers.
pub enum Dictated {
    /// What was said in pane `pane`'s composer, to write in its field; `send`: Enter was pressed
    /// while it was written, and the message goes once it is in.
    Text { pane: u64, text: String, send: bool },
}

/// What went wrong.
pub enum Trouble {
    /// A dictation.
    Dictation(Failure),
    /// Fetching a model.
    Fetch(FetchError),
}

pub struct Dictating {
    d: Dictation,
    /// The dictation listening, and the pane it began in.
    listening: Option<(u64, u64)>,
    /// The dictations being written, each with the pane it began in and whether its message
    /// goes once it is in.
    writing: HashMap<u64, (u64, bool)>,
    /// The models being fetched: bytes got, of how many.
    pub fetching: HashMap<String, (u64, u64)>,
    /// What went wrong last, and the pane it went wrong in (None: a fetch, said in the
    /// settings and wherever the offer was).
    pub failed: Option<(Option<u64>, Trouble)>,
    /// The offer to fetch a model, in the pane that asked to dictate.
    pub offer: Option<(u64, &'static SpeechModel)>,
    /// Nothing was heard in that pane, until its next dictation.
    pub nothing: Option<u64>,
    /// How loud the microphone was at its last readings, the newest last: the sign that sound
    /// comes, under the composer that listens.
    pub levels: [f32; LEVELS],
    /// Reads the microphone's level while it listens.
    ticker: Option<Task<()>>,
    _pump: Task<()>,
}

/// The readings the meter shows.
pub const LEVELS: usize = 5;
/// How often the meter reads the microphone: often enough to follow a syllable; a quarter
/// second when the animations are reduced.
const TICK: std::time::Duration = std::time::Duration::from_millis(80);
const TICK_CALM: std::time::Duration = std::time::Duration::from_millis(250);

impl EventEmitter<Dictated> for Dictating {}

impl Dictating {
    pub fn new(engine: &Engine, cx: &mut gpui::App) -> Entity<Dictating> {
        let played = std::env::var_os("A1PA_SCENARIO").is_some()
            || std::env::var_os("A1PA_SCRIPT").is_some();
        let seams = if played {
            Seams::scenario()
        } else {
            Seams::machine(&engine.paths().data)
        };
        let (d, mut rx) = Dictation::new(engine, seams);
        cx.new(|cx: &mut Context<Dictating>| {
            let pump = cx.spawn(async move |this, cx| {
                while let Some(h) = rx.recv().await {
                    if this.update(cx, |d, cx| d.heard(h, cx)).is_err() {
                        break;
                    }
                }
            });
            Dictating {
                d,
                listening: None,
                writing: HashMap::new(),
                fetching: HashMap::new(),
                failed: None,
                offer: None,
                nothing: None,
                levels: [0.0; LEVELS],
                ticker: None,
                _pump: pump,
            }
        })
    }

    /// Whether pane `pane`'s composer listens.
    pub fn listening_in(&self, pane: u64) -> bool {
        self.listening.is_some_and(|(_, p)| p == pane)
    }

    /// Whether words dictated in pane `pane` are being written.
    pub fn writing_in(&self, pane: u64) -> bool {
        self.writing.values().any(|(p, _)| *p == pane)
    }

    /// The microphone of pane `pane`'s composer: listens, or writes what was heard (the
    /// projects' names `projects` as hints). Listening in another pane, that dictation is
    /// written there first. With no model here, the offer to fetch one.
    pub fn toggle(&mut self, pane: u64, projects: Vec<String>, cx: &mut Context<Self>) {
        if let Some((_, there)) = self.listening {
            // Copied: the names go with the dictation finished, and are read for the next.
            self.finish(projects.clone(), cx);
            if there == pane {
                return;
            }
        }
        self.failed = None;
        self.nothing = None;
        let offered = self.offer.take();
        match self.d.start() {
            Start::Listening(n) => {
                self.listening = Some((n, pane));
                self.read_levels(cx);
            }
            // On its way: its progress is said under the composer.
            Start::NeedsModel(m) if self.fetching.contains_key(&m.id) => {}
            // The offer open here, the same key again fetches its model.
            Start::NeedsModel(m) if offered.is_some_and(|(p, o)| p == pane && o.id == m.id) => {
                self.fetch(&m.id, cx);
            }
            Start::NeedsModel(m) => self.offer = Some((pane, m)),
        }
        cx.notify();
    }

    /// Reads the microphone's level until it stops listening (a task that ends then).
    fn read_levels(&mut self, cx: &mut Context<Self>) {
        self.levels = [0.0; LEVELS];
        self.ticker = Some(cx.spawn(async move |this, cx| {
            loop {
                let calm = cx
                    .update(|cx| alpaa_ui::ActiveTheme::theme(cx).reduce_motion)
                    .unwrap_or(false);
                cx.background_executor()
                    .timer(if calm { TICK_CALM } else { TICK })
                    .await;
                let listening = this.update(cx, |d, cx| {
                    if d.listening.is_none() {
                        return false;
                    }
                    d.levels.rotate_left(1);
                    d.levels[LEVELS - 1] = d.d.level();
                    cx.notify();
                    true
                });
                if !listening.unwrap_or(false) {
                    break;
                }
            }
        }));
    }

    /// Writes what was heard.
    pub fn finish(&mut self, projects: Vec<String>, cx: &mut Context<Self>) {
        if let Some((n, pane)) = self.listening.take() {
            self.writing.insert(n, (pane, false));
            self.d.finish(projects);
            cx.notify();
        }
    }

    /// Enter in pane `pane` while its words are written: its message goes once they are in.
    /// Whether some were.
    pub fn send_when_written(&mut self, pane: u64) -> bool {
        let mut any = false;
        for (p, send) in self.writing.values_mut() {
            if *p == pane {
                *send = true;
                any = true;
            }
        }
        any
    }

    /// Stops listening: what was heard is dropped. The offer goes too.
    pub fn cancel(&mut self, cx: &mut Context<Self>) {
        if self.listening.take().is_some() {
            self.d.cancel();
        }
        self.offer = None;
        cx.notify();
    }

    /// Escape while pane `pane`'s words are written: abandoned, nothing is written, and the
    /// engine's process ends (the next dictation starts another).
    pub fn abandon(&mut self, pane: u64, cx: &mut Context<Self>) {
        let d = &self.d;
        self.writing.retain(|&n, (p, _)| {
            if *p == pane {
                d.abandon(n);
            }
            *p != pane
        });
        cx.notify();
    }

    /// Pane `pane` is gone: what it listens to is dropped.
    pub fn pane_gone(&mut self, pane: u64, cx: &mut Context<Self>) {
        if self.listening_in(pane) {
            self.cancel(cx);
        }
        if self.offer.is_some_and(|(p, _)| p == pane) {
            self.offer = None;
        }
    }

    /// Whether pane `pane`'s composer has something of dictation to close (Escape).
    pub fn open_in(&self, pane: u64) -> bool {
        self.listening_in(pane) || self.offer.is_some_and(|(p, _)| p == pane)
    }

    /// Fetches model `id` (the user's gesture).
    pub fn fetch(&mut self, id: &str, cx: &mut Context<Self>) {
        self.offer = None;
        self.failed = None;
        self.d.fetch(id);
        cx.notify();
    }

    pub fn stop_fetch(&mut self, id: &str) {
        self.d.stop_fetch(id);
    }

    pub fn remove(&mut self, id: &str, cx: &mut Context<Self>) {
        self.d.remove(id);
        cx.notify();
    }

    /// Model `m`'s state on this machine, its fetch's progress as last told.
    pub fn state(&self, m: &SpeechModel) -> ModelState {
        match self.fetching.get(&m.id) {
            Some(&(got, of)) => ModelState::Fetching { got, of },
            None => self.d.state(m),
        }
    }

    /// The model dictation uses now.
    pub fn model(&self) -> Option<&'static SpeechModel> {
        self.d.model().map(|(m, _)| m)
    }

    fn heard(&mut self, h: Heard, cx: &mut Context<Self>) {
        match h {
            Heard::Listening(_) | Heard::Writing(_) => {}
            Heard::Text(n, text) => {
                if let Some((pane, send)) = self.writing.remove(&n) {
                    if text.trim().is_empty() {
                        self.nothing = Some(pane);
                    } else {
                        cx.emit(Dictated::Text { pane, text, send });
                    }
                }
            }
            Heard::Failed(n, f) => {
                let pane = match self.listening {
                    Some((l, pane)) if l == n => {
                        self.listening = None;
                        Some(pane)
                    }
                    _ => self.writing.remove(&n).map(|(pane, _)| pane),
                };
                // A dictation abandoned, or cancelled, says nothing.
                if pane.is_some() {
                    self.failed = Some((pane, Trouble::Dictation(f)));
                }
            }
            Heard::Unfetched { why, .. } => self.failed = Some((None, Trouble::Fetch(why))),
            Heard::Model { id, state } => match state {
                ModelState::Fetching { got, of } => {
                    self.fetching.insert(id, (got, of));
                }
                ModelState::Here | ModelState::Absent => {
                    self.fetching.remove(&id);
                }
            },
        }
        cx.notify();
    }
}
