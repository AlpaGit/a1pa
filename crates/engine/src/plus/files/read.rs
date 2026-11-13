//! The file picked under an `@`, read as it joins a message: its text within `MOST_BYTES`, or
//! its lines, under its name; an image or a file that is not text joins whole.

use std::io::{BufRead, Read};
use std::path::{Component, Path, PathBuf};

use super::{MOST_BYTES, labels};
use crate::clip::Clip;
/// The file at `path` (as `found` shows it) of `folders`, as it joins a message: its text, or its
/// lines, under its name (`src/main.rs`, `src/main.rs:7`, `src/main.rs:20-45`, the lines it
/// really has); an image or a file that is not text joins whole (`Clip::Files`). None when it is
/// not there, or has none of the lines. Reads no more of the disk than it joins: off the UI's
/// thread.
pub async fn clip(folders: Vec<PathBuf>, path: String, lines: Option<(u32, u32)>) -> Option<Clip> {
    // Lines from 1, the first before the last (written the other way round, the same lines),
    // whatever a client sent.
    let lines = lines
        .map(|(a, b)| (a.min(b).max(1), a.max(b)))
        .filter(|&(_, b)| b >= 1);
    let read = tokio::task::spawn_blocking(move || {
        let at = locate(&folders, &path)?;
        let mut file = std::fs::File::open(&at).ok()?;
        // Its head, to tell text from the rest.
        let mut head = Vec::with_capacity(crate::files::SNIFF);
        (&mut file)
            .take(crate::files::SNIFF as u64)
            .read_to_end(&mut head)
            .ok()?;
        if !matches!(crate::files::sort(&head), crate::files::Sort::Text) {
            // Allocated: a list of one, as a paste's files.
            return Some(Clip::Files(vec![at]));
        }
        let (name, text) = match lines {
            None => {
                // One byte past the most: a longer file says it is cut.
                let mut bytes = head;
                let left = (MOST_BYTES + 1).saturating_sub(bytes.len()) as u64;
                file.take(left).read_to_end(&mut bytes).ok()?;
                (path, cut(bytes))
            }
            Some((a, b)) => {
                let (last, mut text, more) =
                    lines_of(std::io::BufReader::new(head.chain(file)), a, b)?;
                if more {
                    text.push_str(CUT);
                }
                // Allocated: the name the file joins under, once a pick.
                let name = match last == a {
                    true => format!("{path}:{a}"),
                    false => format!("{path}:{a}-{last}"),
                };
                return Some(Clip::Excerpt { name, text });
            }
        };
        Some(Clip::Excerpt { name, text })
    });
    match read.await {
        Ok(clip) => clip,
        Err(e) => {
            tracing::warn!("a file picked under an `@` was not read: {e}");
            None
        }
    }
}

/// What a text cut at `MOST_BYTES` ends with.
const CUT: &str = "\n[... cut: the file goes on]";

/// Lines `a` to `b` (from 1) of `read`, as far as the file goes, whole lines within `MOST_BYTES`
/// (the first one cut there when it alone is longer): the last line taken, the text, and
/// whether lines of the range were left. Never reads a line before `a` into memory, nor more
/// than the most of one in it. None: the file has none of them.
pub(super) fn lines_of(mut read: impl BufRead, a: u32, b: u32) -> Option<(u32, String, bool)> {
    for _ in 1..a {
        if read.skip_until(b'\n').ok()? == 0 {
            return None;
        }
    }
    // One buffer for every line read, and the text joined.
    let mut line = Vec::new();
    let mut text = Vec::new();
    let mut last = None;
    let mut more = false;
    for n in a..=b {
        line.clear();
        // The room left, the line's end before it counted.
        let room = MOST_BYTES.saturating_sub(text.len() + usize::from(last.is_some()));
        let got = (&mut read)
            .take(room as u64 + 1)
            .read_until(b'\n', &mut line)
            .ok()?;
        if got == 0 {
            break;
        }
        let whole = line.ends_with(b"\n") || got <= room;
        if !whole {
            // Longer than the room left: the first line is cut there, any other waits.
            more = true;
            if last.is_some() {
                break;
            }
            line.truncate(char_end(&line, room));
        }
        if last.is_some() {
            text.push(b'\n');
        }
        let end = line.strip_suffix(b"\n").unwrap_or(&line);
        text.extend_from_slice(end.strip_suffix(b"\r").unwrap_or(end));
        last = Some(n);
        if !whole {
            break;
        }
    }
    Some((last?, text_of(text), more))
}

/// Bytes as text, copied only when some are not UTF-8 (then each such run as one mark).
fn text_of(bytes: Vec<u8>) -> String {
    String::from_utf8(bytes).unwrap_or_else(|e| String::from_utf8_lossy(e.as_bytes()).into_owned())
}

/// Where `bytes` may end at `at` at most without cutting a character in two: back over the
/// bytes that carry on one (three at most).
fn char_end(bytes: &[u8], at: usize) -> usize {
    let mut end = at.min(bytes.len());
    while end > 0 && end < bytes.len() && bytes[end] & 0xC0 == 0x80 && at - end < 3 {
        end -= 1;
    }
    end
}

/// Where the file `path` (as `found` shows it) lies among `folders`: under its folder's label
/// when there are several, never out of them.
pub(super) fn locate(folders: &[PathBuf], path: &str) -> Option<PathBuf> {
    let (folder, rel) = match folders {
        [one] => (one, path),
        _ => {
            let labels = labels(folders);
            labels.iter().zip(folders).find_map(|(label, folder)| {
                let rel = path.strip_prefix(label.as_str())?.strip_prefix('/')?;
                Some((folder, rel))
            })?
        }
    };
    // Only names below the folder: no root, no drive, no `..`, no `.`.
    let inside = !rel.is_empty()
        && Path::new(rel)
            .components()
            .all(|c| matches!(c, Component::Normal(_)));
    // Owned: where the file is, read off this thread.
    let at = folder.join(rel);
    (inside && at.is_file()).then_some(at)
}

/// A file's bytes as the text kept of them, within `MOST_BYTES` read (one more says it goes
/// on): cut where a line ends, or at the most when that line's end would leave out more than
/// half of it (a short line before a long one, a minified file), and said so.
pub(super) fn cut(mut bytes: Vec<u8>) -> String {
    if bytes.len() <= MOST_BYTES {
        return text_of(bytes);
    }
    let most = char_end(&bytes, MOST_BYTES);
    let end = match bytes[..most].iter().rposition(|b| *b == b'\n') {
        Some(line) if line >= MOST_BYTES / 2 => line,
        _ => most,
    };
    bytes.truncate(end);
    // A line ended the Windows way keeps no half of its end before the note.
    if bytes.last() == Some(&b'\r') {
        bytes.pop();
    }
    let mut text = text_of(bytes);
    text.push_str(CUT);
    text
}
