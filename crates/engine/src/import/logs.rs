//! Sessions' logs (Claude Code's, Codex's): JSON lines, only ever appended to. A log is read from
//! where the last import stopped, a whole line at a time (a line still being written waits for
//! the next import), and handed over in steps that are each logged at once.

use std::fs::File;
use std::io::{self, BufRead, BufReader, Read, Seek, SeekFrom};
use std::path::Path;

use super::Problem;
use super::map::{About, Msg};

/// What one step holds at most: the text of the messages, and the messages.
const STEP_BYTES: usize = 4 << 20;
const STEP_MSGS: usize = 4096;
/// A last line without its newline is still being written, unless the log has not changed for
/// this long (its app was cut short): then it is read as it is.
const STILL: std::time::Duration = std::time::Duration::from_secs(600);
/// A line buffer grown past this (one huge line) is given back.
const KEEP: usize = 16 << 20;

/// Whether a last line without its newline is done being written: it is whole JSON, or its log
/// has not changed for a while.
fn last_line_done(path: &Path, line: &[u8]) -> bool {
    if zst(path) || serde_json::from_slice::<serde::de::IgnoredAny>(line).is_ok() {
        return true;
    }
    std::fs::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.elapsed().ok())
        .is_some_and(|age| age >= STILL)
}

/// What takes each step of a log: its messages, the byte after its last line, what is known of
/// the conversation so far; answers whether to go on.
pub(crate) type Step<'a> = dyn FnMut(Vec<Msg>, u64, &About) -> Result<bool, Problem> + 'a;

/// What turns a log's lines into messages.
pub(crate) trait LineMap {
    /// The messages of one line (none for a line of another shape: a log is another app's file,
    /// and one odd line never fails the rest).
    fn line(&mut self, line: &[u8], out: &mut Vec<Msg>);

    fn about(&self) -> &About;
}

/// Whether a log is compressed (Codex's archived sessions).
pub(crate) fn zst(path: &Path) -> bool {
    path.extension().is_some_and(|e| e == "zst")
}

/// The log's text from byte `from` (decompressed, for a `.zst` one). The file is only read, and
/// opened so that its app keeps writing to it.
fn open(path: &Path, from: u64) -> io::Result<Box<dyn BufRead>> {
    let mut file = File::open(path)?;
    if zst(path) {
        let mut text = zstd::stream::read::Decoder::new(file)?;
        io::copy(&mut (&mut text).take(from), &mut io::sink())?;
        Ok(Box::new(BufReader::with_capacity(1 << 20, text)))
    } else {
        file.seek(SeekFrom::Start(from))?;
        Ok(Box::new(BufReader::with_capacity(1 << 20, file)))
    }
}

/// The bytes of a log's text: its length, or its decompressed length for a `.zst` one (its frame
/// header says it; else it is decompressed to be measured).
pub(crate) fn text_len(path: &Path) -> io::Result<u64> {
    if !zst(path) {
        return Ok(std::fs::metadata(path)?.len());
    }
    let mut head = [0u8; 18];
    let n = File::open(path)?.read(&mut head)?;
    if let Ok(Some(len)) = zstd::zstd_safe::get_frame_content_size(&head[..n]) {
        return Ok(len);
    }
    let mut text = zstd::stream::read::Decoder::new(File::open(path)?)?;
    io::copy(&mut text, &mut io::sink())
}

/// Reads a log from byte `from`. Each step's messages, with the byte after its last line and
/// what is known of the conversation so far, go to `step`, which answers whether to go on (a
/// stop, or the conversation is not the user's). Answers where reading stopped.
pub(crate) fn read(
    path: &Path,
    from: u64,
    map: &mut dyn LineMap,
    stopped: &dyn Fn() -> bool,
    step: &mut Step<'_>,
) -> Result<u64, Problem> {
    let unreadable = |e: io::Error| Problem::Unreadable(format!("{}: {e}", path.display()));
    let mut text = open(path, from).map_err(unreadable)?;
    let mut at = from;
    let mut line = Vec::with_capacity(1 << 16);
    let mut out = Vec::new();
    let mut bytes = 0;
    let mut lines = 0u32;
    loop {
        if line.capacity() > KEEP {
            line = Vec::with_capacity(1 << 16);
        }
        line.clear();
        let n = text.read_until(b'\n', &mut line).map_err(unreadable)?;
        // The end, or a last line still being written: it comes with the next import.
        if n == 0 || (line.last() != Some(&b'\n') && !last_line_done(path, &line)) {
            break;
        }
        at += n as u64;
        let before = out.len();
        map.line(&line, &mut out);
        // Not the user's conversation (another agent's session): nothing more to read.
        if map.about().foreign {
            return Ok(at);
        }
        bytes += out[before..].iter().map(|m| m.text.len()).sum::<usize>();
        lines = lines.wrapping_add(1);
        // A stop is heard within a few thousand lines, what was read so far logged.
        let stop = lines.is_multiple_of(4096) && stopped();
        if stop || bytes >= STEP_BYTES || out.len() >= STEP_MSGS {
            bytes = 0;
            if !step(std::mem::take(&mut out), at, map.about())? || stop || stopped() {
                return Ok(at);
            }
        }
    }
    step(out, at, map.about())?;
    Ok(at)
}
