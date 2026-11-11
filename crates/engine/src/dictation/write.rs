//! What dictation heard, written: the silence kept from the model, the rest heard in the
//! worker, then made the user's way; and the model let go a while after.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use tokio::sync::mpsc::UnboundedSender;

use super::catalog::{self, Model};
use super::{Failure, Heard, mic, run, store, words};

/// What writes what was heard, on a blocking thread.
pub(super) struct Writer {
    pub(super) n: u64,
    pub(super) m: &'static Model,
    pub(super) file: PathBuf,
    pub(super) data: PathBuf,
    pub(super) lang: String,
    pub(super) keep: Duration,
    pub(super) words: Vec<String>,
    pub(super) ear: Arc<dyn run::Ear>,
    pub(super) uses: Arc<AtomicU64>,
    pub(super) rt: tokio::runtime::Handle,
    pub(super) tell: UnboundedSender<Heard>,
}

/// Below this loudness (root mean square of its loudest 20 ms), a recording is silence: a model
/// given silence may write words nobody said.
const SILENCE: f32 = 0.002;

fn silent(pcm: &[f32]) -> bool {
    pcm.chunks(mic::RATE as usize / 50)
        .map(|f| (f.iter().map(|s| s * s).sum::<f32>() / f.len() as f32).sqrt())
        .all(|loud| loud < SILENCE)
}

impl Writer {
    /// Stops `listening`, writes what it heard with the hints of `projects`, tells it.
    pub(super) fn write(self, listening: Box<dyn mic::Listening>, projects: Vec<String>) {
        let n = self.n;
        let _ = self.tell.send(Heard::Writing(n));
        let pcm = listening.stop();
        let said = if silent(&pcm) {
            // Owned: no words, said as such.
            Heard::Text(n, String::new())
        } else {
            let dict = words::entries(&self.words);
            let hints = words::hints(&dict, &projects);
            let silence = catalog::silence();
            let silence =
                store::here(&self.data, silence).then(|| store::file(&self.data, silence));
            let ask = run::Ask {
                // A model told a language it does not speak would write badly: it finds it.
                lang: self.m.speaks(&self.lang).then_some(self.lang.as_str()),
                hints: &hints,
                silence: silence.as_deref(),
                ticket: n,
            };
            match self.ear.hear(&self.file, &pcm, &ask) {
                Ok(text) => {
                    let text = words::without_hesitations(&text, Some(&self.lang));
                    Heard::Text(n, words::corrected(&text, &dict))
                }
                Err(run::Fault::Said(e)) => Heard::Failed(n, Failure::Model(e)),
                Err(run::Fault::Stopped) => Heard::Failed(n, Failure::Stopped),
                Err(run::Fault::Unstarted(why)) => Heard::Failed(n, Failure::Unstarted(why)),
            }
        };
        let _ = self.tell.send(said);
        let_go_later(&self.rt, self.ear, &self.file, self.uses, self.keep);
    }
}

/// Lets the model at `file` go after `keep`, unless another dictation came meanwhile (forever:
/// never).
pub(super) fn let_go_later(
    rt: &tokio::runtime::Handle,
    ear: Arc<dyn run::Ear>,
    file: &std::path::Path,
    uses: Arc<AtomicU64>,
    keep: Duration,
) {
    if keep >= Duration::from_secs(u64::from(u32::MAX)) {
        return;
    }
    let at = uses.load(Ordering::SeqCst);
    // Owned: the task outlives the caller's path.
    let file = file.to_path_buf();
    // Shared with the blocking thread: ending the engine's process waits for it.
    let blocking = rt.clone();
    rt.spawn(async move {
        tokio::time::sleep(keep).await;
        if uses.load(Ordering::SeqCst) == at {
            blocking.spawn_blocking(move || ear.unload(Some(&file)));
        }
    });
}
