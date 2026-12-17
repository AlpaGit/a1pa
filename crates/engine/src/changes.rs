//! What a turn's calls changed in its folders, file by file, read from the calls as they are
//! logged (docs/CONNECTORS.md §6.6: Claude Code's `Edit`, `MultiEdit`, `Write`, `NotebookEdit`
//! with their whole input, Codex's `fileChange` with its diffs, an ACP agent's `edit` with its
//! tool's input): the same for every interface,
//! with no file read and nothing run. A call refused or failed (its result an `error:`) changed
//! nothing; a change made otherwise (a command that writes) is not seen.

use serde_json::Value;

/// What a line of a change is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark {
    Added,
    Removed,
    /// Around the change, as it was (a unified diff's context, an edit's unchanged lines).
    Kept,
}

/// A line of a change (its text without its end).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub mark: Mark,
    pub text: String,
}

/// A file a turn changed, and how, its changes in the order they were made.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FileChange {
    pub path: String,
    pub lines: Vec<Line>,
    pub added: usize,
    pub removed: usize,
}

impl FileChange {
    fn push(&mut self, mark: Mark, text: &str) {
        match mark {
            Mark::Added => self.added += 1,
            Mark::Removed => self.removed += 1,
            Mark::Kept => {}
        }
        // Owned: the change outlives the logged call it is read from.
        self.lines.push(Line {
            mark,
            text: text.to_string(),
        });
    }

    /// `old` replaced by `new` (an edit): the lines they share at both ends kept, the rest
    /// removed then added.
    fn replace(&mut self, old: &str, new: &str) {
        // The lines as lists, to compare them from both ends (an edit's few lines, borrowed).
        let (old, new): (Vec<&str>, Vec<&str>) = (old.lines().collect(), new.lines().collect());
        let head = old.iter().zip(&new).take_while(|(a, b)| a == b).count();
        let tail = old[head..]
            .iter()
            .rev()
            .zip(new[head..].iter().rev())
            .take_while(|(a, b)| a == b)
            .count();
        old[..head].iter().for_each(|l| self.push(Mark::Kept, l));
        old[head..old.len() - tail]
            .iter()
            .for_each(|l| self.push(Mark::Removed, l));
        new[head..new.len() - tail]
            .iter()
            .for_each(|l| self.push(Mark::Added, l));
        old[old.len() - tail..]
            .iter()
            .for_each(|l| self.push(Mark::Kept, l));
    }

    /// A diff as Codex gives it: for a file updated, a unified diff (its headers before the
    /// first hunk skipped); for a file added or deleted (`whole`), its whole text.
    fn diff(&mut self, diff: &str, whole: Option<Mark>) {
        if let Some(mark) = whole {
            diff.lines().for_each(|l| self.push(mark, l));
            return;
        }
        let mut hunks = false;
        for line in diff.lines() {
            if line.starts_with("@@") {
                hunks = true;
                continue;
            }
            if !hunks {
                continue;
            }
            match line.split_at_checked(1) {
                Some(("+", rest)) => self.push(Mark::Added, rest),
                Some(("-", rest)) => self.push(Mark::Removed, rest),
                Some((" ", rest)) => self.push(Mark::Kept, rest),
                // An empty context line, written without its space.
                None => self.push(Mark::Kept, ""),
                // "\ No newline at end of file".
                _ => {}
            }
        }
    }
}

/// The files changed by `calls`, each a logged call (`Name {json}`, its pages joined) and
/// whether it went through, in order; a file changed twice is one entry.
pub fn changes<'a>(calls: impl IntoIterator<Item = (&'a str, bool)>) -> Vec<FileChange> {
    let mut files: Vec<FileChange> = Vec::new();
    for (call, done) in calls {
        if !done {
            continue;
        }
        let Some((name, input)) = parse(call) else {
            continue;
        };
        match name {
            "Edit" => file(&mut files, text(&input, "file_path"))
                .replace(text(&input, "old_string"), text(&input, "new_string")),
            "MultiEdit" => {
                let f = file(&mut files, text(&input, "file_path"));
                for e in input["edits"].as_array().into_iter().flatten() {
                    f.replace(text(e, "old_string"), text(e, "new_string"));
                }
            }
            "Write" | "NotebookEdit" => {
                let (path, body) = if name == "Write" {
                    ("file_path", "content")
                } else {
                    ("notebook_path", "new_source")
                };
                let f = file(&mut files, text(&input, path));
                text(&input, body)
                    .lines()
                    .for_each(|l| f.push(Mark::Added, l));
            }
            // An agent of the Agent Client Protocol logs a change under its kind (`acp::update`),
            // its own tool's input whole: read by the fields such tools name their file, the
            // text replaced and its replacement, or the text written.
            "edit" => agent_edit(&mut files, &input),
            "fileChange" => {
                for c in input["changes"].as_array().into_iter().flatten() {
                    let whole = match c["kind"]["type"].as_str() {
                        Some("add") => Some(Mark::Added),
                        Some("delete") => Some(Mark::Removed),
                        _ => None,
                    };
                    file(&mut files, text(c, "path")).diff(text(c, "diff"), whole);
                }
            }
            _ => {}
        }
    }
    files.retain(|f| !f.path.is_empty() && !f.lines.is_empty());
    files
}

/// The fields an agent's edit tool names its file by, the text it replaces, its replacement,
/// and the text a write puts in the file: as the agents seen in the journals spell them
/// (`edit_file`, `write_file`), and as Claude Code's tools do.
const PATH: &[&str] = &["Path", "path", "file_path"];
const OLD: &[&str] = &["Target", "old_string"];
const NEW: &[&str] = &["Replacement", "new_string"];
const BODY: &[&str] = &["Content", "content"];

/// The first of `keys` that `v` holds as a string (an empty one too: a replacement by nothing).
fn any_text<'v>(v: &'v Value, keys: &[&str]) -> Option<&'v str> {
    keys.iter().find_map(|k| v[*k].as_str())
}

/// An edit of an agent of the Agent Client Protocol: its replacements (one, or a list in
/// `Edits`), else the text it writes, each line added; nothing when it names no file.
fn agent_edit(files: &mut Vec<FileChange>, input: &Value) {
    let path = any_text(input, PATH)
        .filter(|p| !p.is_empty())
        .or_else(|| input["paths"][0].as_str());
    let Some(path) = path else { return };
    let edits = input["Edits"]
        .as_array()
        .map_or(std::slice::from_ref(input), Vec::as_slice);
    let f = file(files, path);
    let mut replaced = false;
    for e in edits {
        let (old, new) = (any_text(e, OLD), any_text(e, NEW));
        if old.is_some() || new.is_some() {
            f.replace(old.unwrap_or_default(), new.unwrap_or_default());
            replaced = true;
        }
    }
    if !replaced && let Some(body) = any_text(input, BODY) {
        body.lines().for_each(|l| f.push(Mark::Added, l));
    }
}

/// The entry of `path` in `files`, added at the end the first time.
fn file<'f>(files: &'f mut Vec<FileChange>, path: &str) -> &'f mut FileChange {
    let at = match files.iter().position(|f| f.path == path) {
        Some(at) => at,
        None => {
            // Owned: the list outlives the call it is read from.
            files.push(FileChange {
                path: path.to_string(),
                ..FileChange::default()
            });
            files.len() - 1
        }
    };
    &mut files[at]
}

/// The string field `k` of `v`, empty when it has none (a call that names no file changes
/// nothing shown: an empty path is dropped).
fn text<'v>(v: &'v Value, k: &str) -> &'v str {
    v[k].as_str().unwrap_or_default()
}

/// A logged call's name and input, when its input is whole JSON.
fn parse(call: &str) -> Option<(&str, Value)> {
    let at = call.find(|c: char| c.is_whitespace() || c == '{')?;
    let input = serde_json::from_str(call[at..].trim_start()).ok()?;
    Some((&call[..at], input))
}

/// Whether a logged result says its call went through: a refusal or a failure is an `error:`
/// (docs/CONNECTORS.md §6.6).
pub fn went_through(result: &str) -> bool {
    !result.starts_with("error:")
}

/// Whether a call's result says the user declined it (the call never ran), as the account CLIs and
/// the agents log it, by its button or by a message (`answered`); any other `error:` is a call
/// that ran and failed.
pub fn declined(result: &str) -> bool {
    result.starts_with("error: User declined")
        || result.starts_with("error: declined")
        || answered(result)
}

/// Whether a call's result says the user declined it by writing a message instead of answering
/// (`alpaa_core::ANSWERED`, docs/CONNECTORS.md §6.3).
pub fn answered(result: &str) -> bool {
    result
        .strip_prefix("error: ")
        .is_some_and(|r| r.starts_with(alpaa_core::ANSWERED))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn marks(f: &FileChange) -> Vec<(Mark, &str)> {
        f.lines.iter().map(|l| (l.mark, l.text.as_str())).collect()
    }

    /// Two files changed by a turn, each once however many edits, in the order made: an edit
    /// keeps what it did not touch, a written file is all added, Codex's patch reads as its
    /// diff says; a refused edit changed nothing.
    #[test]
    fn a_turn_that_changes_two_files_shows_both_and_what_changed() {
        let edit = r#"Edit {"file_path":"src/a.rs","old_string":"fn a() {\n    1\n}","new_string":"fn a() {\n    2\n}"}"#;
        let refused = r#"Edit {"file_path":"src/c.rs","old_string":"x","new_string":"y"}"#;
        let write = r#"Write {"file_path":"src/b.rs","content":"one\ntwo"}"#;
        let again = r#"Edit {"file_path":"src/a.rs","old_string":"a","new_string":"b"}"#;
        let got = changes([(edit, true), (refused, false), (write, true), (again, true)]);
        assert_eq!(got.len(), 2, "{got:?}");
        assert_eq!(got[0].path, "src/a.rs");
        assert_eq!(
            marks(&got[0]),
            [
                (Mark::Kept, "fn a() {"),
                (Mark::Removed, "    1"),
                (Mark::Added, "    2"),
                (Mark::Kept, "}"),
                (Mark::Removed, "a"),
                (Mark::Added, "b"),
            ]
        );
        assert_eq!((got[0].added, got[0].removed), (2, 2));
        assert_eq!(got[1].path, "src/b.rs");
        assert_eq!((got[1].added, got[1].removed), (2, 0));

        // A removed SQL comment and an added `++x` are lines, not headers; an empty context line
        // is kept; an added file's text is its text, whatever it looks like.
        let patch = r#"fileChange {"changes":[{"path":"lib.rs","kind":{"type":"update","move_path":null},"diff":"--- a/lib.rs\n+++ b/lib.rs\n@@ -1,4 +1,4 @@\n keep\n-old\n--- note\n+new\n+++x\n\n"},{"path":"gone.rs","kind":{"type":"delete"},"diff":"bye\n"},{"path":"a.patch","kind":{"type":"add"},"diff":"@@ -1 +1 @@\n"}]}"#;
        let got = changes([(patch, true)]);
        assert_eq!(
            marks(&got[0]),
            [
                (Mark::Kept, "keep"),
                (Mark::Removed, "old"),
                (Mark::Removed, "-- note"),
                (Mark::Added, "new"),
                (Mark::Added, "++x"),
                (Mark::Kept, ""),
            ]
        );
        assert_eq!(marks(&got[1]), [(Mark::Removed, "bye")]);
        assert_eq!(marks(&got[2]), [(Mark::Added, "@@ -1 +1 @@")]);
    }

    /// An agent of the Agent Client Protocol's edits, as it logs them: one replacement, a list
    /// of them, a whole file written; an edit that names no file shows nothing.
    #[test]
    fn an_agents_edits_show_what_they_changed() {
        let one = r#"edit {"title":"File a.rs","tool":"edit_file","Path":"D:\\w\\a.rs","Target":"x = 1","Replacement":"x = 2","paths":["D:\\w\\a.rs"]}"#;
        let many = r#"edit {"tool":"edit_file","Edits":[{"Target":"a","Replacement":"b"},{"Target":"gone","Replacement":""}],"Path":"b.rs"}"#;
        let write =
            r#"edit {"tool":"write_file","Content":"one\ntwo","Overwrite":true,"Path":"c.rs"}"#;
        let nameless = r#"edit {"title":"Edit"}"#;
        let got = changes([(one, true), (many, true), (write, true), (nameless, true)]);
        assert_eq!(got.len(), 3, "{got:?}");
        assert_eq!(got[0].path, "D:\\w\\a.rs");
        assert_eq!(
            marks(&got[0]),
            [(Mark::Removed, "x = 1"), (Mark::Added, "x = 2")]
        );
        assert_eq!(
            marks(&got[1]),
            [
                (Mark::Removed, "a"),
                (Mark::Added, "b"),
                (Mark::Removed, "gone")
            ]
        );
        assert_eq!(marks(&got[2]), [(Mark::Added, "one"), (Mark::Added, "two")]);
    }

    #[test]
    fn a_turn_without_a_change_shows_nothing() {
        let read = r#"Read {"file_path":"src/a.rs"}"#;
        let run = r#"Bash {"command":"cargo test"}"#;
        assert!(changes([(read, true), (run, true)]).is_empty());
        assert!(!went_through("error: User declined tool execution."));
        assert!(went_through("The file src/a.rs has been updated."));
    }
}
