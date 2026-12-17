//! `@` at the start of a word (`alpaa_engine::plus::mention`): the list above the field of the
//! files of the conversation's folders found by what follows it (`alpaa_engine::plus::files`,
//! read on the host), then of the other conversations, the most recent first (the arrows up and
//! down move in it, Tab or Enter picks, Escape puts it away while the field keeps its words). A
//! file picked is named in the field (`@src/main.rs`, a range typed in the word kept:
//! `@src/main.rs#20-45`) and, unless a coding agent works in the folders (it reads the file
//! itself, by a path it resolves), joins the draft as a text file named by its path. A
//! conversation picked is named (`@Title`) and its short excerpt joins the draft as a text file, as
//! the palette's context does (`read_context`).
//!
//! The offer is read after each key or paste, never on a drawing: its rows stay where they are
//! while another conversation moves up the list. The files are asked of the host when the path
//! after the `@` under the cursor changes; the last answer shows meanwhile only while it answers
//! the start of what is typed (`files::answers`), and an answer for another path is dropped.
//! When files arrive, the line chosen stays on what it was.

use std::ops::Range;

use alpaa_engine::plus::context::Shape;
use alpaa_engine::plus::files::{self, Offered};
use alpaa_engine::plus::mention::{self, offered, written};
use crossterm::event::{KeyCode, KeyEvent};

use super::*;

/// The list's state for the field shown.
#[derive(Default)]
pub struct Mention {
    /// The line chosen.
    pub sel: usize,
    /// The field's words when Escape (or a pick) put the list away: it stays away while they do.
    hidden: Option<String>,
    /// The offer as last read, and the field it was read for.
    kept: Option<Kept>,
    /// The files found, as last read: for which conversation and which path typed.
    files: Option<(String, String, Offered)>,
    /// The conversation and the path the files were last asked for: a key that keeps them asks
    /// nothing again, and an answer for another is dropped.
    asked: Option<(String, String)>,
}

/// An offer and its field: shown only while the field is still as it was.
struct Kept {
    conv: Option<String>,
    text: String,
    cursor: usize,
    found: Option<Found>,
}

/// What the list offers: the bytes of the field a pick replaces, the files found (by their path,
/// and as a coding agent's pick writes them) over the conversations found (by id and title), the
/// word after the `@` (its range included), and whether a coding agent reads the files itself.
pub struct Found {
    pub replaced: Range<usize>,
    /// Where the word after the `@` ends: a file replaces only it, never a title written whole.
    word_end: usize,
    pub files: Vec<(String, String)>,
    pub rows: Vec<(String, String)>,
    word: String,
    agent: bool,
}

impl Found {
    /// Its lines, the files first.
    pub fn lines(&self) -> usize {
        self.files.len() + self.rows.len()
    }

    /// What line `k` stands for: a file's path or a conversation's id.
    fn key(&self, k: usize) -> Option<&str> {
        match self.files.get(k) {
            Some((path, _)) => Some(path),
            None => self
                .rows
                .get(k - self.files.len())
                .map(|(id, _)| id.as_str()),
        }
    }
}

impl<P: Port> App<P> {
    /// The list for the field shown, while its cursor types after an `@` (as last read).
    pub fn mention_list(&self) -> Option<&Found> {
        // In a room, `@` names a member by its short name: the field keeps it as typed.
        if self.in_room() {
            return None;
        }
        let c = self.composer()?;
        let k = self.mention.kept.as_ref()?;
        let same = k.text == c.text && k.cursor == c.cursor && k.conv == self.current;
        if !same || self.mention.hidden.as_deref() == Some(c.text.as_str()) {
            return None;
        }
        k.found.as_ref()
    }

    /// The offer read again for the field as it is now, if it changed: after a key or a paste.
    pub(super) fn mention_refresh(&mut self) {
        let Some(c) = self.composer() else {
            self.mention.kept = None;
            return;
        };
        let same =
            self.mention.kept.as_ref().is_some_and(|k| {
                k.text == c.text && k.cursor == c.cursor && k.conv == self.current
            });
        if same {
            return;
        }
        // Escape's words, forgotten once they are no longer the field's.
        let forget = self.mention.hidden.as_deref() != Some(c.text.as_str());
        let here = self.current.as_deref();
        // Borrowed: the draft's file names, to tell a mention already made.
        let joined: Vec<&str> = here.and_then(|id| self.meta(id)).map_or(Vec::new(), |m| {
            m.files.iter().map(|f| f.name.as_str()).collect()
        });
        let at = mention::at(&c.text, c.cursor);
        // The files found for the start of these words (nothing once the words are no `@`, or
        // a mention made).
        let files = self.mention.files.as_ref().filter(|(of, asked, _)| {
            Some(of.as_str()) == here && at.as_ref().is_some_and(|a| files::answers(asked, a.query))
        });
        // Copied: the paths and what an agent's pick writes outlive the answer's borrow (eight
        // at most, once a key).
        let file_rows: Vec<(String, String)> = files.map_or(Vec::new(), |(_, _, o)| {
            o.rows
                .iter()
                .cloned()
                .zip(o.written.iter().cloned())
                .collect()
        });
        let agent = files.is_some_and(|(_, _, o)| o.agent);
        let conversations = offered(&self.list, here, &c.text, c.cursor, &joined);
        // The word after the `@`, up to its end (a range past the cursor included).
        let word_end = at.as_ref().map_or(0, |a| {
            let after = &c.text[a.end..];
            a.end + after.find(char::is_whitespace).unwrap_or(after.len())
        });
        // Owned: the word, kept with the offer.
        let word = at
            .as_ref()
            .map_or(String::new(), |a| c.text[a.start + 1..word_end].to_string());
        let found = match (conversations, &at) {
            (None, Some(at)) if !file_rows.is_empty() => Some(Found {
                word,
                replaced: at.start..word_end,
                word_end,
                files: file_rows,
                rows: Vec::new(),
                agent,
            }),
            (None, _) => None,
            (Some(o), _) => Some(Found {
                word,
                word_end,
                replaced: o.replaced,
                files: file_rows,
                // Copied: the rows outlive the list's borrow (eight short titles at most, read
                // after a key).
                rows: o
                    .found
                    .into_iter()
                    .map(|m| (m.id.clone(), m.title.clone()))
                    .collect(),
                agent,
            }),
        };
        // The files of this path, asked of the host when it differs from the last asked; never
        // in a room, nor for a conversation with no folder, nor once a space follows the word.
        // Copied: the conversation and the path the answer is kept for.
        let ask = at
            .filter(|a| !a.query.contains(char::is_whitespace))
            .filter(|_| !self.in_room() && !self.folders().is_empty())
            .zip(here)
            .map(|(a, id)| (id.to_string(), files::path_of(a.query).to_string()))
            .filter(|asked| self.mention.asked.as_ref() != Some(asked));
        // Copied: the key the offer is kept for (the field's words, once a key).
        let kept = Kept {
            conv: self.current.clone(),
            text: c.text.clone(),
            cursor: c.cursor,
            found,
        };
        self.mention.kept = Some(kept);
        if forget {
            self.mention.hidden = None;
        }
        if let Some((id, path)) = ask {
            self.port.files_in(&id, &path);
            self.mention.asked = Some((id, path));
        }
    }

    /// The files the host found for conversation `id` and the path `query`: kept while they are
    /// the last asked for, the offer read again with them, the line chosen kept on what it was.
    pub(super) fn files_found(&mut self, id: String, query: String, offered: Offered) {
        let asked = self.mention.asked.as_ref();
        if asked.is_none_or(|(of, path)| *of != id || *path != query) {
            return;
        }
        // Owned: the chosen line's key leaves the offer's borrow.
        let chosen = self
            .mention_list()
            .and_then(|f| f.key(self.mention.sel))
            .map(str::to_string);
        self.mention.files = Some((id, query, offered));
        self.mention.kept = None;
        self.mention_refresh();
        let sel = chosen.and_then(|key| {
            let found = self.mention_list()?;
            (0..found.lines()).find(|&k| found.key(k) == Some(key.as_str()))
        });
        self.mention.sel = sel.unwrap_or(0);
    }

    /// A key while the list shows: true when it was the list's.
    pub(super) fn mention_key(&mut self, k: &KeyEvent) -> bool {
        let Some(found) = self.mention_list() else {
            return false;
        };
        let n = found.lines();
        let sel = self.mention.sel.min(n.saturating_sub(1));
        // Copied: the line picked and the range it replaces outlive the offer's borrow.
        let file = found.files.get(sel).cloned();
        let chosen = sel
            .checked_sub(found.files.len())
            .and_then(|k| found.rows.get(k))
            .cloned();
        let (replaced, word, agent) = (found.replaced.clone(), found.word.clone(), found.agent);
        let word_end = found.word_end;
        match k.code {
            KeyCode::Up => self.mention.sel = (self.mention.sel + n - 1) % n,
            KeyCode::Down => self.mention.sel = (self.mention.sel + 1) % n,
            KeyCode::Esc => {
                // Copied: the words the list stays away for.
                self.mention.hidden = self.composer().map(|c| c.text.clone());
            }
            KeyCode::Tab | KeyCode::Enter => {
                let Some(id) = self.current.clone() else {
                    return false;
                };
                self.mention.files = None;
                self.mention.asked = None;
                if let Some((path, for_agent)) = file {
                    let shown = if agent { &for_agent } else { &path };
                    // A file replaces the word after the `@` only.
                    let replaced = replaced.start..word_end;
                    self.file_pick(id, replaced, &path, shown, &word, agent);
                    return true;
                }
                let Some((from, title)) = chosen else {
                    return false;
                };
                // Copied: the drafts' key (a map entry owns it).
                let c = self.drafts.entry(id.clone()).or_default();
                let mention = written(&title, &c.text[replaced.end..]);
                c.replace_range(replaced, &mention);
                // Copied: the words the list stays away for, as the pick left them.
                self.mention.hidden = Some(c.text.clone());
                self.typed(&id);
                self.read_context(&from, Shape::Points);
            }
            _ => return false,
        }
        true
    }

    /// The file `path` named in conversation `id`'s field in place of `replaced` as `shown` (with
    /// the range typed in the word after the `@`, `word`), and joined to its draft unless a
    /// coding agent reads it itself: counted as a file on its way, so a send waits for it.
    fn file_pick(
        &mut self,
        id: String,
        replaced: Range<usize>,
        path: &str,
        shown: &str,
        word: &str,
        agent: bool,
    ) {
        let lines = files::named(word).lines;
        // Copied: the drafts' key (a map entry owns it).
        let c = self.drafts.entry(id.clone()).or_default();
        let mention = written(&files::spelled(shown, lines), &c.text[replaced.end..]);
        c.replace_range(replaced, &mention);
        // Copied: the words the list stays away for, as the pick left them.
        self.mention.hidden = Some(c.text.clone());
        self.typed(&id);
        if !agent {
            *self.joining.entry(id.clone()).or_default() += 1;
            self.join_failed = None;
        }
        self.port.file_picked(&id, path, lines, !agent);
    }
}
