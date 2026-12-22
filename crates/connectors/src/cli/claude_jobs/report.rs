//! The report of a piece of work that ended: the end of its output (its file, else what the
//! process keeps), as text to read.

use alpaa_core::{JobControl, JobKind, ToolHost};
use tokio::io::{AsyncReadExt, AsyncSeekExt};

use super::{Control, Ended, Ending, FILE_TAIL, REPORT_TAIL};

/// A command's output as text to read: its escape sequences gone, its control characters but new
/// lines and tabs gone, and of each line only what a carriage return left last (a progress bar
/// shows its last state). A project's scripts read theirs so too (`alpaa_engine::scripts`).
pub fn plain(out: &str) -> String {
    // Allocated: the text read, at most as long as the output.
    let mut text = String::with_capacity(out.len());
    let mut chars = out.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\u{1b}' => match chars.next() {
                // A control sequence: parameters, then one final byte.
                Some('[') => {
                    for c in chars.by_ref() {
                        if ('@'..='~').contains(&c) {
                            break;
                        }
                    }
                }
                // An operating system command, a device control or a string: up to its bell or
                // string terminator.
                Some(']' | 'P' | 'X' | '^' | '_') => {
                    while let Some(c) = chars.next() {
                        if c == '\u{7}' || (c == '\u{1b}' && chars.next_if_eq(&'\\').is_some()) {
                            break;
                        }
                    }
                }
                // A character set's designation (`ESC ( B`, which `tput sgr0` writes): one more
                // byte.
                Some('(' | ')' | '*' | '+' | '-' | '.' | '/' | '#' | '%') => {
                    chars.next();
                }
                _ => {}
            },
            '\r' if chars.peek() != Some(&'\n') => {
                let start = text.rfind('\n').map_or(0, |k| k + 1);
                text.truncate(start);
            }
            '\n' | '\t' => text.push(c),
            c if c.is_control() => {}
            c => text.push(c),
        }
    }
    text
}

/// The end of the file `path`, as text (its last `FILE_TAIL` bytes, from a whole line on).
async fn file_tail(path: &str) -> Option<String> {
    let mut f = tokio::fs::File::open(path).await.ok()?;
    let len = f.metadata().await.ok()?.len();
    let from = len.saturating_sub(FILE_TAIL);
    f.seek(std::io::SeekFrom::Start(from)).await.ok()?;
    // Allocated: the end of the file, read once per report.
    let mut bytes = Vec::with_capacity((len - from) as usize);
    f.read_to_end(&mut bytes).await.ok()?;
    let read = String::from_utf8_lossy(&bytes);
    let read = match from {
        0 => &read[..],
        // Cut inside a line: from the next one.
        _ => read.find('\n').map_or(&read[..], |k| &read[k + 1..]),
    };
    Some(plain(read))
}

/// The end of a piece of work's output, for its report: its file, else what the process keeps
/// (`control`: None once it is gone).
pub(super) async fn tail_of(e: &Ended, control: Option<&Control>) -> Option<String> {
    if let Some(path) = &e.output_file
        && let Some(tail) = file_tail(path).await
    {
        return Some(tail);
    }
    match control {
        Some(control) if e.ending != Ending::Cut => control.output(&e.id).await,
        _ => None,
    }
}

/// Reports what ended during a turn after its model's last request (`Jobs::take_unseen`), the
/// turn's process going with its call: the end of each output from its file alone.
pub(crate) async fn report_unseen(unseen: Vec<Ended>, tools: &dyn ToolHost) {
    for e in unseen {
        let tail = tail_of(&e, None).await;
        tools.job_ended(report(&e, tail.as_deref()));
    }
}

/// The report of a piece of work that ended (English: the agent reads it).
pub(crate) fn report(e: &Ended, tail: Option<&str>) -> String {
    use std::fmt::Write;
    let what = match e.kind {
        JobKind::Command => "A command you left running",
        JobKind::Monitor => "A watch you left running",
        JobKind::Agent => "A subagent you left running",
        JobKind::Other => "Work you left running",
    };
    let ended = match e.ending {
        Ending::Finished => "finished",
        Ending::Failed => "failed",
        Ending::Stopped => "was stopped by Claude Code",
        Ending::Cut => "stopped with Claude Code's process",
    };
    // Allocated: the report, written once.
    let mut out = format!(
        "{}{what} in the background when your turn ended {ended}",
        alpaa_core::JOB_REPORT
    );
    match e.what.trim() {
        "" => out.push('.'),
        w => {
            let _ = write!(out, ": {w}.");
        }
    }
    if !e.summary.trim().is_empty() {
        let _ = write!(out, " Claude Code's summary: {}", e.summary.trim());
    }
    if let Some(tail) = tail.map(str::trim_end).filter(|t| !t.is_empty()) {
        let cut = tail.len().saturating_sub(REPORT_TAIL);
        let start = (cut..=tail.len())
            .find(|&k| tail.is_char_boundary(k))
            .unwrap_or(tail.len());
        let tail = &tail[start..];
        // A fence longer than any run of backticks in the output: it never closes early.
        let mut run = 0;
        let mut longest = 0;
        for c in tail.chars() {
            run = if c == '`' { run + 1 } else { 0 };
            longest = longest.max(run);
        }
        let fence = "`".repeat((longest + 1).max(3));
        let _ = write!(
            out,
            "\n\nThe end of its output:\n\n{fence}\n{tail}\n{fence}"
        );
    }
    if let Some(file) = &e.output_file {
        let _ = write!(out, "\n\nIts whole output: {file}");
    }
    out
}
