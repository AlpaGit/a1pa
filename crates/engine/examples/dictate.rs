//! A real check of dictation, run by `tools/dictation-check.ps1`: fetches a speech model of the
//! catalog into this machine's model folder (the one the app uses, so it is there for the app
//! afterwards), then transcribes a recorded WAV file through the same worker process as the app
//! (this binary run with the worker's argument), and says how long each step took.
//!
//! `dictate <model id, or "smallest"> <file.wav> [language]`: "smallest" takes the smallest model
//! of the catalog that speaks the language (French when none is given).

use std::path::Path;
use std::time::Instant;

use alpaa_engine::config::Paths;
use alpaa_engine::dictation::run::{Ask, Ear};
use alpaa_engine::dictation::{catalog, mic, store, words, worker};

fn main() {
    // Run by itself as the dictation's worker.
    if std::env::args_os().nth(1).is_some_and(|a| a == worker::ARG) {
        std::process::exit(worker::main());
    }
    if let Err(e) = run() {
        eprintln!("{e}");
        std::process::exit(1);
    }
}

fn run() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [model, wav, rest @ ..] = args.as_slice() else {
        return Err("usage: dictate <model id, or \"smallest\"> <file.wav> [language]".into());
    };
    let lang = rest.first().map_or("fr", String::as_str);
    let m = if model == "smallest" {
        catalog::all()
            .iter()
            .filter(|m| m.speaks(lang))
            .min_by_key(|m| m.size)
            .ok_or_else(|| format!("no model of the catalog speaks {lang}"))?
    } else {
        catalog::get(model).ok_or_else(|| format!("no model {model} in the catalog"))?
    };
    let data = Paths::detect().data;
    println!("model: {} ({}, {} MB)", m.name, m.id, m.size / 1_000_000);
    if !store::here(&data, m) {
        fetch(&data, m)?;
    }
    let file = store::file(&data, m);
    println!("file: {}", file.display());

    let pcm = read_wav(Path::new(wav))?;
    println!(
        "sound: {:.1} s at 16 kHz, mono",
        pcm.len() as f64 / f64::from(mic::RATE)
    );
    let ear = worker::Worker::machine(&data);
    let at = Instant::now();
    ear.load(&file)
        .map_err(|e| format!("the model did not load: {e:?}"))?;
    println!(
        "loaded in {:.2} s (a worker process)",
        at.elapsed().as_secs_f64()
    );
    let at = Instant::now();
    let silence = catalog::silence();
    if !store::here(&data, silence) {
        fetch(&data, silence)?;
    }
    let silence = store::file(&data, silence);
    let ask = Ask {
        lang: m.speaks(lang).then_some(lang),
        hints: &[],
        silence: Some(&silence),
        ticket: 0,
    };
    let text = ear
        .hear(&file, &pcm, &ask)
        .map_err(|e| format!("the model did not write: {e:?}"))?;
    println!("written in {:.2} s", at.elapsed().as_secs_f64());
    println!("heard: {text}");
    println!(
        "as a1pa writes it: {}",
        words::without_hesitations(&text, Some(lang))
    );
    Ok(())
}

/// Fetches `m` from its pinned revision, checked as it comes, into the app's model folder.
fn fetch(data: &Path, m: &catalog::Model) -> Result<(), String> {
    println!("fetching {}", m.url());
    let rt = tokio::runtime::Runtime::new().map_err(|e| e.to_string())?;
    let mut last = 0;
    rt.block_on(store::fetch(
        data,
        m,
        &store::Web,
        |got| {
            let pct = got * 100 / m.size.max(1);
            if pct >= last + 10 {
                last = pct;
                println!("  {pct} %");
            }
        },
        || false,
    ))
    .map_err(|e| format!("the model was not fetched: {e:?}"))
}

/// The sound of a WAV file (integer samples of 8, 16, 24 or 32 bits, or 32-bit floats; any rate,
/// any channels), brought to 16 kHz mono as the microphone's is.
fn read_wav(path: &Path) -> Result<Vec<f32>, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    if bytes.len() < 12 || &bytes[..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return Err(format!("{} is not a WAV file", path.display()));
    }
    let (mut format, mut channels, mut rate, mut bits) = (0u16, 0u16, 0u32, 0u16);
    let mut at = 12;
    while at + 8 <= bytes.len() {
        let id = &bytes[at..at + 4];
        let len = u32::from_le_bytes([bytes[at + 4], bytes[at + 5], bytes[at + 6], bytes[at + 7]])
            as usize;
        let body = &bytes[at + 8..(at + 8 + len).min(bytes.len())];
        if id == b"fmt " && body.len() >= 16 {
            format = u16::from_le_bytes([body[0], body[1]]);
            channels = u16::from_le_bytes([body[2], body[3]]);
            rate = u32::from_le_bytes([body[4], body[5], body[6], body[7]]);
            bits = u16::from_le_bytes([body[14], body[15]]);
            // WAVE_FORMAT_EXTENSIBLE: the real format is the sub-format's first two bytes.
            if format == 0xFFFE && body.len() >= 26 {
                format = u16::from_le_bytes([body[24], body[25]]);
            }
        } else if id == b"data" {
            if channels == 0 || rate == 0 {
                return Err("a WAV file without its format before its sound".into());
            }
            let samples: Vec<f32> = match (format, bits) {
                (1, 8) => body
                    .iter()
                    .map(|b| (f32::from(*b) - 128.0) / 128.0)
                    .collect(),
                (1, 16) => body
                    .chunks_exact(2)
                    .map(|s| f32::from(i16::from_le_bytes([s[0], s[1]])) / 32_768.0)
                    .collect(),
                (1, 24) => body
                    .chunks_exact(3)
                    .map(|s| (i32::from_le_bytes([0, s[0], s[1], s[2]]) >> 8) as f32 / 8_388_608.0)
                    .collect(),
                (1, 32) => body
                    .chunks_exact(4)
                    .map(|s| i32::from_le_bytes([s[0], s[1], s[2], s[3]]) as f32 / 2_147_483_648.0)
                    .collect(),
                (3, 32) => body
                    .chunks_exact(4)
                    .map(|s| f32::from_le_bytes([s[0], s[1], s[2], s[3]]))
                    .collect(),
                _ => {
                    return Err(format!(
                        "a WAV format this check does not read (format {format}, {bits} bits)"
                    ));
                }
            };
            let mut r = mic::Resample::new(rate);
            r.push(samples, usize::from(channels));
            return Ok(r.out);
        }
        at += 8 + len + (len & 1);
    }
    Err(format!("{} has no sound", path.display()))
}
