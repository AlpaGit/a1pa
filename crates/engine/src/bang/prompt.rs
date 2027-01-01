//! The `work` message a command's end is logged as, in English as every prompt: where it ran,
//! how it ended, the command and its output, each in a fenced block (a fence longer than any run
//! of backticks inside, so nothing closes it early). The model reads it whole with the user's
//! next message; every interface reads it back (`read`) as one quiet line, the output under it.

use std::fmt::Write as _;
use std::path::Path;

/// The head the message starts with, then the folder it ran in.
pub const HEAD: &str = "[Shell] The user ran a command in ";
/// Between the folder and how it ended, on the first line.
pub const AFTER_DIR: &str = "; ";
/// How it ended, after the folder.
pub const EXITED: &str = "it exited with code ";
pub const NO_CODE: &str = "it ended without an exit code.";
pub const STOPPED: &str = "the user stopped it.";
pub const UNSTARTED: &str = "it did not start: ";
/// Before the output's block, and in its place when it wrote nothing.
pub const OUTPUT: &str = "Its output:\n";
pub const NOTHING: &str = "It wrote nothing.";
/// After an output cut to its head and tail: where the whole of it is kept, the store's words
/// following (`files::KEPT_AT`, a model reads the path on this machine).
pub const WHOLE: &str = "The whole output is ";
/// The same line for an output past the kept file's ceiling (`kept::EACH`): where it is kept,
/// then what it holds and the bytes left out of its middle.
pub const PART: &str = "The output is ";
pub const ENDS: &str = ", its first and last 32 MB; ";
// The words say the ceiling: they change with it.
const _: () = assert!(super::kept::EACH == 32 << 20);
pub const LEFT_OUT: &str = " bytes in the middle are left out.";
/// The language named on the command's fence.
const SH: &str = "sh";

/// How a command ended (`Unstarted`: the system's words, on one line). A tag and a borrow:
/// copied freely.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ended<'a> {
    Code(i32),
    NoCode,
    Stopped,
    Unstarted(&'a str),
}

/// A command's message read back: where it ran, how it ended, the command, and its output's
/// fenced block as logged (empty: it wrote nothing), all borrowed from the message.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ran<'a> {
    pub dir: &'a str,
    pub ended: Ended<'a>,
    pub command: &'a str,
    pub output: &'a str,
    /// Where its output is kept when the message cut it (`files/<id>.txt`).
    pub kept: Option<&'a str>,
    /// The bytes the kept file left out of the output's middle, past its ceiling (0: whole).
    pub left_out: u64,
}

/// The message for `command`, run in `dir`, ended as `ended`, having written `output` (already
/// cut to its head and tail, its escape sequences gone), its output kept at `kept` when that cut
/// it (`files/<id>.txt`, and the bytes left out of its middle past the ceiling, 0: whole).
pub fn report(
    dir: &Path,
    command: &str,
    ended: Ended<'_>,
    output: &str,
    kept: Option<(&str, u64)>,
) -> String {
    let output = output.trim_end();
    // Allocated: the fence, a few backticks, once per message.
    let fence = "`".repeat(3.max(longest_run(command).max(longest_run(output)) + 1));
    // Allocated: the message, once per command's end.
    let mut out = String::with_capacity(HEAD.len() + command.len() + output.len() + 128);
    out.push_str(HEAD);
    out.push_str(&dir.to_string_lossy());
    out.push_str(AFTER_DIR);
    // Writing into a String cannot fail.
    let _ = match ended {
        Ended::Code(code) => write!(out, "{EXITED}{code}."),
        Ended::NoCode => write!(out, "{NO_CODE}"),
        Ended::Stopped => write!(out, "{STOPPED}"),
        Ended::Unstarted(why) => write!(out, "{UNSTARTED}{}.", one_line(why)),
    };
    let _ = write!(out, "\n{fence}{SH}\n{command}\n{fence}\n");
    if output.is_empty() {
        out.push_str(NOTHING);
    } else {
        let _ = write!(out, "{OUTPUT}{fence}\n{output}\n{fence}");
        match kept {
            Some((path, 0)) => {
                let _ = write!(out, "\n{WHOLE}{} {path}.", crate::files::KEPT_AT);
            }
            Some((path, left)) => {
                let at = crate::files::KEPT_AT;
                let _ = write!(out, "\n{PART}{at} {path}{ENDS}{left}{LEFT_OUT}");
            }
            None => {}
        }
    }
    out
}

/// The command's message `text` holds; None: it is none.
pub fn read(text: &str) -> Option<Ran<'_>> {
    let rest = text.strip_prefix(HEAD)?;
    let (first, rest) = rest.split_once('\n')?;
    let (dir, ended) = ended_of(first)?;
    let ticks = rest.len() - rest.trim_start_matches('`').len();
    if ticks < 3 {
        return None;
    }
    let fence = &rest[..ticks];
    let rest = rest[ticks..].strip_prefix(SH)?.strip_prefix('\n')?;
    // The command's closing fence: the first line that is the fence alone (none inside it is).
    let close = find_line(rest, fence)?;
    let command = rest[..close].strip_suffix('\n').unwrap_or(&rest[..close]);
    let after = rest[close + fence.len()..].strip_prefix('\n')?;
    let output = match after.strip_prefix(OUTPUT) {
        Some(block) => block,
        None if after == NOTHING => "",
        None => return None,
    };
    // The line after the output's block that says where it is kept.
    let (output, kept, left_out) = match output.rsplit_once('\n') {
        Some((block, last)) if block.ends_with('`') => match kept_line(last) {
            Some((path, left)) => (block, Some(path), left),
            None => (output, None, 0),
        },
        _ => (output, None, 0),
    };
    Some(Ran {
        dir,
        ended,
        command,
        output,
        kept,
        left_out,
    })
}

/// Where the line after an output's block says the output is kept, and the bytes it left out of
/// its middle (0: whole); None: it is no such line.
fn kept_line(last: &str) -> Option<(&str, u64)> {
    fn at(rest: &str) -> Option<&str> {
        rest.strip_prefix(crate::files::KEPT_AT)?.strip_prefix(' ')
    }
    if let Some(rest) = last.strip_prefix(WHOLE) {
        return Some((at(rest)?.strip_suffix('.')?, 0));
    }
    let rest = at(last.strip_prefix(PART)?)?;
    let (path, left) = rest.split_once(ENDS)?;
    // Digits only, never 0: as `report` writes it (a `+` or a 0 is someone else's line).
    let left = left.strip_suffix(LEFT_OUT)?;
    if left.is_empty() || !left.bytes().all(|c| c.is_ascii_digit()) {
        return None;
    }
    Some((path, left.parse().ok().filter(|&n| n > 0)?))
}

/// The folder and the end, read on the message's first line: at the first "; " that an end
/// follows (a folder rarely holds one).
fn ended_of(first: &str) -> Option<(&str, Ended<'_>)> {
    let mut from = 0;
    while let Some(at) = first[from..].find(AFTER_DIR) {
        let at = from + at;
        let (dir, said) = (&first[..at], &first[at + AFTER_DIR.len()..]);
        let ended = if let Some(code) = said.strip_prefix(EXITED) {
            code.strip_suffix('.')
                .and_then(|c| c.parse().ok())
                .map(Ended::Code)
        } else if said == NO_CODE {
            Some(Ended::NoCode)
        } else if said == STOPPED {
            Some(Ended::Stopped)
        } else {
            said.strip_prefix(UNSTARTED)
                .and_then(|w| w.strip_suffix('.'))
                .map(Ended::Unstarted)
        };
        if let Some(ended) = ended {
            return Some((dir, ended));
        }
        from = at + AFTER_DIR.len();
    }
    None
}

/// Where in `text` the first line made of `fence` alone starts.
fn find_line(text: &str, fence: &str) -> Option<usize> {
    let mut at = 0;
    for line in text.split_inclusive('\n') {
        if line.trim_end_matches(['\n', '\r']) == fence {
            return Some(at);
        }
        at += line.len();
    }
    None
}

/// The longest run of backticks in `text`.
pub(crate) fn longest_run(text: &str) -> usize {
    let (mut best, mut run) = (0, 0);
    for c in text.chars() {
        run = if c == '`' { run + 1 } else { 0 };
        best = best.max(run);
    }
    best
}

/// `words` on one line, without the full stop they may end with (the message puts its own): each
/// line break a space (the end's words stay on the first line).
fn one_line(words: &str) -> String {
    // Allocated: the system's words, once on a failure to start.
    let joined = words.split_whitespace().collect::<Vec<_>>().join(" ");
    match joined.strip_suffix('.') {
        // Owned: the words without their stop, a short line.
        Some(trimmed) => trimmed.to_string(),
        None => joined,
    }
}
