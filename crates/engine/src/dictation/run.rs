//! The speech model at work: loaded from its file once, kept loaded while the user may dictate
//! again (the settings say how long), and asked for the text of what was heard. Behind `Ear`: the
//! app asks a process of its own (`worker`), which runs `Engine`; the tests and the scenarios
//! answer without a model.

use std::path::{Path, PathBuf};

use parking_lot::Mutex;

use super::mic::RATE;

/// What a transcription is asked with.
pub struct Ask<'a> {
    /// The language spoken, as the catalog names it (None: the model finds it, or speaks only
    /// one). The model's own name for it is found in the model.
    pub lang: Option<&'a str>,
    /// Words to listen for: the user's own, the projects' names.
    pub hints: &'a [String],
    /// The voice activity model's file, when it is here: the silences go before the model
    /// writes.
    pub silence: Option<&'a Path>,
    /// The dictation whose words these are, which may be abandoned (`Ear::interrupt`).
    pub ticket: u64,
}

/// Why a model did not load or write.
#[derive(Debug, PartialEq)]
pub enum Fault {
    /// The engine said why (its words).
    Said(String),
    /// The process that ran it stopped (the engine aborted, or the machine ran out of memory),
    /// or was ended (abandoned, or taking far too long).
    Stopped,
    /// The process that runs it did not start (the system's words).
    Unstarted(String),
}

/// What turns speech into text.
pub trait Ear: Send + Sync {
    /// Loads the model at `file` ahead of a transcription (nothing if it is loaded).
    fn load(&self, file: &Path) -> Result<(), Fault>;
    /// The text of `pcm` (16 kHz, mono) by the model at `file`, loaded if it is not.
    fn hear(&self, file: &Path, pcm: &[f32], ask: &Ask<'_>) -> Result<String, Fault>;
    /// Lets the model go, the one at `file` only when it is given: its memory is the system's
    /// again.
    fn unload(&self, file: Option<&Path>);
    /// Abandons the transcription of dictation `ticket`, under way or still to come (its
    /// dictation says nothing of it); another dictation's is left alone.
    fn interrupt(&self, _ticket: u64) {}
}

/// The longest piece a model without long-form decoding is given at once: shorter than its
/// limit, so a piece cut at a quiet moment still fits.
const PIECE_MS: usize = 40_000;
/// Where a piece may end, before its longest: the quietest 20 ms of that last second.
const SEEK_MS: usize = 1_000;
const FRAME: usize = RATE as usize / 50;
/// The shortest piece split again when the model says it is too long or cuts its text.
const SPLIT_MS: usize = 2_000;

/// The transcription engine (transcribe.cpp), on the processor (and Metal on Apple machines),
/// run by the dictation's worker process.
pub struct Engine {
    loaded: Mutex<Option<(PathBuf, transcribe_cpp::Model)>>,
    /// The voice activity model, loaded at the first transcription that has it, on the
    /// processor (it is small); None inside: it would not load, the recordings go whole.
    vad: Mutex<Option<Option<transcribe_cpp::Model>>>,
    /// Held while a model loads, so two loads never hold its weights twice; `loaded` is held
    /// only for a moment, so letting a model go never waits on a load.
    loading: Mutex<()>,
    /// The processor alone: a worker that tried a graphics device failed.
    cpu: bool,
}

impl Engine {
    /// The engine of a worker process, on the processor alone if `cpu`: the backends it may
    /// use are fixed first (the processor's module fitted to this machine, in a build that
    /// chooses it as it runs), and the library's own lines go to the logs.
    pub fn new(cpu: bool) -> Engine {
        native_logs();
        let allowed = if cpu {
            transcribe_cpp::BackendMask::CPU
        } else {
            transcribe_cpp::BackendMask::ALL
        };
        if let Err(e) = transcribe_cpp::init_backends_with(None::<&Path>, allowed) {
            tracing::warn!("dictation: the engine's backends: {e}");
        }
        Engine {
            loaded: Mutex::new(None),
            vad: Mutex::new(None),
            loading: Mutex::new(()),
            cpu,
        }
    }

    fn kept(&self, file: &Path) -> Option<transcribe_cpp::Model> {
        let loaded = self.loaded.lock();
        // Shared: the model's handle is reference-counted, its weights loaded once.
        loaded
            .as_ref()
            .filter(|(at, _)| at == file)
            .map(|(_, m)| m.clone())
    }

    fn model(&self, file: &Path) -> Result<transcribe_cpp::Model, String> {
        if let Some(m) = self.kept(file) {
            return Ok(m);
        }
        let _loading = self.loading.lock();
        // Loaded meanwhile by the call that held the lock.
        if let Some(m) = self.kept(file) {
            return Ok(m);
        }
        // Another model, or none: the one asked replaces it.
        *self.loaded.lock() = None;
        let options = transcribe_cpp::ModelOptions {
            backend: if self.cpu {
                transcribe_cpp::Backend::Cpu
            } else {
                transcribe_cpp::Backend::Auto
            },
            ..Default::default()
        };
        // The engine's words for a failure, said under the composer.
        let model = transcribe_cpp::Model::load_with(file, &options).map_err(|e| e.to_string())?;
        // Owned: the path names the model kept; its handle shared with the caller.
        *self.loaded.lock() = Some((file.to_path_buf(), model.clone()));
        Ok(model)
    }
}

/// The model's own name for language `lang` (the catalog's code): the same, then in any case,
/// then the same base language (`de` for `de-DE`, or the other way). None: the model is told no
/// language and finds it.
fn named<'a>(lang: &str, theirs: &'a [String]) -> Option<&'a str> {
    let base = |s: &str| -> String {
        // Owned: a short code, lowered for the comparison.
        s.split(['-', '_']).next().unwrap_or(s).to_ascii_lowercase()
    };
    theirs
        .iter()
        .find(|t| *t == lang)
        .or_else(|| theirs.iter().find(|t| t.eq_ignore_ascii_case(lang)))
        .or_else(|| theirs.iter().find(|t| base(t) == base(lang)))
        .map(String::as_str)
}

/// Where `pcm` is cut into pieces of at most `most` samples: each at the quietest frame of the
/// last second before its longest, so a word is not cut in two.
pub(crate) fn cuts(pcm: &[f32], most: usize) -> Vec<usize> {
    let seek = SEEK_MS * RATE as usize / 1000;
    // Owned: the ends of the pieces, a handful.
    let mut ends = Vec::new();
    let mut at = 0;
    while pcm.len() - at > most {
        let far = at + most;
        let near = far.saturating_sub(seek).max(at + FRAME);
        let energy = |f: usize| pcm[f..f + FRAME].iter().map(|s| s * s).sum::<f32>();
        let end = (near..far - FRAME)
            .step_by(FRAME / 2)
            .min_by(|a, b| energy(*a).total_cmp(&energy(*b)))
            .map_or(far, |f| f + FRAME / 2);
        ends.push(end);
        at = end;
    }
    ends.push(pcm.len());
    ends
}

impl Engine {
    /// The text of one piece; a piece the model finds too long, or whose text it cuts, is split
    /// in two (a short one keeps what was written).
    fn piece(
        session: &mut transcribe_cpp::Session,
        pcm: &[f32],
        options: &transcribe_cpp::RunOptions,
        texts: &mut Vec<String>,
    ) -> Result<(), transcribe_cpp::Error> {
        use transcribe_cpp::Error as E;
        let split = SPLIT_MS * RATE as usize / 1000;
        let text = match session.run(pcm, options) {
            Ok(t) => t.text,
            Err(E::InputTooLong(_) | E::OutputTruncated { .. }) if pcm.len() > split => {
                let half = cuts(pcm, pcm.len() / 2 + FRAME)[0];
                Self::piece(session, &pcm[..half], options, texts)?;
                return Self::piece(session, &pcm[half..], options, texts);
            }
            // A transcript cut short keeps what it has: the user sees it and goes on.
            Err(
                E::OutputTruncated {
                    partial: Some(partial),
                    ..
                }
                | E::OutputRepetition {
                    partial: Some(partial),
                    ..
                },
            ) => partial.text,
            Err(e) => return Err(e),
        };
        let text = text.trim();
        if !text.is_empty() {
            // Owned: each piece's text, trimmed, joined by the caller.
            texts.push(text.to_string());
        }
        Ok(())
    }
}

impl Ear for Engine {
    fn load(&self, file: &Path) -> Result<(), Fault> {
        self.model(file).map(|_| ()).map_err(Fault::Said)
    }

    fn hear(&self, file: &Path, pcm: &[f32], ask: &Ask<'_>) -> Result<String, Fault> {
        self.heard(file, pcm, ask).map_err(Fault::Said)
    }

    fn unload(&self, file: Option<&Path>) {
        let mut loaded = self.loaded.lock();
        if file.is_none_or(|f| loaded.as_ref().is_some_and(|(at, _)| at == f)) {
            *loaded = None;
        }
    }
}

impl Engine {
    /// What of `pcm` is speech, by the voice activity model at `file`; None: it could not tell.
    fn speech(&self, file: &Path, pcm: &[f32]) -> Option<Vec<f32>> {
        let mut vad = self.vad.lock();
        let model = vad.get_or_insert_with(|| {
            let options = transcribe_cpp::ModelOptions {
                backend: transcribe_cpp::Backend::Cpu,
                ..Default::default()
            };
            transcribe_cpp::Model::load_with(file, &options)
                .inspect_err(|e| tracing::warn!("dictation: the silences model: {e}"))
                .ok()
        });
        let model = model.as_ref()?;
        let frame = usize::try_from(model.vad_info().ok()?.frame_samples).ok()?;
        let scored = model
            .vad_session()
            .and_then(|mut s| s.run(pcm, &transcribe_cpp::VadOptions::default()))
            .inspect_err(|e| tracing::warn!("dictation: the silences were not found: {e}"))
            .ok()?;
        Some(super::silence::speech(pcm, &scored.probs, frame))
    }

    fn heard(&self, file: &Path, pcm: &[f32], ask: &Ask<'_>) -> Result<String, String> {
        // Owned: the speech without its silences, when they could be found.
        let kept = ask.silence.and_then(|f| self.speech(f, pcm));
        let pcm = kept.as_deref().unwrap_or(pcm);
        if pcm.is_empty() {
            // Owned: nothing was said.
            return Ok(String::new());
        }
        let model = self.model(file)?;
        let theirs = model
            .capabilities()
            .map(|c| c.languages)
            .unwrap_or_default();
        let mut options = transcribe_cpp::RunOptions {
            // Owned: the options are the engine's, for this call.
            language: ask.lang.and_then(|l| named(l, &theirs)).map(str::to_string),
            vocabulary: ask.hints.to_vec(),
            ..Default::default()
        };
        let mut session = model.session().map_err(|e| e.to_string())?;
        // What the model takes at once: a longer recording goes in pieces, one after the other.
        let most = if model.supports(transcribe_cpp::Feature::LongForm) {
            pcm.len()
        } else {
            let limit = session
                .limits()
                .map(|l| usize::try_from(l.effective_max_audio_ms).unwrap_or(0))
                .unwrap_or(0);
            let ms = if limit > 0 {
                PIECE_MS.min(limit / 2)
            } else {
                PIECE_MS
            };
            (ms * RATE as usize / 1000).max(RATE as usize)
        };
        let ends = cuts(pcm, most);
        // Owned: the pieces' texts, joined once.
        let mut texts = Vec::new();
        let mut from = 0;
        for end in ends {
            let piece = &pcm[from..end];
            if let Err(e) = Self::piece(&mut session, piece, &options, &mut texts) {
                use transcribe_cpp::Error as E;
                // The model refuses the language or the words it was given: once more without
                // them, so what was said is not lost.
                let asked = options.language.is_some() || !options.vocabulary.is_empty();
                if !asked || !matches!(e, E::Unsupported(_) | E::InvalidArgument(_)) {
                    return Err(e.to_string());
                }
                tracing::warn!("dictation: asked again without language or words: {e}");
                options.language = None;
                options.vocabulary.clear();
                Self::piece(&mut session, piece, &options, &mut texts)
                    .map_err(|e| e.to_string())?;
            }
            from = end;
        }
        Ok(texts.join(" "))
    }
}

/// The library's own lines (and ggml's) to the logs: warnings and errors in `a1pa.log`, the
/// rest in memory. Once per process, before a model loads.
fn native_logs() {
    use std::os::raw::{c_char, c_void};
    use transcribe_cpp::sys;

    unsafe extern "C" fn line(
        level: sys::transcribe_log_level,
        msg: *const c_char,
        _: *mut c_void,
    ) {
        if msg.is_null() {
            return;
        }
        // SAFETY: the library passes a NUL-terminated string, valid for this call.
        let text = unsafe { std::ffi::CStr::from_ptr(msg) }.to_string_lossy();
        let text = text.trim_end();
        use sys::transcribe_log_level as L;
        match level {
            L::TRANSCRIBE_LOG_LEVEL_ERROR => tracing::error!("dictation engine: {text}"),
            L::TRANSCRIBE_LOG_LEVEL_WARN => tracing::warn!("dictation engine: {text}"),
            _ => tracing::debug!("dictation engine: {text}"),
        }
    }
    // SAFETY: set once, before any model loads, as the library asks; `line` never unwinds (it
    // only logs) and keeps no pointer past its call.
    unsafe { sys::transcribe_log_set(Some(line), std::ptr::null_mut()) };
}

/// An ear that takes its time, for the scenarios' captures of what is being written.
pub struct Unhurried(pub Scripted, pub std::time::Duration);

impl Ear for Unhurried {
    fn load(&self, file: &Path) -> Result<(), Fault> {
        self.0.load(file)
    }

    fn hear(&self, file: &Path, pcm: &[f32], ask: &Ask<'_>) -> Result<String, Fault> {
        std::thread::sleep(self.1);
        self.0.hear(file, pcm, ask)
    }

    fn unload(&self, file: Option<&Path>) {
        self.0.unload(file);
    }
}

/// An ear that hears a set text, for the tests and the scenarios.
pub struct Scripted(pub String);

impl Ear for Scripted {
    fn load(&self, _: &Path) -> Result<(), Fault> {
        Ok(())
    }

    fn hear(&self, _: &Path, _: &[f32], _: &Ask<'_>) -> Result<String, Fault> {
        // Copied: each transcription gives the set text.
        Ok(self.0.clone())
    }

    fn unload(&self, _: Option<&Path>) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_language_is_told_by_the_models_own_name() {
        let theirs = ["en".to_string(), "de-DE".to_string(), "FR".to_string()];
        assert_eq!(named("en", &theirs), Some("en"));
        assert_eq!(named("de", &theirs), Some("de-DE"));
        assert_eq!(named("fr", &theirs), Some("FR"));
        assert_eq!(named("es", &theirs), None);
        assert_eq!(named("en", &[]), None);
    }

    #[test]
    fn a_long_recording_is_cut_at_its_quiet_moments() {
        let second = RATE as usize;
        // Loud everywhere but a quiet frame half a second before each longest end.
        let mut pcm = vec![0.5f32; 10 * second];
        let quiet = 3 * second + second / 2;
        pcm[quiet..quiet + FRAME].fill(0.0);
        let ends = cuts(&pcm, 4 * second);
        assert!(ends[0] > quiet && ends[0] <= quiet + FRAME, "{ends:?}");
        assert!(ends.windows(2).all(|w| w[1] - w[0] <= 4 * second));
        assert_eq!(*ends.last().unwrap(), pcm.len());
        assert_eq!(cuts(&pcm[..second], 4 * second), vec![second]);
    }
}
