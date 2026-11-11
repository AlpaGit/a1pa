//! Where a dictation's sound, text and models' files come from: the machine's, or recorded ones
//! in the tests and the scenarios.

use std::sync::Arc;

use super::{mic, run, store, worker};

/// Where the sound, the text and the models' files come from: the machine's, or recorded ones in
/// the tests and the scenarios.
pub struct Seams {
    pub mic: Box<dyn mic::Mic>,
    pub ear: Arc<dyn run::Ear>,
    pub source: Arc<dyn store::Source>,
    /// A scenario's: the model the settings chose counts as here, with no file.
    pub chosen_here: bool,
}

impl Seams {
    /// The machine's microphone, the transcription engine in a process of its own (its
    /// warnings in `data`), the network.
    pub fn machine(data: &std::path::Path) -> Seams {
        // Boxed and shared: one of each for the front end's dictation, its tasks sharing the
        // engine and the network's reader.
        Seams {
            mic: Box::new(mic::SystemMic),
            ear: Arc::new(worker::Worker::machine(data)),
            source: Arc::new(store::Web),
            chosen_here: false,
        }
    }

    /// A scenario's (captures, demos): a second of sound, a set sentence heard in the
    /// interface's language, a download that shows its progress and never ends, the chosen model
    /// here without its file. Never the machine's microphone, the network, nor a model's weight.
    pub fn scenario() -> Seams {
        let said = match crate::lang::current() {
            crate::lang::Lang::Fr => "Bonjour, je dicte ce message au lieu de le taper.",
            crate::lang::Lang::En => "Hello, I am dictating this message instead of typing it.",
        };
        Seams {
            // Allocated: one second of a tone that swells and fades as syllables do, once per
            // front end.
            mic: Box::new(mic::Recorded(
                (0..mic::RATE)
                    .map(|i| {
                        let syllables = (i as f32 * std::f32::consts::TAU * 3.0 / 16_000.0).sin();
                        (i as f32 * 0.05).sin() * 0.2 * syllables.abs()
                    })
                    .collect(),
            )),
            // Owned: the set sentence, once per front end; written in a second, so that a
            // capture shows it being written.
            ear: Arc::new(run::Unhurried(
                run::Scripted(said.to_string()),
                std::time::Duration::from_secs(1),
            )),
            source: Arc::new(store::Slow),
            chosen_here: true,
        }
    }
}
