//! Dictation: what the user says becomes text in the field they type in, on this machine, by a
//! speech model of the transcription engine (`run`), in a process of its own (`worker`), once
//! its file is here (`store`); its silences are taken out first (`silence`). Nothing
//! leaves the machine but the model's file, fetched on the user's gesture from the revision the
//! catalog pins (`catalog`); the sound is never written anywhere.
//!
//! A front end makes its own `Dictation` (the microphone is the one of the machine it runs on):
//! `start` listens and numbers the dictation, `finish` gives its text (`Heard`), `cancel` drops
//! what was heard. The model is loaded as listening starts, and let go a while after the last
//! dictation (the settings say how long). What it hears loses its hesitations and takes the
//! user's own words (`words`).

// TEMP: the rest of item 24: the text written while the user speaks (a streaming model fed as
// the sound comes, its words shown before they are final), a cleanup by a text model of the
// user's connectors, online providers through the connectors' keys, the choice of a graphics
// device (on Windows and Linux a graphics module needs the Vulkan SDK to build) (waits on: the
// user's real check of dictation with tools/dictation-check.ps1, then the next agent on item 24).

pub mod catalog;
mod fetch;
pub mod mic;
pub mod run;
pub mod said;
mod seams;
pub mod silence;
pub mod store;
pub mod words;
pub mod worker;
mod write;

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};

use crate::Engine;
use catalog::Model;
pub use seams::Seams;
use write::{Writer, let_go_later};

/// The dictation's settings (`[dictation]`): nothing written while each is its default.
// Clone: part of `Config`, which is copied out of its lock for each reader.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct DictationConfig {
    /// The model used; None: the one recommended for the language.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// The language spoken (an ISO code); None: the interface's.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
    /// Minutes the model stays loaded after a dictation; None: 15. Zero: let go at once.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub keep: Option<u32>,
    /// The user's own words, one entry per line (`words`).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub words: Vec<String>,
}

impl DictationConfig {
    pub fn is_default(&self) -> bool {
        *self == DictationConfig::default()
    }

    /// The language spoken: the one chosen, else the interface's.
    pub fn language(&self) -> String {
        match &self.language {
            // Owned: a short code, read once per dictation.
            Some(l) => l.clone(),
            // Owned: a short code, as a chosen one is.
            None => match crate::lang::current() {
                crate::lang::Lang::Fr => "fr".to_string(),
                crate::lang::Lang::En => "en".to_string(),
            },
        }
    }

    /// The model used: the one chosen, else the one recommended for the language.
    pub fn model(&self) -> Option<&'static Model> {
        self.model
            .as_deref()
            .and_then(catalog::get)
            .or_else(|| catalog::recommended_for(&self.language()))
    }

    /// How long the model stays loaded after a dictation.
    pub fn keep_for(&self) -> Duration {
        Duration::from_secs(u64::from(self.keep.unwrap_or(15)) * 60)
    }
}

/// The choices of how long the model stays loaded, in minutes (the settings' list).
pub const KEEPS: [u32; 6] = [0, 2, 5, 15, 60, u32::MAX];

/// What a dictation tells its front end. Each dictation is numbered by `start`, so its words go
/// where it began, whatever began since.
#[derive(Debug, PartialEq)]
pub enum Heard {
    /// A model's file: fetched so far (`got` of `of` bytes), here, or not.
    Model { id: String, state: ModelState },
    /// Dictation `n`'s microphone listens.
    Listening(u64),
    /// What dictation `n` heard is being written.
    Writing(u64),
    /// The text dictation `n` heard (empty: nothing was said).
    Text(u64, String),
    /// Dictation `n` failed: why.
    Failed(u64, Failure),
    /// Fetching model `id` failed: why.
    Unfetched { id: String, why: store::FetchError },
}

// Copy: two numbers at most, read by each frame that draws a model's row.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ModelState {
    Absent,
    Fetching { got: u64, of: u64 },
    Here,
}

#[derive(Debug, PartialEq)]
pub enum Failure {
    /// No microphone on this machine.
    NoMicrophone,
    /// The microphone would not open (the system's words).
    Microphone(String),
    /// The model could not be loaded or could not write (the engine's words).
    Model(String),
    /// The engine stopped while it loaded or wrote (it aborted, or the machine ran out of
    /// memory); the next dictation starts it again.
    Stopped,
    /// The engine's process did not start (the system's words).
    Unstarted(String),
}

/// What `start` did.
#[derive(Debug, PartialEq)]
pub enum Start {
    /// Dictation `n` listens (its microphone opens: `Heard::Listening`, or `Heard::Failed`).
    Listening(u64),
    /// No model is here yet: this one would be fetched (on the user's gesture only).
    NeedsModel(&'static Model),
}

/// The models being fetched, by id, each with its stop.
type Fetching = Arc<Mutex<Vec<(String, Arc<AtomicBool>)>>>;

/// Where the microphone is.
struct Listen {
    now: Now,
    /// The dictations finished while their microphone still opened, with their hints: each is
    /// written once its microphone has opened, and the next dictation may begin meanwhile.
    finishing: Vec<(u64, Vec<String>)>,
}

/// The dictation the microphone is for, and the model it began with (the one that writes it,
/// even if the settings choose another meanwhile).
enum Now {
    Idle,
    /// Dictation `n` opens it, off the caller's thread.
    Opening(u64, &'static Model),
    /// Dictation `n` listens.
    Open(u64, &'static Model, Box<dyn mic::Listening>),
}

/// What a dictation needs of the front end it serves: its data folder, its settings as they are
/// now, a runtime for its work, and whether the app is leaving.
struct Ground {
    data: PathBuf,
    settings: Box<dyn Fn() -> DictationConfig + Send + Sync>,
    rt: tokio::runtime::Handle,
    leaving: Box<dyn Fn() -> bool + Send + Sync>,
}

/// A front end's dictation.
pub struct Dictation {
    /// Shared with the dictation's tasks.
    ground: Arc<Ground>,
    /// A dictation of its own (`standalone`): its runtime, and the flag that tells its tasks
    /// it is gone.
    own: Option<(tokio::runtime::Runtime, Arc<AtomicBool>)>,
    /// Shared with the thread that opens it.
    mic: Arc<dyn mic::Mic>,
    ear: Arc<dyn run::Ear>,
    source: Arc<dyn store::Source>,
    /// Shared with the thread that opens the microphone.
    listen: Arc<Mutex<Listen>>,
    /// The models whose files are here, checked: read once off the caller's thread, then kept
    /// as fetches and removals go (never a disk read to draw).
    here: Arc<Mutex<HashSet<String>>>,
    /// The models being fetched, each with its stop. Shared with the fetches' tasks.
    fetching: Fetching,
    /// Counts the dictations: their numbers, and a model is let go only if none came since its
    /// wait began.
    uses: Arc<AtomicU64>,
    tell: UnboundedSender<Heard>,
}

impl Dictation {
    /// A dictation for a front end of `engine`; what it tells comes on the receiver. The models
    /// here are read off the caller's thread, and what a killed fetch left is taken away.
    pub fn new(engine: &Engine, seams: Seams) -> (Dictation, UnboundedReceiver<Heard>) {
        // Shared: the settings and the app's leaving are read in the engine as they are.
        let (settings, leaving) = (Arc::clone(&engine.inner), Arc::clone(&engine.inner));
        let ground = Ground {
            // Owned: the folder, for the dictation's run.
            data: engine.inner.paths.data.clone(),
            settings: Box::new(move || settings.config.read().dictation.clone()),
            rt: engine.inner.rt.clone(),
            leaving: Box::new(move || leaving.leaving()),
        };
        Dictation::on(ground, seams)
    }

    /// A dictation of its own, for a front end that may not run the engine (a terminal that is
    /// a client of the window's): its data folder `data`, its settings as `settings` reads them,
    /// on a small runtime of its own, stopped with it.
    pub fn standalone(
        data: &std::path::Path,
        settings: impl Fn() -> DictationConfig + Send + Sync + 'static,
        seams: Seams,
    ) -> std::io::Result<(Dictation, UnboundedReceiver<Heard>)> {
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .thread_name("a1pa-dictation")
            .enable_all()
            .build()?;
        // Shared with the tasks, which stop once the dictation is gone.
        let gone = Arc::new(AtomicBool::new(false));
        let seen = Arc::clone(&gone);
        let ground = Ground {
            // Owned: the folder, for the dictation's run.
            data: data.to_path_buf(),
            settings: Box::new(settings),
            rt: rt.handle().clone(),
            leaving: Box::new(move || seen.load(Ordering::SeqCst)),
        };
        let (mut d, rx) = Dictation::on(ground, seams);
        d.own = Some((rt, gone));
        Ok((d, rx))
    }

    fn on(ground: Ground, seams: Seams) -> (Dictation, UnboundedReceiver<Heard>) {
        let (tell, rx) = unbounded_channel();
        let d = Dictation {
            ground: Arc::new(ground),
            own: None,
            mic: Arc::from(seams.mic),
            ear: seams.ear,
            source: seams.source,
            listen: Arc::new(Mutex::new(Listen {
                now: Now::Idle,
                finishing: Vec::new(),
            })),
            here: Arc::new(Mutex::new(HashSet::new())),
            fetching: Arc::new(Mutex::new(Vec::new())),
            uses: Arc::new(AtomicU64::new(0)),
            tell,
        };
        if seams.chosen_here
            && let Some(m) = d.settings().model.as_deref().and_then(catalog::get)
        {
            // Owned: the set names the model.
            d.here.lock().insert(m.id.clone());
        }
        // Shared with the reading task; the data folder copied for it.
        let (here, tell, data) = (Arc::clone(&d.here), d.tell.clone(), d.ground.data.clone());
        d.ground.rt.spawn_blocking(move || {
            store::clean(&data);
            for m in catalog::all().iter().filter(|m| store::here(&data, m)) {
                // Owned: the set names the model.
                here.lock().insert(m.id.clone());
                let _ = tell.send(Heard::Model {
                    // Owned: the event names the model.
                    id: m.id.clone(),
                    state: ModelState::Here,
                });
            }
        });
        (d, rx)
    }

    fn settings(&self) -> DictationConfig {
        // Copied: a few short values, read out of the lock.
        (self.ground.settings)()
    }

    fn data(&self) -> &std::path::Path {
        &self.ground.data
    }

    /// The state of model `m` on this machine, as last read (no disk read).
    pub fn state(&self, m: &Model) -> ModelState {
        if self.fetching.lock().iter().any(|(id, _)| *id == m.id) {
            return ModelState::Fetching { got: 0, of: m.size };
        }
        if self.here.lock().contains(&m.id) {
            ModelState::Here
        } else {
            ModelState::Absent
        }
    }

    /// The model dictation uses now, and whether its file is here: the one chosen, else the
    /// best one here that speaks the language, else the one recommended for it.
    pub fn model(&self) -> Option<(&'static Model, bool)> {
        let settings = self.settings();
        let here = self.here.lock();
        if let Some(m) = settings.model.as_deref().and_then(catalog::get) {
            return Some((m, here.contains(&m.id)));
        }
        let lang = settings.language();
        if let Some(m) = catalog::for_language(Some(&lang))
            .into_iter()
            .find(|m| here.contains(&m.id))
        {
            return Some((m, true));
        }
        let m = settings.model()?;
        Some((m, here.contains(&m.id)))
    }

    /// Whether the microphone listens, or opens.
    pub fn is_listening(&self) -> bool {
        !matches!(self.listen.lock().now, Now::Idle)
    }

    /// How loud the microphone is now (0 when it does not listen): the sign that sound comes.
    pub fn level(&self) -> f32 {
        match &self.listen.lock().now {
            Now::Open(_, _, l) => l.level(),
            _ => 0.0,
        }
    }

    /// Starts listening, the model loading meanwhile: the microphone opens off the caller's
    /// thread (`Heard::Listening`, or `Heard::Failed` if it cannot). With no model here, nothing
    /// starts: the one that would be fetched is said. Listening already, the same dictation goes
    /// on.
    pub fn start(&self) -> Start {
        let model = self.model();
        let mut listen = self.listen.lock();
        if let Now::Opening(n, _) | Now::Open(n, _, _) = listen.now {
            return Start::Listening(n);
        }
        let Some((m, here)) = model else {
            // INVARIANT: the catalog is built in and holds its default model (a test checks).
            return Start::NeedsModel(&catalog::all()[0]);
        };
        if !here {
            return Start::NeedsModel(m);
        }
        let n = self.uses.fetch_add(1, Ordering::SeqCst) + 1;
        listen.now = Now::Opening(n, m);
        drop(listen);
        // Shared with the thread that opens the microphone, then writes if asked meanwhile.
        let (mic, listen, me) = (
            Arc::clone(&self.mic),
            Arc::clone(&self.listen),
            self.writer(n, m),
        );
        self.ground.rt.spawn_blocking(move || {
            let opened = mic.open();
            let mut state = listen.lock();
            let mine = matches!(state.now, Now::Opening(o, _) if o == n);
            let finished = state
                .finishing
                .iter()
                .position(|(m, _)| *m == n)
                .map(|at| state.finishing.remove(at).1);
            match opened {
                Ok(l) if mine => {
                    state.now = Now::Open(n, me.m, l);
                    let _ = me.tell.send(Heard::Listening(n));
                }
                Ok(l) => {
                    drop(state);
                    match finished {
                        Some(projects) => {
                            let _ = me.tell.send(Heard::Listening(n));
                            me.write(l, projects);
                        }
                        // Cancelled while it opened.
                        None => drop(l.stop()),
                    }
                }
                Err(e) => {
                    if mine {
                        state.now = Now::Idle;
                    }
                    drop(state);
                    let failure = match e {
                        mic::MicError::None => Failure::NoMicrophone,
                        mic::MicError::Refused(why) => Failure::Microphone(why),
                    };
                    let _ = me.tell.send(Heard::Failed(n, failure));
                    let_go_later(&me.rt, me.ear, &me.file, me.uses, me.keep);
                }
            }
        });
        // Loaded while the user speaks: the text comes sooner once they stop.
        let (ear, file) = (Arc::clone(&self.ear), store::file(self.data(), m));
        self.ground.rt.spawn_blocking(move || {
            if let Err(e) = ear.load(&file) {
                tracing::warn!("dictation: the model did not load: {e:?}");
            }
        });
        Start::Listening(n)
    }

    /// What writes what dictation `n` heard with model `m`, for a task that outlives the caller.
    fn writer(&self, n: u64, m: &'static Model) -> Writer {
        let settings = self.settings();
        Writer {
            n,
            m,
            file: store::file(self.data(), m),
            // Owned: the folder, read by the writer for the silences model.
            data: self.ground.data.clone(),
            lang: settings.language(),
            keep: settings.keep_for(),
            words: settings.words,
            ear: Arc::clone(&self.ear),
            uses: Arc::clone(&self.uses),
            // A handle to the engine's runtime, for the wait before the model is let go.
            rt: self.ground.rt.clone(),
            // A sender more: the writer tells as it goes.
            tell: self.tell.clone(),
        }
    }

    /// Stops listening and writes what was heard (`Heard::Text`, or why not); while the
    /// microphone still opens, once it has.
    pub fn finish(&self, projects: Vec<String>) {
        let mut state = self.listen.lock();
        match std::mem::replace(&mut state.now, Now::Idle) {
            Now::Open(n, m, l) => {
                drop(state);
                let w = self.writer(n, m);
                self.ground.rt.spawn_blocking(move || w.write(l, projects));
            }
            Now::Opening(n, _) => state.finishing.push((n, projects)),
            Now::Idle => {}
        }
    }

    /// Abandons what dictation `n` is writing (Escape while it is): it says nothing more, and
    /// the engine's process ends if it was writing it; the next dictation starts another.
    pub fn abandon(&self, n: u64) {
        // Shared with the blocking thread: ending the process waits for it.
        let ear = Arc::clone(&self.ear);
        self.ground.rt.spawn_blocking(move || ear.interrupt(n));
    }

    /// Stops listening; what was heard is dropped.
    pub fn cancel(&self) {
        let m = match std::mem::replace(&mut self.listen.lock().now, Now::Idle) {
            Now::Idle => return,
            Now::Opening(_, m) => m,
            Now::Open(_, m, l) => {
                // Off the caller's thread: the microphone's thread is joined.
                self.ground.rt.spawn_blocking(move || drop(l.stop()));
                m
            }
        };
        // Loaded as it began: let go after the same wait as a dictation's.
        let file = store::file(self.data(), m);
        let_go_later(
            &self.ground.rt,
            Arc::clone(&self.ear),
            &file,
            Arc::clone(&self.uses),
            self.settings().keep_for(),
        );
    }
}

impl Drop for Dictation {
    fn drop(&mut self) {
        if let Some((rt, gone)) = self.own.take() {
            gone.store(true, Ordering::SeqCst);
            // Its tasks dropped; a transcription under way ends on its own. In a test, they end
            // before the test's folder goes (a fetch under way made it again), at once: a test's
            // ear is scripted. Waited for only off a runtime, where a thread may block.
            if crate::saver::tested() && tokio::runtime::Handle::try_current().is_err() {
                rt.shutdown_timeout(Duration::from_secs(20));
            } else {
                rt.shutdown_background();
            }
        }
    }
}

/// A scenario's dictation with a model here: the smallest one that speaks French and English
/// (the captures' languages), chosen; the scenario's seams count it as here (never fetched,
/// never loaded, no file: the scenario's ear hears a set sentence).
pub(crate) fn pretend_here(engine: &Engine) {
    if let Some(m) = catalog::all()
        .iter()
        .filter(|m| m.speaks("fr") && m.speaks("en"))
        .min_by_key(|m| m.size)
    {
        // Owned: the settings keep the model's id.
        engine.set_config(|c| c.dictation.model = Some(m.id.clone()));
    }
}

#[cfg(test)]
mod tests;
