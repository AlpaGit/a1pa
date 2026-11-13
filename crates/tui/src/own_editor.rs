//! A long draft written in the user's own editor (Alt+E, the palette): the terminal is lent to
//! it, the draft goes into a file of the data folder, the editor opens it, and what it leaves
//! there comes back into the composer once it closes (AGENTS.md §3: nothing typed is lost). The
//! editor is `$VISUAL`, else `$EDITOR`, else git's (`core.editor`), else one the system has
//! (Notepad on Windows, nano, vi). One that does not start leaves the draft as it was; one that
//! comes back at once with the file as it was (it opened it in a window it already had) keeps the
//! file open, and Alt+E takes its text once saved.

use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use crossterm::cursor::MoveToColumn;
use crossterm::terminal::{Clear, ClearType};

use crate::texts;

/// What the screen's loop is asked to do with the user's editor (`App::outside`).
#[derive(Debug, PartialEq, Eq)]
pub enum Ask {
    /// Write the draft of conversation `id` there (its text read right before, nothing typed
    /// after Alt+E lost).
    Edit(String),
    /// Take the text the editor left in `path`, kept open for conversation `id`.
    Take(String, PathBuf),
}

/// What came back from the editor.
#[derive(Debug, PartialEq, Eq)]
pub enum Back {
    /// Its text, the draft from now on; `failed`: it closed on a failure, having written it.
    Text { text: String, failed: bool },
    /// It came back at once with the file as it was: kept at this path, open there.
    Open(PathBuf),
}

/// Why an editor brought nothing back: said under the composer, the draft as it was.
#[derive(Debug, PartialEq, Eq)]
pub enum Miss {
    /// The draft's file could not be written (the system's words).
    Unwritten(String),
    /// The editor did not start: its program, and the system's words.
    Unstarted(String, String),
    /// It closed on a failure, the file as it was.
    Failed,
    /// What it left could not be read back (the system's words), or is not text it can read
    /// (kept at this path).
    Unread(String),
    Unknown(PathBuf),
}

impl Miss {
    /// The line under the composer. Allocated: the line's words.
    pub fn said(&self) -> String {
        match self {
            Miss::Unwritten(why) => texts::own_editor_unwritten().replace("{why}", why),
            Miss::Unstarted(program, why) => texts::own_editor_unstarted()
                .replace("{program}", program)
                .replace("{why}", why),
            Miss::Failed => texts::own_editor_failed().to_string(),
            Miss::Unread(why) => texts::own_editor_unread().replace("{why}", why),
            Miss::Unknown(at) => {
                texts::own_editor_unknown().replace("{path}", &at.display().to_string())
            }
        }
    }
}

/// An editor's command: its program and its arguments (the file goes last).
#[derive(Debug, PartialEq, Eq)]
pub struct Cmd {
    pub program: String,
    pub args: Vec<String>,
}

/// The editor a draft opens in: the first of `named` (`$VISUAL`, `$EDITOR`, git's `core.editor`)
/// that says one, split as a shell splits a command; else Notepad on Windows, nano where `has`
/// finds it, vi.
pub fn command(named: &[Option<&str>], windows: bool, has: impl Fn(&str) -> bool) -> Cmd {
    for words in named.iter().flatten().map(|c| split(c)) {
        let mut words = words.into_iter();
        if let Some(program) = words.next() {
            return Cmd {
                program,
                args: words.collect(),
            };
        }
    }
    let program = match () {
        _ if windows => "notepad",
        _ if has("nano") => "nano",
        _ => "vi",
    };
    Cmd {
        // Owned: the command's program.
        program: program.to_string(),
        args: Vec::new(),
    }
}

/// A command's words as a shell splits them: spaces apart, quotes (double or single) holding a
/// word with its spaces (a program under `Program Files`). Allocated: the words.
fn split(command: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut word = String::new();
    // A quote opened and not closed yet, and whether the word holds anything (`""` is a word).
    let mut open: Option<char> = None;
    let mut any = false;
    for c in command.chars() {
        match (open, c) {
            (Some(q), c) if c == q => open = None,
            (Some(_), c) => word.push(c),
            (None, '"' | '\'') => {
                open = Some(c);
                any = true;
            }
            (None, c) if c.is_whitespace() => {
                if any || !word.is_empty() {
                    words.push(std::mem::take(&mut word));
                    any = false;
                }
            }
            (None, c) => word.push(c),
        }
    }
    if any || !word.is_empty() {
        words.push(word);
    }
    words
}

/// git's editor (`core.editor`), as the user set it, if git is there. Allocated: its words.
pub fn git_editor() -> Option<String> {
    let git = alpaa_engine::find_program("git")?;
    let out = Command::new(git)
        .args(["config", "--get", "core.editor"])
        .output()
        .ok()?;
    let said = String::from_utf8(out.stdout).ok()?;
    let said = said.trim();
    (out.status.success() && !said.is_empty()).then(|| said.to_string())
}

/// The folder where drafts are written for the editor: in the data folder.
fn folder(data: &Path) -> PathBuf {
    // Owned: the path, joined once per edit.
    data.join("edit")
}

/// Where the draft of conversation `id` is written for the editor, at `ms` (since the epoch): a
/// file of its own per edit, gone once its text came back.
pub fn file(data: &Path, id: &str, ms: i64) -> PathBuf {
    // Owned: the path, joined once per edit.
    folder(data).join(format!("{id}-{ms}.md"))
}

/// What an edit of conversation `id` that never came back left (a crash while its editor was
/// open), the latest one, taken out of the folder: the next edit opens with it, what the user
/// saved there is never lost.
pub fn left(data: &Path, id: &str) -> Option<String> {
    // Allocated: the start of the files' names, the files found.
    let start = format!("{id}-");
    let mut found: Vec<(i64, PathBuf)> = std::fs::read_dir(folder(data))
        .ok()?
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().into_string().ok()?;
            let ms = name
                .strip_prefix(&start)?
                .strip_suffix(".md")?
                .parse()
                .ok()?;
            Some((ms, e.path()))
        })
        .collect();
    found.sort();
    let text = found
        .last()
        .and_then(|(_, p)| std::fs::read(p).ok())
        .and_then(|b| decode(&b));
    for (_, p) in &found {
        let _ = std::fs::remove_file(p);
    }
    text
}

/// Runs the user's editor on the draft `text` of conversation `id` (or what a crash left of an
/// edit of it), the terminal lent to it while it is open (`term::lend`), a line saying a1pa waits
/// (for an editor in a window of its own); then takes the terminal back. What the editor left,
/// and whether the terminal could be taken back (the caller draws it anew).
pub fn run(
    data: &Path,
    id: &str,
    text: &str,
    inline: bool,
) -> (Result<Back, Miss>, io::Result<()>) {
    let mut out = io::stdout();
    crate::term::lend();
    // Owned: what the editor opens, the draft unless a crash left an edit of it.
    let given = left(data, id).unwrap_or_else(|| text.to_string());
    // Allocated: the settings that name the editor, read once per edit.
    let var = |name: &str| std::env::var(name).ok().filter(|v| !v.trim().is_empty());
    let (visual, editor) = (var("VISUAL"), var("EDITOR"));
    let git = match (&visual, &editor) {
        (None, None) => git_editor(),
        _ => None,
    };
    let named = [visual.as_deref(), editor.as_deref(), git.as_deref()];
    let cmd = command(&named, cfg!(windows), |p| {
        alpaa_engine::find_program(p).is_some()
    });
    let _ = write!(out, "{}", texts::own_editor_waiting()).and_then(|_| out.flush());
    let at = file(data, id, chrono::Utc::now().timestamp_millis());
    let back = edit(&at, &given, &cmd);
    let _ = crossterm::execute!(out, MoveToColumn(0), Clear(ClearType::CurrentLine));
    (back, crate::term::take_back(inline))
}

/// An editor that comes back sooner than this with the file as it was opened it elsewhere (a
/// window it already had): the file stays open there.
const AT_ONCE: Duration = Duration::from_secs(2);

/// Writes `text` to `at`, runs `cmd` on it (the terminal lent to it), then reads back what the
/// editor left: the new draft. The file goes once its text came back.
pub fn edit(at: &Path, text: &str, cmd: &Cmd) -> Result<Back, Miss> {
    let written = at
        .parent()
        .map_or(Ok(()), std::fs::create_dir_all)
        .and_then(|_| std::fs::write(at, text));
    if let Err(e) = written {
        // Allocated: the system's words, for the line.
        return Err(Miss::Unwritten(e.to_string()));
    }
    let started = Instant::now();
    // As a shell finds it: a name on the PATH, a script with its extension (`code.cmd`), which
    // the standard library starts through the command interpreter. Owned: the program to start.
    let found =
        alpaa_engine::find_program(&cmd.program).unwrap_or_else(|| PathBuf::from(&cmd.program));
    let status = Command::new(found).args(&cmd.args).arg(at).status();
    let ok = match status {
        Err(e) => {
            let _ = std::fs::remove_file(at);
            // Allocated: the program's name and the system's words, for the line.
            return Err(Miss::Unstarted(cmd.program.clone(), e.to_string()));
        }
        Ok(s) => s.success(),
    };
    let bytes = match std::fs::read(at) {
        Ok(b) => b,
        // Allocated: the system's words, for the line.
        Err(e) => return Err(Miss::Unread(e.to_string())),
    };
    let same = bytes == text.as_bytes();
    match (ok, same) {
        // Back at once with nothing written: open in a window it already had.
        (true, true) if started.elapsed() < AT_ONCE => return Ok(Back::Open(at.to_path_buf())),
        (false, true) => {
            let _ = std::fs::remove_file(at);
            return Err(Miss::Failed);
        }
        _ => {}
    }
    taken(at, &bytes, text, !ok)
}

/// The text the editor left in `at`, kept open, once the user says it is saved (Alt+E): the
/// draft from now on. `text`: the draft it was opened with.
pub fn take(at: &Path, text: &str) -> Result<Back, Miss> {
    match std::fs::read(at) {
        Ok(bytes) => taken(at, &bytes, text, false),
        // Allocated: the system's words, for the line.
        Err(e) => Err(Miss::Unread(e.to_string())),
    }
}

/// `bytes` read from `at` as the new draft (`text`: the draft the editor was given), the file
/// gone; or kept, said with its path, when they are no text it can read.
fn taken(at: &Path, bytes: &[u8], text: &str, failed: bool) -> Result<Back, Miss> {
    let Some(read) = decode(bytes) else {
        return Err(Miss::Unknown(at.to_path_buf()));
    };
    let _ = std::fs::remove_file(at);
    Ok(Back::Text {
        text: clean(read, text),
        failed,
    })
}

/// A file's bytes as text: UTF-8 (its byte order mark left out), or UTF-16 with its mark; None
/// for anything else (no character is ever guessed). Allocated: the text.
fn decode(bytes: &[u8]) -> Option<String> {
    let units = |be: bool| {
        bytes[2..]
            .chunks_exact(2)
            .map(|c| match be {
                true => u16::from_be_bytes([c[0], c[1]]),
                false => u16::from_le_bytes([c[0], c[1]]),
            })
            .collect::<Vec<u16>>()
    };
    match bytes {
        [0xEF, 0xBB, 0xBF, rest @ ..] => String::from_utf8(rest.to_vec()).ok(),
        [0xFF, 0xFE, ..] => String::from_utf16(&units(false)).ok(),
        [0xFE, 0xFF, ..] => String::from_utf16(&units(true)).ok(),
        _ => String::from_utf8(bytes.to_vec()).ok(),
    }
}

/// The editor's text as the composer holds text: its line ends as `\n`, and the line end an
/// editor puts at the end of a file left out, unless the draft it was given ended with one.
/// Allocated: the text, once.
fn clean(read: String, given: &str) -> String {
    let mut text = match read.contains('\r') {
        true => read.replace("\r\n", "\n").replace('\r', "\n"),
        false => read,
    };
    if !given.ends_with('\n') && text.ends_with('\n') {
        text.pop();
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_editor_is_the_users_else_one_the_system_has() {
        let none = |_: &str| false;
        let cmd = |p: &str, a: &[&str]| Cmd {
            program: p.into(),
            args: a.iter().map(|s| s.to_string()).collect(),
        };
        assert_eq!(
            command(&[Some("code --wait"), Some("vim")], false, none),
            cmd("code", &["--wait"])
        );
        assert_eq!(
            command(&[Some("  "), None, Some("vim")], false, none),
            cmd("vim", &[])
        );
        assert_eq!(
            command(
                &[Some(
                    r#""C:\Program Files\Notepad++\notepad++.exe" -multiInst"#
                )],
                true,
                none
            ),
            cmd(r"C:\Program Files\Notepad++\notepad++.exe", &["-multiInst"])
        );
        assert_eq!(command(&[None], true, none), cmd("notepad", &[]));
        assert_eq!(command(&[], false, |p| p == "nano"), cmd("nano", &[]));
        assert_eq!(command(&[], false, none), cmd("vi", &[]));
    }

    #[test]
    fn the_text_comes_back_as_the_composer_holds_text() {
        assert_eq!(clean("one\r\ntwo\r\n".into(), "one"), "one\ntwo");
        assert_eq!(
            clean("kept\n".into(), "kept\n"),
            "kept\n",
            "its own line end"
        );
        assert_eq!(decode(b"\xEF\xBB\xBF/model"), Some("/model".into()));
        assert_eq!(decode(b"\xFF\xFEh\0\xE9\0"), Some("h\u{e9}".into()));
        assert_eq!(decode(b"caf\xE9"), None, "never a guessed character");
    }

    /// An editor that writes `words` into the file it is given: a script of its own.
    fn writing(dir: &Path, words: &str, code: i32) -> Cmd {
        let (name, script) = if cfg!(windows) {
            (
                "ed.cmd",
                format!("@echo {words}>\"%~1\"\r\n@exit /b {code}\r\n"),
            )
        } else {
            ("ed.sh", format!("echo {words} > \"$1\"\nexit {code}\n"))
        };
        let path = dir.join(name);
        std::fs::write(&path, script).unwrap();
        if cfg!(windows) {
            Cmd {
                program: path.display().to_string(),
                args: vec![],
            }
        } else {
            Cmd {
                program: "sh".into(),
                args: vec![path.display().to_string()],
            }
        }
    }

    #[test]
    fn the_draft_comes_back_as_the_editor_left_it_and_nothing_is_lost() {
        let dir = tempfile::tempdir().unwrap();
        let at = file(dir.path(), "c1", 1);
        let back = edit(&at, "first words", &writing(dir.path(), "rewritten", 0));
        assert_eq!(
            back,
            Ok(Back::Text {
                text: "rewritten".into(),
                failed: false
            })
        );
        assert!(!at.exists(), "the file goes once read");
        // Closed on a failure, having written: its text all the same, said as such.
        let back = edit(&at, "first words", &writing(dir.path(), "saved", 3));
        assert_eq!(
            back,
            Ok(Back::Text {
                text: "saved".into(),
                failed: true
            })
        );
        // Back at once, the file as it was: kept open, taken once saved.
        let quick = if cfg!(windows) {
            Cmd {
                program: "cmd".into(),
                args: vec!["/C".into(), "rem".into()],
            }
        } else {
            Cmd {
                program: "true".into(),
                args: vec![],
            }
        };
        assert_eq!(edit(&at, "kept", &quick), Ok(Back::Open(at.clone())));
        std::fs::write(&at, "kept, then saved\n").unwrap();
        assert_eq!(
            take(&at, "kept"),
            Ok(Back::Text {
                text: "kept, then saved".into(),
                failed: false
            })
        );
        // A program that is not there: said with its name.
        let missing = Cmd {
            program: "no-such-editor-a1pa".into(),
            args: vec![],
        };
        match edit(&at, "kept", &missing) {
            Err(Miss::Unstarted(program, _)) => assert_eq!(program, "no-such-editor-a1pa"),
            other => panic!("{other:?}"),
        }
        // What a crash left: the next edit opens with it.
        std::fs::write(file(dir.path(), "c2", 5), "saved before the crash").unwrap();
        std::fs::write(file(dir.path(), "c2", 9), "saved last").unwrap();
        assert_eq!(left(dir.path(), "c2").as_deref(), Some("saved last"));
        assert_eq!(left(dir.path(), "c2"), None, "taken once");
    }
}
