//! A turn's steps unfolded, the same in every interface: one line per call (what it did, on
//! what), each followed by what it changed, file by file (`crate::changes`), within the shares a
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

/// The characters of a line kept, in every interface: a minified file's single line is not
/// shaped whole, and past the widest window's column a line is cut or scrolled across anyway.
pub const LINE_MOST: usize = 400;

/// Whether `r` is a later page of the message before it (`prev`: its kind, and whether it had
/// more): the same message.
fn next_page(prev: Option<(Kind, bool)>, r: &Root) -> bool {
    prev.is_some_and(|(kind, more)| more && kind == r.kind)
}

/// The pages of a web search shown under its line at first: the rest are counted, and shown on
/// a gesture (`Step::pages`).
pub const SOURCES_MOST: usize = 5;

/// A page a web search read: its title when the provider gave one, and its address.
#[derive(Debug, PartialEq, Eq)]
pub struct Source {
    pub title: Option<String>,
    pub url: String,
}

impl Source {
    /// Where it is: the address's host, without `www.` (the part a reader tells pages apart by).
    pub fn host(&self) -> &str {
        let rest = self.url.split_once("://").map_or(&*self.url, |(_, r)| r);
        let host = rest.split(['/', '?', '#']).next().unwrap_or(rest);
        let host = host.rsplit_once('@').map_or(host, |(_, h)| h);
        host.strip_prefix("www.").unwrap_or(host)
    }
}

/// One call unfolded: its line, and the pages it read when it searched the web with the
/// provider's own tool.
#[derive(Debug, PartialEq, Eq)]
pub struct Step {
    pub line: String,
    pub sources: Vec<Source>,
    /// Inclusive page ids in the journal, never another copy of the input or its result.
    pub input: (u64, u64),
    pub output: Option<(u64, u64)>,
}

impl Step {
    /// The pages shown under its line: the first `SOURCES_MOST`, or all of them (`all`, the
    /// user asked); and the line that counts those left out, if any.
    pub fn pages(&self, all: bool) -> (&[Source], Option<String>) {
        let shown = match all {
            true => self.sources.len(),
            false => self.sources.len().min(SOURCES_MOST),
        };
        let more = match self.sources.len() - shown {
            0 => None,
            1 => Some(said::sources_more_one().to_string()),
            n => Some(said::sources_more_many().replace("{n}", &n.to_string())),
        };
        (&self.sources[..shown], more)
    }
}

/// The pages a result of the provider's web search names: one a line, as the connectors log it
/// (`url title`, or the address alone; `title url` as the first logs of 2026-11-12 wrote it); a
/// line with no web address at either end names none.
fn sources(result: &str) -> Vec<Source> {
    let web = |s: &str| s.starts_with("https://") || s.starts_with("http://");
    let found = result.lines().filter_map(|line| {
        let line = line.trim();
        let first = line.split_once(char::is_whitespace);
        let last = line.rsplit_once(char::is_whitespace);
        let (url, title) = match (first, last) {
            _ if web(line) && first.is_none() => (line, ""),
            (Some((u, t)), _) if web(u) => (u, t.trim()),
            (_, Some((t, u))) if web(u) => (u, t.trim()),
            _ => return None,
        };
        // Owned: the step outlives the logged text.
        Some(Source {
            title: (!title.is_empty()).then(|| title.to_string()),
            url: url.to_string(),
        })
    });
    // Allocated: the pages, owned by the step (a search reads a few dozen at most).
    found.collect()
}

/// Whether a logged call is the provider's own web search (`ToolHost::web_search`), whose result
/// lists its pages.
fn searches_the_web(call: &str) -> bool {
    call.strip_prefix("web_search")
        .is_some_and(|rest| rest.is_empty() || rest.starts_with([' ', '{']))
}

/// One step per call of `roots` (a turn's steps, in order): what it did and on what; a call
/// the user declined never ran, one that failed (any other `error:`) ran; one whose result has not come runs
/// (`live`: the turn is at work), else it was cut short. The n-th result answers the n-th call.
/// A web search of the provider's that went through shows the pages it read.
pub fn lines<'a>(roots: impl IntoIterator<Item = &'a Root>, live: bool) -> Vec<Step> {
    // One step each, drawn after this borrow of the messages, with whether it searched the web.
    let mut calls: Vec<(Step, bool)> = Vec::new();
    // Each result in order: None when it went through, else how it did not: its words; and the
    // pages a search read.
    let mut ends: Vec<(Option<&'static str>, &'a str, (u64, u64))> = Vec::new();
    let mut prev = None;
    for r in roots {
        let page = next_page(prev, r);
        prev = Some((r.kind, r.more));
        if page {
            match r.kind {
                Kind::Tool => {
                    if let Some((step, _)) = calls.last_mut() {
                        step.input.1 = r.i;
                    }
                }
                Kind::Echo => {
                    if let Some((_, _, span)) = ends.last_mut() {
                        span.1 = r.i;
                    }
                }
                _ => {}
            }
            continue;
        }
        // A call's name and target come first: its first page says them.
        match r.kind {
            Kind::Tool => {
                let action = act(&r.text);
                calls.push((
                    Step {
                        line: said::act_line(&action),
                        sources: Vec::new(),
                        input: (r.i, r.i),
                        output: None,
                    },
                    searches_the_web(&r.text),
                ));
            }
            Kind::Echo => ends.push((
                (!changes::went_through(&r.text)).then(|| refusal(&r.text)),
                &r.text,
                (r.i, r.i),
            )),
            _ => {}
        }
    }
    let open = if live {
        said::act_running()
    } else {
        said::act_interrupted()
    };
    calls
        .into_iter()
        .enumerate()
        .map(|(n, (mut step, web))| {
            step.output = ends.get(n).map(|(_, _, span)| *span);
            match ends.get(n) {
                Some((None, result, _)) if web => step.sources = sources(result),
                Some((None, _, _)) => {}
                Some((Some(words), _, _)) => step.line = words.replace("{act}", &step.line),
                None => step.line = open.replace("{act}", &step.line),
            }
            step
        })
        .collect()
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
    /// The call that made it: its place among the steps' calls, as `lines` numbers them.
    pub call: usize,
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

/// What the calls of `roots` changed, call by call and file by file, with the conversation's
/// `folders`; empty when they changed nothing. Each file names its call (`Shown::call`, the
/// place `lines` gives it): an interface draws a change under the call that made it, never all
/// of them after the last call. A call whose result has not come changed nothing yet, as far as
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
    // Each call read alone: a file changed twice shows under each of its calls, as it was then.
    // Allocated: the changes, to share the turn's lines among them before any is cut.
    let done: Vec<(usize, changes::FileChange)> = calls
        .iter()
        .enumerate()
        .flat_map(|(n, call)| {
            let done = through.get(n).copied().unwrap_or(false);
            changes::changes([(call.as_str(), done)])
                .into_iter()
                .map(move |f| (n, f))
        })
        .collect();
    let shares = shares(done.iter().map(|(_, f)| f.lines.len().min(FILE_MOST)));
    done.into_iter()
        .zip(shares)
        .map(|((call, f), take)| {
            let path = Path::new(&f.path);
            // From its folder, a new string; outside them, the path itself, moved.
            let inside = folders
                .iter()
                .find_map(|d| path.strip_prefix(d).ok())
                .map(|p| p.to_string_lossy().into_owned())
                .filter(|p| !p.is_empty());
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
                call,
                path: inside.unwrap_or(f.path),
                added: f.added,
                removed: f.removed,
                lines,
                more,
            }
        })
        .collect()
}

/// The lines each change shows, out of `wants` (each already within `FILE_MOST`), within the
/// turn's `TURN_MOST`: shared from the smallest up, so a small change shows whole and only the
/// largest are cut, each to an even part of what is left, never one emptied because others came
/// first.
fn shares(wants: impl ExactSizeIterator<Item = usize>) -> Vec<usize> {
    // Allocated: one count per change, and their order by size (a turn's few dozen).
    let wants: Vec<usize> = wants.collect();
    let mut order: Vec<usize> = (0..wants.len()).collect();
    order.sort_by_key(|&k| wants[k]);
    let mut takes = vec![0; wants.len()];
    let mut left = TURN_MOST;
    for (done, &k) in order.iter().enumerate() {
        let even = left / (wants.len() - done);
        takes[k] = wants[k].min(even);
        left -= takes[k];
    }
    takes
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
            more,
        }
    }

    /// Details open the actual paged command and its matching result, including a failure;
    /// another call still in flight never borrows the previous result.
    #[test]
    fn command_details_reach_the_logged_input_and_output() {
        let roots = [
            root(
                10,
                Kind::Tool,
                r#"commandExecution {"command":"echo hello", "#,
                true,
            ),
            root(11, Kind::Tool, r#""cwd":"/work"}"#, false),
            root(12, Kind::Echo, "error: command failed\n", true),
            root(13, Kind::Echo, "hello\nexit 1", false),
            root(14, Kind::Tool, r#"Bash {"command":"echo next"}"#, false),
            root(15, Kind::Tool, r#"recall {"id":1}"#, false),
        ];
        let steps = lines(&roots, true);
        let text = |(first, last)| -> String {
            roots
                .iter()
                .filter(|r| (first..=last).contains(&r.i))
                .map(|r| r.text.as_str())
                .collect()
        };
        assert_eq!(steps.len(), 3);
        assert_eq!(steps[0].line, "Command: echo hello (failed)");
        assert_eq!(
            text(steps[0].input),
            r#"commandExecution {"command":"echo hello", "cwd":"/work"}"#
        );
        assert_eq!(
            text(steps[0].output.expect("the command's result")),
            "error: command failed\nhello\nexit 1"
        );
        assert!(steps[1].output.is_none());
        assert_eq!(steps[1].line, "Command: echo next (running)");
    }

    /// A call cut into pages is one call, read whole for its change; a call declined or failed
    /// says so; the call still without its result runs, or was cut short; the path shows from the
    /// folder that holds it, a file past its share says how much is left out, a tab is four
    /// columns and a line past its share ends marked.
    /// A small change after large ones shows whole: the turn's lines go to the smallest first,
    /// and only the largest are cut, never one emptied because others came before it.
    #[test]
    fn a_small_change_after_large_ones_shows_whole() {
        let write = |n: usize, path: &str| {
            let body: String = (0..n).map(|k| format!("l{k}\\n")).collect();
            format!(r#"Write {{"file_path":"{path}","content":"{body}"}}"#)
        };
        let (a, b) = (write(FILE_MOST, "/w/a.rs"), write(FILE_MOST, "/w/b.rs"));
        let small = write(5, "/w/c.rs");
        let calls = [a, b, small];
        let roots: Vec<Root> = calls
            .iter()
            .enumerate()
            .flat_map(|(n, call)| {
                let at = 2 * n as u64;
                [
                    root(at, Kind::Tool, call, false),
                    root(at + 1, Kind::Echo, "ok", false),
                ]
            })
            .collect();
        let files = changed(&roots, &[]);
        let shown: Vec<(usize, usize)> = files.iter().map(|f| (f.lines.len(), f.more)).collect();
        // 400 lines for the turn: the small one whole, the two large ones the rest, evenly.
        let even = (TURN_MOST - 5) / 2;
        assert_eq!(
            shown,
            [
                (even, FILE_MOST - even),
                (TURN_MOST - 5 - even, FILE_MOST - (TURN_MOST - 5 - even)),
                (5, 0)
            ]
        );
    }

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
        let said =
            |live| -> Vec<String> { lines(&roots, live).into_iter().map(|s| s.line).collect() };
        assert_eq!(
            said(true),
            [
                "Change: /w/src/a.rs",
                "Change: /elsewhere/b.rs (declined)",
                "Change: /w/c.rs",
                "Command: rm -r target (declined: you answered with a message)",
                "Command: cargo test (running)"
            ]
        );
        assert!(said(false)[4].ends_with("(interrupted)"));
        let files = changed(&roots, &[PathBuf::from("/w")]);
        assert_eq!(
            files.len(),
            2,
            "the refused edit changed nothing: {files:?}"
        );
        // Each under the call that made it: the first call, then the third.
        let calls: Vec<usize> = files.iter().map(|f| f.call).collect();
        assert_eq!(calls, [0, 2]);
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

    /// The provider's web search shows the pages it read, a title where it gave one, the host
    /// read from the address; past the share, the others are counted. A failed search, or another
    /// tool's result that ends in an address, shows none.
    #[test]
    fn a_web_search_unfolds_with_the_pages_it_read() {
        let pages: String = (0..SOURCES_MOST + 2)
            .map(|n| format!("https://www.site{n}.org/a?b Page {n}\n"))
            .collect();
        let roots = [
            root(0, Kind::Tool, r#"web_search {"query":"rust 1.95"}"#, false),
            root(1, Kind::Echo, &pages, false),
            root(2, Kind::Tool, r#"web_search {"query":"x"}"#, false),
            // An address alone; a page titled as an error; one as the first logs wrote it.
            root(
                3,
                Kind::Echo,
                "https://docs.rs/serde\nhttps://x.org/e error: linker not found\nOld https://o.org",
                false,
            ),
            root(4, Kind::Tool, r#"web_search {"query":"y"}"#, false),
            root(5, Kind::Echo, "error: max_uses_exceeded", false),
            root(6, Kind::Tool, r#"WebFetch {"url":"https://a.org"}"#, false),
            root(7, Kind::Echo, "see https://b.org", false),
        ];
        let steps = lines(&roots, false);
        assert_eq!(steps[0].line, "Web: rust 1.95");
        let (shown, more) = steps[0].pages(false);
        assert_eq!(shown.len(), SOURCES_MOST);
        assert_eq!(more.as_deref(), Some("and 2 more pages"));
        assert_eq!(steps[0].pages(true), (&steps[0].sources[..], None));
        assert_eq!(steps[0].sources[1].title.as_deref(), Some("Page 1"));
        assert_eq!(steps[0].sources[1].host(), "site1.org");
        let titles: Vec<Option<&str>> = steps[1]
            .sources
            .iter()
            .map(|s| s.title.as_deref())
            .collect();
        assert_eq!(
            titles,
            [None, Some("error: linker not found"), Some("Old")],
            "{:?}",
            steps[1]
        );
        assert_eq!(steps[1].sources[2].url, "https://o.org");
        assert!(steps[2].line.ends_with("(failed)") && steps[2].sources.is_empty());
        assert!(steps[3].sources.is_empty());
    }
}
