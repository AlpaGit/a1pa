//! Which conversation left a heavy entry: one that works in the repository and one of whose calls
//! names it, read from its journal's end back (`PAGES` at most per conversation, the `CONVS` it
//! worked in most recently). The earliest such call wins: the one closest to its making. Never a
//! guess from the time the entry changed: no call that names it, no name (AGENTS.md §9).

use std::path::Path;
use std::sync::Arc;

use alpaa_core::Kind;

use crate::Inner;
use crate::search::read::Reader;

use super::Heavy;

/// The pages of a journal read back from its end, at most, per conversation.
const PAGES: u64 = 10_000;
/// The conversations read at most, the most recently active first.
const CONVS: usize = 12;

/// How a call names an entry: its path from the repository's root, or with the root before it,
/// as written on any system (with `/`, with `\`, and with `\` escaped as JSON writes it). A name
/// with no dot at the root ("run", "core") is a word as much as a path: from the root, it names
/// the entry only with `./` (or `.\`) before it or, a folder, a separator after it. A file is
/// never named by a path that goes on past it (`core/src/lib.rs` is no file `core`). The path
/// from the root starts the path it is in: `~/.cache/pip` is no `.cache/`.
pub(super) struct Needle {
    /// Each form, and whether it is the path from the root.
    forms: Vec<(String, bool)>,
    /// A name with no dot at the root (see the type).
    bare: bool,
    /// The entry is a folder: a path may go on inside it.
    folder: bool,
}

impl Needle {
    pub(super) fn of(root: &Path, path: &str) -> Needle {
        let rel = path.trim_end_matches('/');
        let name = rel.rsplit('/').next().unwrap_or(rel);
        let whole = root.to_string_lossy();
        let whole = whole.trim_end_matches(['/', '\\']);
        // Owned: the forms, once per entry looked for; a form written twice is kept once.
        let mut forms: Vec<(String, bool)> = Vec::with_capacity(6);
        for (full, relative) in [(rel.to_string(), true), (format!("{whole}/{rel}"), false)] {
            for form in [
                full.replace('\\', "/"),
                full.replace('/', "\\"),
                full.replace(['/', '\\'], "\\\\"),
            ] {
                if !forms.iter().any(|(f, _)| *f == form) {
                    forms.push((form, relative));
                }
            }
        }
        Needle {
            forms,
            bare: !rel.contains('/') && !name.contains('.'),
            folder: path.ends_with('/'),
        }
    }

    /// Whether `text` names the entry, as a whole path (never inside a longer name, never the
    /// end of another path).
    pub(super) fn in_text(&self, text: &str) -> bool {
        const BEFORE: &[char] = &['"', '\'', '`', '=', '(', '[', '{', ',', '<', '>', '|'];
        const AFTER: &[char] = &[
            '"', '\'', '`', ')', ']', '}', ',', ';', ':', '<', '>', '|', '&',
        ];
        self.forms.iter().any(|(form, relative)| {
            text.match_indices(form.as_str()).any(|(at, _)| {
                // `./run/` names `run/` too, and so does `.\run` (escaped as JSON writes it too).
                let head = &text[..at];
                let dotted = ["./", ".\\\\", ".\\"]
                    .iter()
                    .find_map(|d| head.strip_suffix(d));
                let head = dotted.unwrap_or(&text[..at]);
                let before = head.chars().next_back();
                let rest = &text[at + form.len()..];
                let left = before.is_none_or(|c| c.is_whitespace() || BEFORE.contains(&c));
                // After a `\`: a JSON escape (`\n`, `\"`, `\t`, `\u`...) ends the path, a `\`
                // doubled as JSON writes one is a separator, and so is a `\` before anything
                // else (a path written plainly on Windows).
                let mut after = rest.chars();
                let (separator, end) = match (after.next(), after.next()) {
                    (None, _) => (false, true),
                    (Some('/'), _) => (true, false),
                    (Some('\\'), Some('\\')) => (true, false),
                    (Some('\\'), Some('n' | 'r' | 't' | '"' | 'u' | 'b' | 'f')) => (false, true),
                    (Some('\\'), _) => (true, false),
                    (Some(c), _) => (false, c.is_whitespace() || AFTER.contains(&c)),
                };
                let word = *relative && self.bare && dotted.is_none();
                left && ((separator && self.folder) || (end && !word))
            })
        })
    }
}

/// For each of `rows` (paths from `root`), the conversation one of whose calls names it.
pub(super) async fn names(inner: &Arc<Inner>, root: &Path, rows: &[&Heavy]) -> Vec<Option<String>> {
    // Owned: the answer, one place per row.
    let mut by: Vec<Option<String>> = vec![None; rows.len()];
    if rows.is_empty() {
        return by;
    }
    // The conversations that work in the repository, the most recent first; their ids copied
    // out of the list's lock.
    let mut convs: Vec<(i64, String)> = inner
        .convs
        .lock()
        .iter()
        // Only those that work in the repository: one whose folder holds it (the home folder, a
        // drive) works in every repository under it.
        .filter(|m| m.trashed.is_none() && m.folders.iter().any(|f| f.starts_with(root)))
        .map(|m| (m.updated, m.id.clone()))
        .collect();
    convs.sort_by_key(|c| std::cmp::Reverse(c.0));
    convs.truncate(CONVS);
    // Shared with each journal's read, off the runtime's threads.
    let needles: Arc<Vec<Needle>> =
        Arc::new(rows.iter().map(|h| Needle::of(root, &h.path)).collect());
    // The date of the earliest call found for each row: one number per row.
    let mut when = vec![i64::MAX; rows.len()];
    for (_, id) in convs {
        let needles = Arc::clone(&needles);
        let Some(found) =
            crate::search::read::with(inner, &id, false, move |r| earliest(r, &needles)).await
        else {
            continue;
        };
        for (k, date) in found.into_iter().enumerate() {
            if let Some(date) = date
                && date < when[k]
            {
                when[k] = date;
                // Cloned: the row keeps the conversation's id.
                by[k] = Some(id.clone());
            }
        }
    }
    by
}

/// For each needle, the date of the earliest call that names it, among a journal's last
/// `PAGES` pages.
fn earliest(r: &Reader, needles: &[Needle]) -> Vec<Option<i64>> {
    // One date per needle, the read's answer.
    let mut first = vec![None; needles.len()];
    let count = r.count();
    for i in (count.saturating_sub(PAGES)..count).rev() {
        let Ok(Some(page)) = r.page(i) else {
            continue;
        };
        if page.kind != Kind::Tool {
            continue;
        }
        for (k, needle) in needles.iter().enumerate() {
            if needle.in_text(&page.text) {
                first[k] = Some(page.date);
            }
        }
    }
    first
}
