//! A dictation's models fetched, stopped and taken away, on the user's gesture; the silences
//! model with any of them, when it is not here yet.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use super::{Dictation, Heard, ModelState, catalog, store};

/// A model's file still open (a transcription reads it) is removed again this often, this many
/// times: a minute in all.
const REMOVE_AGAIN: std::time::Duration = std::time::Duration::from_secs(2);
const REMOVE_TRIES: usize = 30;

impl Dictation {
    /// Fetches model `id` (the user's gesture), telling its progress.
    pub fn fetch(&self, id: &str) {
        let Some(m) = catalog::get(id) else {
            return;
        };
        let stop = Arc::new(AtomicBool::new(false));
        {
            let mut fetching = self.fetching.lock();
            if fetching.iter().any(|(f, _)| f == id) {
                return;
            }
            // Owned: the list names the model while it comes; its stop shared with the task.
            fetching.push((m.id.clone(), Arc::clone(&stop)));
        }
        // Shared with the task, which outlives this call; the data folder copied for it.
        let (ground, source, tell, here) = (
            Arc::clone(&self.ground),
            Arc::clone(&self.source),
            self.tell.clone(),
            Arc::clone(&self.here),
        );
        let data: PathBuf = self.ground.data.clone();
        let fetching = Arc::clone(&self.fetching);
        self.ground.rt.spawn(async move {
            let told = |got| {
                let _ = tell.send(Heard::Model {
                    // Owned: each progress names its model.
                    id: m.id.clone(),
                    state: ModelState::Fetching { got, of: m.size },
                });
            };
            let stopped = || stop.load(Ordering::SeqCst) || (ground.leaving)();
            let done = store::fetch_again(&data, m, source.as_ref(), told, &stopped).await;
            // Whole and checked only when it went to the end: its file is in place.
            let state = if done.is_ok() {
                // Owned: the set names the model.
                here.lock().insert(m.id.clone());
                ModelState::Here
            } else {
                ModelState::Absent
            };
            fetching.lock().retain(|(f, _)| *f != m.id);
            if let Err(why) = done
                && why != store::FetchError::Stopped
            {
                tracing::warn!("dictation: {} was not fetched: {why:?}", m.id);
                // Owned: the event names the model.
                let _ = tell.send(Heard::Unfetched {
                    id: m.id.clone(),
                    why,
                });
            }
            let _ = tell.send(Heard::Model {
                // Owned: the last word on this model.
                id: m.id.clone(),
                state,
            });
            // The silences model comes after it, small, on the same gesture; without it, the
            // recordings go whole.
            let silence = catalog::silence();
            if state == ModelState::Here && !store::here(&data, silence) {
                let fetched = store::fetch_again(&data, silence, source.as_ref(), |_| {}, &stopped);
                if let Err(why) = fetched.await {
                    tracing::warn!("dictation: the silences model was not fetched: {why:?}");
                }
            }
        });
    }

    /// Stops fetching model `id`.
    pub fn stop_fetch(&self, id: &str) {
        if let Some((_, stop)) = self.fetching.lock().iter().find(|(f, _)| f == id) {
            stop.store(true, Ordering::SeqCst);
        }
    }

    /// Takes model `id` away from this machine, let go first if it is the one loaded; off the
    /// caller's thread. A file the system keeps (a transcription reads it) stays here.
    pub fn remove(&self, id: &str) {
        let Some(m) = catalog::get(id) else {
            return;
        };
        self.here.lock().remove(&m.id);
        // Shared with the task; the data folder copied for it.
        let (ear, tell, data, here) = (
            Arc::clone(&self.ear),
            self.tell.clone(),
            self.ground.data.clone(),
            Arc::clone(&self.here),
        );
        self.ground.rt.spawn_blocking(move || {
            let file = store::file(&data, m);
            ear.unload(Some(&file));
            // A transcription under way keeps the file open until it ends, and the model is let
            // go then: tried again a while.
            let mut removed = store::remove(&data, m);
            for _ in 0..REMOVE_TRIES {
                if removed.is_ok() {
                    break;
                }
                std::thread::sleep(REMOVE_AGAIN);
                removed = store::remove(&data, m);
            }
            let state = match removed {
                Ok(()) => ModelState::Absent,
                Err(e) => {
                    tracing::warn!("dictation: {} was not removed: {e}", m.id);
                    // Owned: the set names the model, still here.
                    here.lock().insert(m.id.clone());
                    ModelState::Here
                }
            };
            let _ = tell.send(Heard::Model {
                // Owned: the event names its model.
                id: m.id.clone(),
                state,
            });
        });
    }
}
