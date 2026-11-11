//! A turn's steps unfolded, the same in every interface: one line per call (what it did, on
//! what), then what the calls changed, file by file (`crate::changes`), within the shares a
//! thread can show. Read from the messages logged, pages joined.

use std::path::{Path, PathBuf};

use alpaa_core::Kind;

use super::{act, said};
use crate::Root;
use crate::changes::{self, Line, Mark};

/// The lines of a file shown at most, and of a turn: past them, a diff is read in an editor,
/// and the thread stays light (each line is laid out with the turn).
pub const FILE_MOST: usize = 200;
pub const TURN_MOST: usize = 400;

/// The characters of a line kept: past the widest window's column a line is cut anyway, and a
/// minified file's single line is not shaped whole.
pub const LINE_MOST: usize = 400;

/// Whether `r` is a later page of the message before it (`prev`: its kind, and whether it had
/// more): the same message.
fn next_page(prev: Option<(Kind, bool)>, r: &Root) -> bool {
    prev.is_some_and(|(kind, more)| more && kind == r.kind)
}

/// One line per call of `roots` (a turn's steps, in order): what it did and on what; a call
/// the user declined never ran, one that failed (any other `error:`) ran; one whose result has not come runs
/// (`live`: the turn is at work), else it was cut short. The n-th result answers the n-th call.
pub fn lines<'a>(roots: impl IntoIterator<Item = &'a Root>, live: bool) -> Vec<String> {
    // One line each, drawn after this borrow of the messages.
    let mut calls: Vec<String> = Vec::new();
    // Each result in order: None when it went through, else how it did not: its words.
    let mut ends: Vec<Option<&'static str>> = Vec::new();
    let mut prev = None;
    for r in roots {
        let page = next_page(prev, r);
        prev = Some((r.kind, r.more));
        if page {
            continue;
        }
        // A call's name and target come first: its first page says them.
        match r.kind {
            Kind::Tool => calls.push(said::act_line(&act(&r.text))),
            Kind::Echo => ends.push((!changes::went_through(&r.text)).then(|| refusal(&r.text))),
            _ => {}
        }
    }
    let open = if live {
        said::act_running()
    } else {
        said::act_interrupted()
    };
    for (n, line) in calls.iter_mut().enumerate() {
        let state = match ends.get(n) {
            Some(None) => continue,
            Some(Some(words)) => words,
            None => open,
        };
        *line = state.replace("{act}", line);
    }
    calls
}

/// How a result that did not go through says so: declined by the user (by a message, or by its
/// button), else failed.
fn refusal(result: &str) -> &'static str {
    if changes::answered(result) {
        said::act_answered()
    } else if changes::declined(result) {
        said::act_declined()
    } else {
        said::act_failed()
    }
}

/// A file the steps changed, ready to show.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shown {
    /// From the conversation's folder that holds it (a CLI logs it whole, and its end is what
    /// tells it apart), else whole.
    pub path: String,
    pub added: usize,
    pub removed: usize,
    /// Its lines within the file's and the turn's share, each cut to `LINE_MOST` characters.
    pub lines: Vec<Line>,
    /// The lines left out past those shares.
    pub more: usize,
}

/// What the calls of `roots` changed, file by file, with the conversation's `folders`; empty
/// when they changed nothing. A call whose result has not come changed nothing yet, as far as
/// anyone knows; the n-th result answers the n-th call.
pub fn changed<'a>(roots: impl IntoIterator<Item = &'a Root>, folders: &[PathBuf]) -> Vec<Shown> {
    // Owned: a call's pages are joined into one text (read once per new call).
    let mut calls: Vec<String> = Vec::new();
    let mut through: Vec<bool> = Vec::new();
    let mut prev = None;
    for r in roots {
        let page = next_page(prev, r);
        prev = Some((r.kind, r.more));
        match (r.kind, page) {
            (Kind::Tool, true) => {
                if let Some(call) = calls.last_mut() {
                    call.push_str(&r.text);
                }
            }
            (Kind::Tool, false) => calls.push(r.text.clone()),
            // A result's head says whether it went through.
            (Kind::Echo, false) => through.push(changes::went_through(&r.text)),
            _ => {}
        }
    }
    let done = calls
        .iter()
        .enumerate()
        .map(|(n, call)| (call.as_str(), through.get(n).copied().unwrap_or(false)));
    let mut left = TURN_MOST;
    changes::changes(done)
        .into_iter()
        .map(|f| {
            let path = Path::new(&f.path);
            // From its folder, a new string; outside them, the path itself, moved.
            let inside = folders
                .iter()
                .find_map(|d| path.strip_prefix(d).ok())
                .map(|p| p.to_string_lossy().into_owned())
                .filter(|p| !p.is_empty());
            let take = f.lines.len().min(FILE_MOST).min(left);
            left -= take;
            let more = f.lines.len() - take;
            let mut lines = f.lines;
            lines.truncate(take);
            for l in &mut lines {
                // A tab is four columns, as an editor draws it (a font draws none); a new string
                // only for a line that has one.
                if l.text.contains('\t') {
                    l.text = l.text.replace('\t', "    ");
                }
                // Cut in place, marked: no copy of a line kept whole.
                if let Some((at, _)) = l.text.char_indices().nth(LINE_MOST) {
                    l.text.truncate(at);
                    l.text.push('…');
                }
            }
            Shown {
                path: inside.unwrap_or(f.path),
                added: f.added,
                removed: f.removed,
                lines,
                more,
            }
        })
        .collect()
}

/// The sign a line of a change is drawn with.
pub fn sign(mark: Mark) -> char {
    match mark {
        Mark::Added => '+',
        Mark::Removed => '\u{2212}',
        Mark::Kept => ' ',
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn root(i: u64, kind: Kind, text: &str, more: bool) -> Root {
        Root {
            i,
            kind,
            text: text.into(),
            date: 0,
            images: vec![],
            imported: false,
            line: None,
            more,
        }
    }

    /// A call cut into pages is one call, read whole for its change; a call declined or failed
    /// says so; the call still without its result runs, or was cut short; the path shows from the
    /// folder that holds it, a file past its share says how much is left out, a tab is four
    /// columns and a line past its share ends marked.
    #[test]
    fn a_turns_steps_unfold_into_their_calls_and_changes() {
        let big: String = (0..FILE_MOST + 5).map(|n| format!("l{n}\n")).collect();
        let write = format!(
            r#"Write {{"file_path":"/w/src/a.rs","content":"{}"}}"#,
            big.replace('\n', "\\n")
        );
        let (head, tail) = write.split_at(40);
        let long = "y".repeat(LINE_MOST + 9);
        let tabbed = format!(
            r#"Edit {{"file_path":"/w/c.rs","old_string":"a","new_string":"\tb\n{long}"}}"#
        );
        // Declined by the message the user sent instead (`alpaa_core::ANSWERED`).
        let answered = format!("error: {}\n\nkeep it", alpaa_core::ANSWERED);
        let roots = [
            root(0, Kind::Tool, head, true),
            root(1, Kind::Tool, tail, false),
            root(2, Kind::Echo, "ok", false),
            root(
                3,
                Kind::Tool,
                r#"Edit {"file_path":"/elsewhere/b.rs","old_string":"x","new_string":"y"}"#,
                false,
            ),
            root(4, Kind::Echo, "error: declined", false),
            root(5, Kind::Tool, &tabbed, false),
            root(6, Kind::Echo, "ok", false),
            root(7, Kind::Tool, r#"Bash {"command":"rm -r target"}"#, false),
            root(8, Kind::Echo, &answered, false),
            root(9, Kind::Tool, r#"Bash {"command":"cargo test"}"#, false),
        ];
        assert_eq!(
            lines(&roots, true),
            [
                "Change: /w/src/a.rs",
                "Change: /elsewhere/b.rs (declined)",
                "Change: /w/c.rs",
                "Command: rm -r target (declined: you answered with a message)",
                "Command: cargo test (running)"
            ]
        );
        assert!(lines(&roots, false)[4].ends_with("(interrupted)"));
        let files = changed(&roots, &[PathBuf::from("/w")]);
        assert_eq!(
            files.len(),
            2,
            "the refused edit changed nothing: {files:?}"
        );
        let a = &files[0];
        assert_eq!(Path::new(&a.path), Path::new("src/a.rs"));
        assert_eq!((a.added, a.removed), (FILE_MOST + 5, 0));
        assert_eq!((a.lines.len(), a.more), (FILE_MOST, 5));
        assert_eq!(sign(a.lines[0].mark), '+');
        let c: Vec<&str> = files[1].lines.iter().map(|l| l.text.as_str()).collect();
        assert!(c.contains(&"    b"), "{c:?}");
        let cut = c
            .iter()
            .find(|l| l.starts_with('y'))
            .copied()
            .unwrap_or_default();
        assert_eq!(cut.chars().count(), LINE_MOST + 1);
        assert!(cut.ends_with('\u{2026}'));
    }
}
