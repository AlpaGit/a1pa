//! The microphone: the system's default input, read while the user dictates, made mono and brought
//! to the 16 kHz the speech models take as it comes (`Resample`). Behind `Mic`: the tests and the
//! scenarios give recorded sound instead, and never open the real microphone.

use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc;

use parking_lot::Mutex;

/// The rate every speech model takes.
pub const RATE: u32 = 16_000;

/// Where the sound comes from.
pub trait Mic: Send + Sync {
    /// Starts listening; Err: no microphone, or the system refused it (its words).
    fn open(&self) -> Result<Box<dyn Listening>, MicError>;
}

/// A microphone being listened to.
pub trait Listening: Send {
    /// How loud it was since the last time it was asked: the loudest root mean square of the
    /// sound that came meanwhile (1: full scale).
    fn level(&self) -> f32;
    /// Stops listening: what was heard, at 16 kHz, mono.
    fn stop(self: Box<Self>) -> Vec<f32>;
}

/// How tall a level meter's bar stands for `level` (a root mean square), from 0 to 1: from a
/// whisper (-50 dB) to a raised voice (-10 dB). The same in every front end.
pub fn bar(level: f32) -> f32 {
    let db = 20.0 * level.max(1e-6).log10();
    ((db + 50.0) / 40.0).clamp(0.0, 1.0)
}

/// The root mean square of `pcm` (0 for none).
pub fn loudness(pcm: &[f32]) -> f32 {
    if pcm.is_empty() {
        return 0.0;
    }
    (pcm.iter().map(|s| s * s).sum::<f32>() / pcm.len() as f32).sqrt()
}

#[derive(Debug, PartialEq)]
pub enum MicError {
    /// The system has no input device.
    None,
    /// The device would not open (in the system's words).
    Refused(String),
}

/// A second-order low-pass section (a biquad), in direct form I.
#[derive(Clone, Copy, Default)]
struct Biquad {
    b: [f64; 3],
    a: [f64; 2],
    x: [f64; 2],
    y: [f64; 2],
}

impl Biquad {
    /// A low-pass at `cut` Hz for sound at `rate` Hz, of quality `q` (the bilinear transform).
    fn low_pass(rate: f64, cut: f64, q: f64) -> Biquad {
        let w = std::f64::consts::TAU * cut / rate;
        let alpha = w.sin() / (2.0 * q);
        let cos = w.cos();
        let a0 = 1.0 + alpha;
        let b1 = (1.0 - cos) / a0;
        Biquad {
            b: [b1 / 2.0, b1, b1 / 2.0],
            a: [-2.0 * cos / a0, (1.0 - alpha) / a0],
            ..Biquad::default()
        }
    }

    fn run(&mut self, x: f64) -> f64 {
        let y = self.b[0] * x + self.b[1] * self.x[0] + self.b[2] * self.x[1]
            - self.a[0] * self.y[0]
            - self.a[1] * self.y[1];
        self.x = [x, self.x[0]];
        self.y = [y, self.y[0]];
        y
    }
}

/// Sound brought to 16 kHz mono as it comes, channels mixed. Brought down, it first passes a
/// fourth-order low-pass under 8 kHz (two Butterworth sections), then each output sample is the
/// mean of the input it covers, fractions of a sample counted (44.1 kHz comes evenly). Brought up
/// (a headset's 8 kHz), each output sample lies on the line between its two input samples.
pub struct Resample {
    /// Input samples per output sample.
    step: f64,
    filter: Option<[Biquad; 2]>,
    /// Down: what is left of the current output sample's span, in input samples, and its sum.
    /// Up: where the next output sample lies after `last`, in input samples.
    edge: f64,
    sum: f64,
    last: Option<f64>,
    /// The channels of the frame being mixed.
    frame: (f64, usize),
    pub out: Vec<f32>,
}

impl Resample {
    pub fn new(rate: u32) -> Resample {
        let rate = f64::from(rate.max(1));
        let step = rate / f64::from(RATE);
        // Butterworth's two qualities for a fourth order, cut at 7.2 kHz.
        let filter = (step > 1.0).then(|| {
            [
                Biquad::low_pass(rate, 7_200.0, 0.541_196),
                Biquad::low_pass(rate, 7_200.0, 1.306_563),
            ]
        });
        Resample {
            step,
            filter,
            edge: if step > 1.0 { step } else { 0.0 },
            sum: 0.0,
            last: None,
            frame: (0.0, 0),
            out: Vec::new(),
        }
    }

    /// Takes interleaved samples of `channels` channels.
    pub fn push(&mut self, samples: impl IntoIterator<Item = f32>, channels: usize) {
        let channels = channels.max(1);
        for s in samples {
            self.frame.0 += f64::from(s);
            self.frame.1 += 1;
            if self.frame.1 == channels {
                let mono = self.frame.0 / channels as f64;
                self.frame = (0.0, 0);
                self.one(mono);
            }
        }
    }

    fn one(&mut self, x: f64) {
        if (self.step - 1.0).abs() < f64::EPSILON {
            self.out.push(x as f32);
        } else if let Some([a, b]) = self.filter.as_mut() {
            let x = b.run(a.run(x));
            let mut rest = 1.0;
            while rest >= self.edge {
                self.sum += x * self.edge;
                rest -= self.edge;
                self.out.push((self.sum / self.step) as f32);
                self.sum = 0.0;
                self.edge = self.step;
            }
            self.sum += x * rest;
            self.edge -= rest;
        } else {
            let last = self.last.unwrap_or(x);
            while self.edge < 1.0 {
                self.out.push((last + (x - last) * self.edge) as f32);
                self.edge += self.step;
            }
            self.edge -= 1.0;
            self.last = Some(x);
        }
    }
}

/// The system's default input device, through cpal.
pub struct SystemMic;

impl Mic for SystemMic {
    fn open(&self) -> Result<Box<dyn Listening>, MicError> {
        // The stream lives on a thread of its own (cpal's stream is not Send everywhere): it
        // says whether it opened, then waits for the stop.
        let (opened_tx, opened_rx) = mpsc::channel();
        let (stop_tx, stop_rx) = mpsc::channel::<()>();
        // Shared with the device's callback, which writes into it on the audio thread.
        let heard = Arc::new(Mutex::new(None::<Resample>));
        let into = Arc::clone(&heard);
        // Shared with the callback too: the loudest sound since the last reading, as a float's
        // bits (a positive float's bits order as the float does).
        let level = Arc::new(AtomicU32::new(0));
        let loud = Arc::clone(&level);
        let thread = std::thread::Builder::new()
            // Owned: the thread's name, once per dictation.
            .name("a1pa-mic".into())
            .spawn(move || {
                let stream = match open_stream(&into, &loud) {
                    Ok(s) => s,
                    Err(e) => {
                        let _ = opened_tx.send(Err(e));
                        return;
                    }
                };
                let _ = opened_tx.send(Ok(()));
                // Until the stop, or its sender gone: the stream closes when dropped.
                let _ = stop_rx.recv();
                drop(stream);
            })
            .map_err(|e| MicError::Refused(e.to_string()))?;
        match opened_rx.recv() {
            Ok(Ok(())) => Ok(Box::new(SystemListening {
                stop: stop_tx,
                thread: Some(thread),
                heard,
                level,
            })),
            Ok(Err(e)) => Err(e),
            // The thread ended without a word: it panicked opening the device.
            Err(_) => Err(MicError::None),
        }
    }
}

struct SystemListening {
    stop: mpsc::Sender<()>,
    thread: Option<std::thread::JoinHandle<()>>,
    heard: Arc<Mutex<Option<Resample>>>,
    level: Arc<AtomicU32>,
}

impl Listening for SystemListening {
    fn level(&self) -> f32 {
        f32::from_bits(self.level.swap(0, Ordering::Relaxed))
    }

    fn stop(mut self: Box<Self>) -> Vec<f32> {
        let _ = self.stop.send(());
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
        self.heard.lock().take().map(|d| d.out).unwrap_or_default()
    }
}

/// An input stream of samples of type `T`, each made a float as it comes (nothing allocated on
/// the audio thread).
fn stream_of<T>(
    device: &cpal::Device,
    config: cpal::StreamConfig,
    into: &Arc<Mutex<Option<Resample>>>,
    level: &Arc<AtomicU32>,
) -> Result<cpal::Stream, cpal::Error>
where
    T: cpal::SizedSample,
    f32: cpal::FromSample<T>,
{
    use cpal::traits::DeviceTrait;
    let channels = usize::from(config.channels);
    // Shared with the callback, on the audio thread.
    let sink = Arc::clone(into);
    // Shared with the callback, which says how loud each piece of sound was.
    let level = Arc::clone(level);
    // A device unplugged while listening: what was heard until then is written.
    let failed = |e: cpal::Error| tracing::warn!("microphone: {e}");
    device.build_input_stream(
        config,
        move |data: &[T], _: &_| {
            let mut squares = 0.0f32;
            if let Some(d) = sink.lock().as_mut() {
                let samples = data.iter().map(|s| {
                    let v = s.to_sample::<f32>();
                    squares += v * v;
                    v
                });
                d.push(samples, channels);
            }
            if !data.is_empty() {
                let loud = (squares / data.len() as f32).sqrt();
                level.fetch_max(loud.to_bits(), Ordering::Relaxed);
            }
        },
        failed,
        None,
    )
}

fn open_stream(
    into: &Arc<Mutex<Option<Resample>>>,
    level: &Arc<AtomicU32>,
) -> Result<cpal::Stream, MicError> {
    use cpal::SampleFormat as F;
    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
    let host = cpal::default_host();
    let device = host.default_input_device().ok_or(MicError::None)?;
    let config = device
        .default_input_config()
        .map_err(|e| MicError::Refused(e.to_string()))?;
    *into.lock() = Some(Resample::new(config.sample_rate()));
    let format = config.sample_format();
    let config = config.config();
    let stream = match format {
        F::F32 => stream_of::<f32>(&device, config, into, level),
        F::F64 => stream_of::<f64>(&device, config, into, level),
        F::I8 => stream_of::<i8>(&device, config, into, level),
        F::I16 => stream_of::<i16>(&device, config, into, level),
        F::I24 => stream_of::<cpal::I24>(&device, config, into, level),
        F::I32 => stream_of::<i32>(&device, config, into, level),
        F::U8 => stream_of::<u8>(&device, config, into, level),
        F::U16 => stream_of::<u16>(&device, config, into, level),
        F::U32 => stream_of::<u32>(&device, config, into, level),
        // The format named, in the system's words for it.
        other => return Err(MicError::Refused(format!("{other:?}"))),
    }
    .map_err(|e| MicError::Refused(e.to_string()))?;
    stream
        .play()
        .map_err(|e| MicError::Refused(e.to_string()))?;
    Ok(stream)
}

/// Recorded sound in place of the microphone (tests, scenarios): opening it gives that sound.
pub struct Recorded(pub Vec<f32>);

impl Mic for Recorded {
    fn open(&self) -> Result<Box<dyn Listening>, MicError> {
        // Copied: each listening gives the whole recording.
        Ok(Box::new(Played(self.0.clone(), std::time::Instant::now())))
    }
}

/// A recording played as if it were heard now, from when it was opened (looped).
struct Played(Vec<f32>, std::time::Instant);

impl Listening for Played {
    /// How loud the twentieth of a second played now is.
    fn level(&self) -> f32 {
        let window = RATE as usize / 20;
        if self.0.len() <= window {
            return loudness(&self.0);
        }
        let played = (self.1.elapsed().as_secs_f64() * f64::from(RATE)) as usize;
        let at = played % (self.0.len() - window);
        loudness(&self.0[at..at + window])
    }

    fn stop(self: Box<Self>) -> Vec<f32> {
        self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(rate: u32, hz: f32, secs: f32) -> impl Iterator<Item = f32> {
        let n = (rate as f32 * secs) as usize;
        (0..n).map(move |i| (std::f32::consts::TAU * hz * i as f32 / rate as f32).sin())
    }

    fn loudness(s: &[f32]) -> f32 {
        // The settled part: past the filter's first milliseconds.
        let s = &s[s.len() / 4..];
        (s.iter().map(|x| x * x).sum::<f32>() / s.len() as f32).sqrt()
    }

    #[test]
    fn sound_comes_to_16_khz_mono_from_any_rate() {
        // Stereo 48 kHz, the two channels opposite: mixed, it is silence.
        let mut d = Resample::new(48_000);
        let stereo: Vec<f32> = tone(48_000, 440.0, 1.0).flat_map(|v| [v, -v]).collect();
        d.push(stereo[..30_001].iter().copied(), 2);
        d.push(stereo[30_001..].iter().copied(), 2);
        assert_eq!(d.out.len(), 16_000);
        assert!(d.out.iter().all(|s| s.abs() < 1e-6));
        // Speech passes, at 44.1 kHz and at a headset's 8 kHz, as many samples as a second has.
        for rate in [44_100, 8_000, 16_000] {
            let mut d = Resample::new(rate);
            d.push(tone(rate, 440.0, 1.0), 1);
            assert!((d.out.len() as i64 - 16_000).abs() <= 1, "{rate}");
            let kept = loudness(&d.out) / std::f32::consts::FRAC_1_SQRT_2;
            assert!((kept - 1.0).abs() < 0.05, "{rate}: {kept}");
        }
        // What would fold onto speech at 16 kHz is gone: 12 kHz at 48 kHz.
        let mut d = Resample::new(48_000);
        d.push(tone(48_000, 12_000.0, 1.0), 1);
        assert!(loudness(&d.out) < 0.03, "{}", loudness(&d.out));
    }
}
