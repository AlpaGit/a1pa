//! "Always": an answer the user gave, written as a rule in the instructions file of the
//! conversation's first folder that its agent reads, so that it does not ask again (`file_in`:
//! Claude Code reads `CLAUDE.md` when there is one, Codex `AGENTS.override.md`, else `AGENTS.md`,
//! made when missing), one short English line under a "Decisions" section near the top of the
//! file, where an agent that reads only a file's beginning finds it (Codex reads its first
//! 32 KiB): one made at the top when the file has none there. An older answer to the same
//! question is replaced. Only the bytes of the rule are written, in the line ends around them; the notice's
//! Undo takes exactly those bytes back out (the older answer back in its place), so the file is
//! as it was.

use std::path::{Path, PathBuf};

use parking_lot::Mutex;
use serde::{Deserialize, Serialize};

/// The heading the rules go under, when the file has no such section yet.
const SECTION: &str = "## Decisions";

/// How far into a file a "Decisions" section is taken: an agent that reads only the beginning of
/// its instructions reads this much (Codex, 32 KiB).
const READ: usize = 32 * 1024;

/// One write or undo at a time in this process: two gestures on one file never lose a rule.
static WRITING: Mutex<()> = Mutex::new(());

/// A rule written, and what its undo takes back. Cloned: its undo keeps it while the notice
/// shows (a few bytes, the rule's own).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rule {
    /// The file written (a link followed to the file it names).
    pub path: PathBuf,
    pub line: String,
    /// The bytes written, and where they begin.
    pub inserted: String,
    pub at: usize,
    /// The line it replaced (an older answer to the same question), put back by the undo.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub replaced: Option<String>,
    /// The file did not exist: made for this rule, and removed by its undo when it holds
    /// nothing else.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub made_file: bool,
}

impl Rule {
    /// The file's name, as the interfaces say it ("CLAUDE.md").
    pub fn file(&self) -> String {
        file_name(&self.path)
    }
}

/// Why no rule was written. Cloned: told to the front end that asked.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Refused {
    /// Nothing to write: the conversation has no folder, the answer is gone, or it is a secret.
    Nothing,
    /// File `file` holds this rule already.
    There { file: String },
    /// File `file` is not text (UTF-8): a1pa leaves it as it is.
    NotText { file: String },
    /// File `file` could not be read or written: the system's words.
    Io { file: String, why: String },
}

fn file_name(path: &Path) -> String {
    // Owned: the name told to the front end.
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// The system's words for `e`, without the code the system adds (" (os error 5)").
fn words_of(e: &std::io::Error) -> String {
    // Owned: the words told to the front end.
    let text = e.to_string();
    match text.rfind(" (os error ") {
        Some(at) if text.ends_with(')') => text[..at].to_string(),
        _ => text,
    }
}

/// The instructions files a rule may go to.
const FILES: [&str; 3] = ["CLAUDE.md", "AGENTS.override.md", "AGENTS.md"];

/// The file the rules go to in `folder`, the one the conversation's agent reads: Codex (`codex`)
/// reads `AGENTS.override.md` in place of `AGENTS.md` when there is one; Claude Code, and any
/// other agent, its `CLAUDE.md` when there is one; else `AGENTS.md`.
pub fn file_in(folder: &Path, codex: bool) -> PathBuf {
    let first = folder.join(match codex {
        true => "AGENTS.override.md",
        false => "CLAUDE.md",
    });
    match first.exists() {
        true => first,
        false => folder.join("AGENTS.md"),
    }
}

/// How a rule for `question` begins: what finds an older answer to the same question.
fn head_of(question: &str) -> String {
    // Allocated: the question on one line, once per gesture.
    let q = question.split_whitespace().collect::<Vec<_>>().join(" ");
    // Allocated: the head, once per gesture.
    format!("- When asked \"{q}\":")
}

/// The rule for `question` answered `answer`, on one line (the user's words never cut).
pub fn line(question: &str, answer: &str) -> String {
    // Allocated: the answer on one line, once per gesture.
    let answer = answer.split_whitespace().collect::<Vec<_>>().join(" ");
    let end = match answer.ends_with(['.', '!', '?']) {
        true => "",
        false => ".",
    };
    // Allocated: the line, once per gesture.
    format!("{} {answer}{end}", head_of(question))
}

/// A line of the file: its start, its text (without its end), its end's bytes, and whether it
/// is code (in a fence, or indented as code).
struct Line<'a> {
    start: usize,
    text: &'a str,
    eol: &'a str,
    code: bool,
}

/// The lines of `text`, a byte order mark left out of the first.
fn lines_of(text: &str) -> Vec<Line<'_>> {
    // The opening fence: its character and its length.
    let mut fence: Option<(char, usize)> = None;
    // Borrowed: the file's lines, read once per gesture.
    let mut out = Vec::new();
    let mut start = 0;
    while start < text.len() {
        let end = text[start..]
            .find('\n')
            .map_or(text.len(), |k| start + k + 1);
        let raw = &text[start..end];
        let (body, eol) = match raw.strip_suffix("\r\n") {
            Some(b) => (b, "\r\n"),
            None => match raw.strip_suffix('\n') {
                Some(b) => (b, "\n"),
                None => (raw, ""),
            },
        };
        // A byte order mark is no part of the first line's text: its start is past it.
        let bom = match start == 0 && body.starts_with('\u{feff}') {
            true => '\u{feff}'.len_utf8(),
            false => 0,
        };
        let shown = &body[bom..];
        let indent = shown.len() - shown.trim_start_matches(' ').len();
        let t = shown.trim_start();
        let mark = ['`', '~']
            .into_iter()
            .map(|c| (c, t.chars().take_while(|&x| x == c).count()))
            .find(|&(_, n)| n >= 3);
        let code = match (fence, mark) {
            // A closing fence: the same character, at least as long, and nothing after it.
            (Some((c, n)), Some((m, k))) if c == m && k >= n && t[k..].trim().is_empty() => {
                fence = None;
                true
            }
            (Some(_), _) => true,
            (None, Some((c, n))) if indent < 4 => {
                fence = Some((c, n));
                true
            }
            _ => indent >= 4 && !t.is_empty(),
        };
        out.push(Line {
            start: start + bom,
            text: shown,
            eol,
            code,
        });
        start = end;
    }
    out
}

/// A heading's level (None: not a heading): one to six `#`, then a space, at most three
/// spaces in.
fn heading_level(line: &Line<'_>) -> Option<usize> {
    if line.code {
        return None;
    }
    let t = line.text.trim_start_matches(' ');
    if line.text.len() - t.len() > 3 {
        return None;
    }
    let level = t.bytes().take_while(|&b| b == b'#').count();
    let after = t.as_bytes().get(level);
    ((1..=6).contains(&level) && after.is_none_or(|b| *b == b' ' || *b == b'\t')).then_some(level)
}

/// Whether `line` is a heading named "Decisions", and its level.
fn decisions_heading(line: &Line<'_>) -> Option<usize> {
    let level = heading_level(line)?;
    let name = line.text.trim()[level..]
        .trim()
        .trim_end_matches('#')
        .trim();
    name.eq_ignore_ascii_case("decisions").then_some(level)
}

/// The line end the file uses near `k` (its line's, else the one before, else "\n").
fn eol_near(lines: &[Line<'_>], k: usize) -> &'static str {
    let found = lines[..=k.min(lines.len().saturating_sub(1))]
        .iter()
        .rev()
        .map(|l| l.eol)
        .find(|e| !e.is_empty());
    match found {
        Some("\r\n") => "\r\n",
        _ => "\n",
    }
}

/// Writes `line` in `path` under its "Decisions" section, or in place of an older answer to the
/// same question (`head`).
fn write_in(path: &Path, line: &str, head: &str) -> Result<Rule, Refused> {
    let io = |path: &Path, e: std::io::Error| Refused::Io {
        file: file_name(path),
        why: words_of(&e),
    };
    // A link (a `CLAUDE.md` that names `AGENTS.md`) is followed: the file it names is written,
    // never the link replaced by a file.
    let path = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let (text, made_file) = match std::fs::read(&path) {
        Ok(bytes) => match String::from_utf8(bytes) {
            Ok(text) => (text, false),
            Err(_) => {
                return Err(Refused::NotText {
                    file: file_name(&path),
                });
            }
        },
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => (String::new(), true),
        Err(e) => return Err(io(&path, e)),
    };
    let lines = lines_of(&text);
    // An older answer to the same question, anywhere outside code: replaced in its place.
    let older = lines
        .iter()
        .position(|l| !l.code && l.text.trim_start().starts_with(head));
    let (at, inserted, replaced) = match older {
        Some(k) if lines[k].text.trim() == line => {
            return Err(Refused::There {
                file: file_name(&path),
            });
        }
        Some(k) => {
            // Owned: the older line, put back by the undo; the new one in its place.
            let old = lines[k].text.to_string();
            (lines[k].start, line.to_string(), Some(old))
        }
        None => match lines
            .iter()
            .position(|l| l.start < READ && decisions_heading(l).is_some())
        {
            Some(h) => {
                let level = decisions_heading(&lines[h]).unwrap_or(2);
                let end = lines[h + 1..]
                    .iter()
                    .position(|l| heading_level(l).is_some_and(|n| n <= level))
                    .map_or(lines.len(), |k| h + 1 + k);
                let last = (h..end)
                    .rev()
                    .find(|&k| !lines[k].text.trim().is_empty())
                    .unwrap_or(h);
                let eol = eol_near(&lines, last);
                let after = &lines[last];
                let at = after.start + after.text.len() + after.eol.len();
                // Allocated: the bytes written, once per gesture.
                let inserted = match (after.eol.is_empty(), last == h) {
                    // The file ends on this line, without a line end.
                    (true, true) => format!("{eol}{eol}{line}"),
                    (true, false) => format!("{eol}{line}"),
                    (false, true) => format!("{eol}{line}{eol}"),
                    (false, false) => format!("{line}{eol}"),
                };
                (at, inserted, None)
            }
            None => top(&lines, line),
        },
    };
    // Allocated: the file's new text, once per gesture.
    let mut written = String::with_capacity(text.len() + inserted.len());
    written.push_str(&text[..at]);
    written.push_str(&inserted);
    let skip = replaced.as_ref().map_or(0, String::len);
    written.push_str(&text[at + skip..]);
    crate::saver::write_atomic(&path, written.as_bytes()).map_err(|e| io(&path, e))?;
    Ok(Rule {
        path,
        // Owned: the rule keeps its line for its undo.
        line: line.to_string(),
        inserted,
        at,
        replaced,
        made_file,
    })
}

/// Where a new "Decisions" section goes, holding `line`, and its bytes: at the top of the file,
/// after its title when it opens with one (a first heading of level one), a blank line around it.
fn top(lines: &[Line<'_>], line: &str) -> (usize, String, Option<String>) {
    let Some(first) = lines.iter().position(|l| !l.text.trim().is_empty()) else {
        // Empty (or blank): the section alone, the blank lines after it kept.
        let at = lines.first().map_or(0, |l| l.start);
        let eol = match lines.is_empty() {
            true => "\n",
            false => eol_near(lines, 0),
        };
        // Allocated: the bytes written, once per gesture.
        return (at, format!("{SECTION}{eol}{eol}{line}{eol}"), None);
    };
    let eol = eol_near(lines, first);
    let title = &lines[first];
    // Allocated: the bytes written, once per gesture.
    match heading_level(title) == Some(1) {
        true => {
            let at = title.start + title.text.len() + title.eol.len();
            let inserted = match title.eol.is_empty() {
                true => format!("{eol}{eol}{SECTION}{eol}{eol}{line}{eol}"),
                false => format!("{eol}{SECTION}{eol}{eol}{line}{eol}"),
            };
            (at, inserted, None)
        }
        false => (
            title.start,
            format!("{SECTION}{eol}{eol}{line}{eol}{eol}"),
            None,
        ),
    }
}

/// Writes `line`, the rule for `question`, in `path`.
pub fn write(path: &Path, question: &str, line: &str) -> Result<Rule, Refused> {
    let _one = WRITING.lock();
    write_in(path, line, &head_of(question))
}

/// The rule `line` found in `path`, as a write would have made it (an undo takes it out): a
/// gesture sent again to a new host finds what the first one wrote.
pub fn found(path: &Path, line: &str) -> Option<Rule> {
    let _one = WRITING.lock();
    let path = std::fs::canonicalize(path).ok()?;
    let text = std::fs::read_to_string(&path).ok()?;
    let lines = lines_of(&text);
    let l = lines.iter().find(|l| !l.code && l.text.trim() == line)?;
    Some(Rule {
        // Owned: the undo keeps them.
        inserted: format!("{}{}", l.text, l.eol),
        at: l.start,
        line: line.to_string(),
        replaced: None,
        made_file: false,
        path,
    })
}

/// Takes `rule` back out of its file: the bytes it wrote (an older answer back in its place),
/// and the file when it was made for it and holds nothing else. Whether it was there. Only an
/// instructions file is ever touched.
pub fn unwrite(rule: &Rule) -> bool {
    let _one = WRITING.lock();
    let name = file_name(&rule.path);
    if !FILES.contains(&name.as_str()) {
        tracing::warn!(
            "{}: no instructions file, left as it is",
            rule.path.display()
        );
        return false;
    }
    let Ok(text) = std::fs::read_to_string(&rule.path) else {
        return false;
    };
    if rule.made_file && text == rule.inserted {
        return match std::fs::remove_file(&rule.path) {
            Ok(()) => true,
            Err(e) => {
                tracing::warn!("{}: {e}", rule.path.display());
                false
            }
        };
    }
    // Where its bytes are: where they were written, else wherever they are now (the user
    // edited above them), else its line alone.
    let ins = rule.inserted.as_str();
    let at = match text.get(rule.at..rule.at + ins.len()) {
        Some(s) if s == ins => Some((rule.at, ins.len())),
        _ => text.find(ins).map(|k| (k, ins.len())),
    };
    let at = at.or_else(|| {
        let lines = lines_of(&text);
        let l = lines
            .iter()
            .find(|l| !l.code && l.text.trim() == rule.line)?;
        Some((l.start, l.text.len() + l.eol.len()))
    });
    let Some((at, len)) = at else {
        return false;
    };
    // Allocated: the file's text as it was, once per undo.
    let mut written = String::with_capacity(text.len());
    written.push_str(&text[..at]);
    if let Some(old) = &rule.replaced {
        written.push_str(old);
    }
    written.push_str(&text[at + len..]);
    match crate::saver::write_atomic(&rule.path, written.as_bytes()) {
        Ok(()) => true,
        Err(e) => {
            tracing::warn!("{}: {e}", rule.path.display());
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn in_dir(name: &str, text: Option<&str>) -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        if let Some(text) = text {
            std::fs::write(dir.path().join(name), text).unwrap();
        }
        let path = file_in(dir.path(), name == "AGENTS.override.md");
        (dir, path)
    }

    /// Writes the rule in a file holding `text`, checks what it became, then that the undo gives
    /// it back byte for byte.
    fn round(name: &str, text: &str, question: &str, answer: &str, then: &str) {
        let (_dir, path) = in_dir(name, Some(text));
        let rule = write(&path, question, &line(question, answer)).unwrap();
        assert_eq!(
            std::fs::read_to_string(&rule.path).unwrap(),
            then,
            "{text:?}"
        );
        assert!(unwrite(&rule));
        assert_eq!(std::fs::read_to_string(&rule.path).unwrap(), text);
    }

    /// A rule goes to the file the agent reads (`CLAUDE.md` for Claude Code when there is one,
    /// `AGENTS.override.md` for Codex when there is one, else an `AGENTS.md` made for it); it is
    /// written in the file's own line ends, under its section in the file's first 32 KiB (one
    /// made at the top, after the title, when there is none) or in place of an older answer, and
    /// its undo gives the file back byte for byte.
    #[test]
    fn a_rule_is_written_then_taken_back() {
        let q = "Publish\n the crate?";
        let rule_line = line(q, "Yes, now");
        assert_eq!(rule_line, "- When asked \"Publish the crate?\": Yes, now.");

        // No file: made, with its section; undone, gone.
        let (_dir, path) = in_dir("unused", None);
        assert_eq!(file_name(&path), "AGENTS.md");
        let rule = write(&path, q, &rule_line).unwrap();
        assert!(rule.made_file);
        assert_eq!(
            std::fs::read_to_string(&rule.path).unwrap(),
            format!("## Decisions\n\n{rule_line}\n")
        );
        assert_eq!(
            write(&path, q, &rule_line),
            Err(Refused::There {
                file: "AGENTS.md".into()
            })
        );
        assert!(unwrite(&rule));
        assert!(!rule.path.exists());

        // A CLAUDE.md in CRLF: after the last rule of its section (a fenced look-alike skipped),
        // before the next section.
        round(
            "CLAUDE.md",
            "# Rules\r\n\r\n```\r\n## Decisions\r\n```\r\n\r\n## decisions\r\n\r\n- When asked \"Old?\": No.\r\n\r\n## Tests\r\n",
            q,
            "Yes, now",
            &format!(
                "# Rules\r\n\r\n```\r\n## Decisions\r\n```\r\n\r\n## decisions\r\n\r\n- When asked \"Old?\": No.\r\n{rule_line}\r\n\r\n## Tests\r\n"
            ),
        );
        // No section, no title: one made at the top; mixed line ends left alone.
        round(
            "AGENTS.md",
            "Be brief.\r\nTest.",
            q,
            "Yes, now",
            &format!("## Decisions\r\n\r\n{rule_line}\r\n\r\nBe brief.\r\nTest."),
        );
        // A title first: the section right after it. Codex's own override file is the one.
        round(
            "AGENTS.override.md",
            "# Project\n\nBe brief.\n",
            q,
            "Yes, now",
            &format!("# Project\n\n## Decisions\n\n{rule_line}\n\nBe brief.\n"),
        );
        // A section past what Codex reads: a new one at the top.
        let far = format!("Intro.\n\n{}\n## Decisions\n", "x".repeat(READ));
        round(
            "AGENTS.md",
            &far,
            q,
            "Yes, now",
            &format!("## Decisions\n\n{rule_line}\n\n{far}"),
        );
        // An empty section, and blank lines after it.
        round(
            "AGENTS.md",
            "## Decisions\n\n\n",
            q,
            "Yes, now",
            &format!("## Decisions\n\n{rule_line}\n\n\n"),
        );
        // The same question answered otherwise before: replaced in place, put back by the undo.
        round(
            "AGENTS.md",
            "Intro.\n\n- When asked \"Publish the crate?\": Wait.\n",
            q,
            "Yes, now",
            &format!("Intro.\n\n{rule_line}\n"),
        );
    }

    /// Only an instructions file is ever taken back; a file that is no text is left as it is.
    #[test]
    fn only_instructions_files_are_touched() {
        let (dir, path) = in_dir("unused", None);
        assert_eq!(file_name(&path), "AGENTS.md");
        // Claude Code's file when there is one; Codex's override only for Codex.
        std::fs::write(dir.path().join("CLAUDE.md"), "x").unwrap();
        std::fs::write(dir.path().join("AGENTS.override.md"), "x").unwrap();
        assert_eq!(file_name(&file_in(dir.path(), false)), "CLAUDE.md");
        assert_eq!(file_name(&file_in(dir.path(), true)), "AGENTS.override.md");
        let other = dir.path().join("notes.md");
        std::fs::write(&other, "keep").unwrap();
        let rule = Rule {
            path: other.clone(),
            line: "keep".into(),
            inserted: "keep".into(),
            at: 0,
            replaced: None,
            made_file: true,
        };
        assert!(!unwrite(&rule));
        assert!(other.exists());
        let (_dir, path) = in_dir("AGENTS.md", None);
        std::fs::write(&path, [0xff, 0xfe, 0x00]).unwrap();
        assert!(matches!(
            write(&path, "Q?", "- When asked \"Q?\": A."),
            Err(Refused::NotText { .. })
        ));
    }
}
