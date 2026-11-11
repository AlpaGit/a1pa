//! The transcription in a process of its own: a1pa's own binary run with `ARG`, which holds the
//! speech model and answers on its pipes. An engine that aborts or runs out of memory takes only
//! that process down: the dictation says so, and the next one starts it again. It dies with the
//! app (the guard the CLIs are under, and its input closing), and letting the model go ends it,
//! so its memory is the system's again for sure.
//!
//! On the pipes, each message is a tag byte and a length (u32, little-endian), then its bytes.
//! A worker on a machine with a graphics backend (Metal) that fails to load a model, or stops
//! while it loads, is replaced by one on the processor alone, for the rest of the app's run.

use std::io::{self, BufWriter, Read, Write};
use std::path::{Path, PathBuf};

use super::run::{Ask, Ear, Fault};

mod client;
pub use client::{Patience, Proc, Start, Worker};

/// The first argument that makes a1pa's binary the dictation's worker.
pub const ARG: &str = "--a1pa-dictation";
/// The worker runs on the processor alone.
const CPU: &str = "--cpu";

/// Requests.
const LOAD: u8 = b'L';
const HEAR: u8 = b'H';
/// Answers.
const DONE: u8 = b'D';
const TEXT: u8 = b'T';
const FAILED: u8 = b'F';

/// The longest message read: an hour of sound at 16 kHz is 230 MB; past this, the other side is
/// not speaking our language.
const MOST: u32 = 512 * 1024 * 1024;

/// Runs the worker: the app's requests on stdin, the answers on stdout, until the app closes
/// stdin. Its warnings go to the data folder's log, named after `ARG`.
pub fn main() -> i32 {
    let mut cpu = false;
    let mut data = None;
    for a in std::env::args_os().skip(2) {
        if a == CPU {
            cpu = true;
        } else {
            // Owned: the data folder, for the logs.
            data = Some(PathBuf::from(a));
        }
    }
    if let Some(data) = &data {
        crate::logs::install(data, false);
    }
    let ear = super::run::Engine::new(cpu);
    let stdin = io::stdin();
    let stdout = io::stdout();
    match serve(&ear, stdin.lock(), BufWriter::new(stdout.lock())) {
        Ok(()) => 0,
        Err(e) => {
            tracing::warn!("dictation: the worker stopped: {e}");
            1
        }
    }
}

/// Answers each request read from `from` on `to`, until `from` ends (the app is gone).
pub(crate) fn serve(ear: &dyn Ear, mut from: impl Read, mut to: impl Write) -> io::Result<()> {
    while let Some((tag, body)) = read(&mut from)? {
        let answer = match tag {
            LOAD => ear.load(&path(&body)).map(|()| String::new()),
            HEAR => {
                let h = Hear::decode(&body)?;
                let ask = Ask {
                    lang: h.lang.as_deref(),
                    hints: &h.hints,
                    silence: h.silence.as_deref(),
                    // Abandoned by its client, which ends this process: no ticket here.
                    ticket: 0,
                };
                ear.hear(&h.file, &h.pcm, &ask)
            }
            _ => return Err(io::Error::other("an unknown request")),
        };
        match answer {
            Ok(text) if tag == HEAR => write(&mut to, TEXT, text.as_bytes())?,
            Ok(_) => write(&mut to, DONE, &[])?,
            Err(Fault::Said(why)) => write(&mut to, FAILED, why.as_bytes())?,
            // Only a client sees a worker stop, or fail to start.
            Err(Fault::Stopped | Fault::Unstarted(_)) => write(&mut to, FAILED, &[])?,
        }
        to.flush()?;
    }
    Ok(())
}

/// One message: None when the pipe ends before it.
fn read(from: &mut impl Read) -> io::Result<Option<(u8, Vec<u8>)>> {
    let mut head = [0u8; 5];
    match from.read_exact(&mut head) {
        Ok(()) => {}
        Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => return Ok(None),
        Err(e) => return Err(e),
    }
    let len = u32::from_le_bytes([head[1], head[2], head[3], head[4]]);
    if len > MOST {
        return Err(io::Error::other("a message too long"));
    }
    // Owned: the message's bytes, read whole before they are decoded.
    let mut body = vec![0u8; len as usize];
    from.read_exact(&mut body)?;
    Ok(Some((head[0], body)))
}

fn write(to: &mut impl Write, tag: u8, body: &[u8]) -> io::Result<()> {
    let len = u32::try_from(body.len()).map_err(|_| io::Error::other("a message too long"))?;
    to.write_all(&[tag])?;
    to.write_all(&len.to_le_bytes())?;
    to.write_all(body)
}

/// A path's bytes on the pipe: as they are on Unix, as UTF-8 on Windows (the engine takes no
/// other path there).
fn path_bytes(p: &Path) -> Vec<u8> {
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        // Owned: the request's bytes.
        p.as_os_str().as_bytes().to_vec()
    }
    #[cfg(not(unix))]
    {
        // Owned: the request's bytes.
        p.to_string_lossy().as_bytes().to_vec()
    }
}

fn path(bytes: &[u8]) -> PathBuf {
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        // Owned: the path outlives the request's bytes.
        PathBuf::from(std::ffi::OsStr::from_bytes(bytes))
    }
    #[cfg(not(unix))]
    {
        // Owned: the path outlives the request's bytes.
        PathBuf::from(String::from_utf8_lossy(bytes).into_owned())
    }
}

/// A transcription asked of the worker.
struct Hear {
    file: PathBuf,
    silence: Option<PathBuf>,
    lang: Option<String>,
    hints: Vec<String>,
    pcm: Vec<f32>,
}

impl Hear {
    fn encode(file: &Path, pcm: &[f32], ask: &Ask<'_>) -> Vec<u8> {
        let file = path_bytes(file);
        // Owned: the path's bytes (none: no silences model).
        let silence = ask.silence.map(path_bytes).unwrap_or_default();
        let lang = ask.lang.unwrap_or("").as_bytes();
        // Owned: the request, sized once.
        let mut b = Vec::with_capacity(
            20 + file.len()
                + silence.len()
                + lang.len()
                + ask.hints.iter().map(|h| 4 + h.len()).sum::<usize>()
                + pcm.len() * 4,
        );
        let mut put = |bytes: &[u8]| {
            b.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
            b.extend_from_slice(bytes);
        };
        put(&file);
        put(&silence);
        put(lang);
        b.extend_from_slice(&(ask.hints.len() as u32).to_le_bytes());
        for h in ask.hints {
            b.extend_from_slice(&(h.len() as u32).to_le_bytes());
            b.extend_from_slice(h.as_bytes());
        }
        b.extend_from_slice(&(pcm.len() as u32).to_le_bytes());
        for s in pcm {
            b.extend_from_slice(&s.to_le_bytes());
        }
        b
    }

    fn decode(mut b: &[u8]) -> io::Result<Hear> {
        fn bad() -> io::Error {
            io::Error::other("a malformed request")
        }
        fn count(b: &mut &[u8]) -> io::Result<usize> {
            let (n, rest) = b.split_first_chunk::<4>().ok_or_else(bad)?;
            *b = rest;
            Ok(u32::from_le_bytes(*n) as usize)
        }
        fn bytes<'a>(b: &mut &'a [u8]) -> io::Result<&'a [u8]> {
            let n = count(b)?;
            let (got, rest) = b.split_at_checked(n).ok_or_else(bad)?;
            *b = rest;
            Ok(got)
        }
        let file = path(bytes(&mut b)?);
        let silence = bytes(&mut b)?;
        let silence = (!silence.is_empty()).then(|| path(silence));
        let lang = String::from_utf8_lossy(bytes(&mut b)?);
        // Owned: the language outlives the request's bytes.
        let lang = (!lang.is_empty()).then(|| lang.into_owned());
        let n = count(&mut b)?;
        // Owned: the hints, a hundred at most.
        let mut hints = Vec::with_capacity(n.min(100));
        for _ in 0..n {
            // Owned: each hint outlives the request's bytes.
            hints.push(String::from_utf8_lossy(bytes(&mut b)?).into_owned());
        }
        let n = count(&mut b)?;
        if b.len() != n * 4 {
            return Err(bad());
        }
        // Owned: the sound, given to the engine whole.
        let pcm = b
            .chunks_exact(4)
            .map(|s| f32::from_le_bytes([s[0], s[1], s[2], s[3]]))
            .collect();
        Ok(Hear {
            file,
            silence,
            lang,
            hints,
            pcm,
        })
    }
}

#[cfg(test)]
mod tests;
