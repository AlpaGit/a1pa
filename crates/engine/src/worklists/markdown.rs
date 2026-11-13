//! A work list as Markdown and back: exported in one gesture (to read it, share it, or put it in
//! git), imported in another. The export, in the interface's language:
//!
//! ```text
//! # Title
//!
//! > The list's rules, quoted.
//!
//! ## 1. An item's title
//!
//! State: In progress
//! After: 2, 3
//!
//! What to do, as written.
//!
//! Done when: what holds once it is done.
//! ```
//!
//! The import reads that shape in French or in English, and plain checklists too: `##` or `###`
//! headings are items (a number before a dot keeps what waits on it), and top-level `- [ ]` and
//! `- [x]` lines when the text has no such heading. Inside an item, `- [x] Fait` or `- [x] Done`
//! marks it done, `- [x] Vérifié` or `- [x] Verified` verified.

use std::fmt::Write as _;

use super::journal::Event;
use super::list::{List, State};
use super::said;

/// The words the export writes before an item's state, what it waits for and when it is done, in
/// both languages (the import reads either).
const STATE: [&str; 2] = ["État", "State"];
const AFTER: [&str; 2] = ["Après", "After"];
const DONE_WHEN: [&str; 2] = ["Fini quand", "Done when"];
const NOTES: [&str; 2] = ["Notes", "Notes"];

/// A label as the language writes it before its value: "État :" in French, "State:" in English.
fn head(pair: [&'static str; 2]) -> String {
    match crate::lang::current() {
        crate::lang::Lang::Fr => format!("{} :", pair[0]),
        crate::lang::Lang::En => format!("{}:", pair[1]),
    }
}

/// The name of the file an export of list `l` goes to by default: its title, what a file's name
/// can't hold made a space, `.md` after it. The same in every interface.
pub fn file_name(l: &List) -> String {
    let name: String = l
        .title
        .trim()
        .chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => ' ',
            c if c.is_control() => ' ',
            c => c,
        })
        .collect();
    // A title of nothing a name can hold: the untitled list's name.
    let name = match name.trim() {
        "" => said::untitled(),
        n => n,
    };
    // Allocated: the file's name, once per export.
    format!("{name}.md")
}

/// List `l` as Markdown.
pub fn export(l: &List) -> String {
    // Allocated: the text, once per export.
    let mut out = format!("# {}\n", l.title.trim());
    if !l.rules.trim().is_empty() {
        out.push('\n');
        for line in l.rules.trim().lines() {
            let _ = writeln!(out, "> {line}");
        }
    }
    for i in l.items.iter() {
        let _ = write!(out, "\n## {}. {}\n\n", i.id, i.title.trim());
        let _ = writeln!(out, "{} {}", head(STATE), said::state(i.state));
        if !i.after.is_empty() {
            // Allocated: the numbers, once per item.
            let after: Vec<String> = i.after.iter().map(u32::to_string).collect();
            let _ = writeln!(out, "{} {}", head(AFTER), after.join(", "));
        }
        if !i.what.trim().is_empty() {
            let _ = write!(out, "\n{}\n", escaped(i.what.trim()));
        }
        if !i.done_when.trim().is_empty() {
            let _ = write!(
                out,
                "\n{} {}\n",
                head(DONE_WHEN),
                escaped(i.done_when.trim()).trim_start_matches('\\')
            );
        }
        if !i.notes.is_empty() {
            let _ = write!(out, "\n{}\n\n", head(NOTES));
            for n in &i.notes {
                let _ = writeln!(out, "- {}", n.text.trim().replace('\n', " "));
            }
        }
    }
    out
}

/// An item as the import read it: its number in the text (what `after` points at), its texts,
/// its state.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct ReadItem {
    pub number: Option<u32>,
    pub title: String,
    pub what: String,
    pub done_when: String,
    pub state: Option<State>,
    pub after: Vec<u32>,
    pub notes: Vec<String>,
}

/// A list as the import read it.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Read {
    pub title: String,
    pub rules: String,
    pub items: Vec<ReadItem>,
}

impl Read {
    /// The events that make it, after the list's first: its rules, then its items numbered from
    /// 1 in their order, what they wait for pointed at their new numbers, their states.
    pub(super) fn events(self) -> Vec<Event> {
        // Allocated: the events, once per import.
        let mut out = Vec::new();
        if !self.rules.trim().is_empty() {
            out.push(Event::Rules(self.rules.trim().to_string()));
        }
        // Each item's new number by its number in the text.
        let renumber = |n: u32| -> Option<u32> {
            self.items
                .iter()
                .position(|i| i.number == Some(n))
                .map(|k| k as u32 + 1)
        };
        for (k, i) in self.items.iter().enumerate() {
            let item = k as u32 + 1;
            out.push(Event::Added {
                item,
                // Owned: the events keep the texts.
                title: i.title.clone(),
                what: i.what.clone(),
                done_when: i.done_when.clone(),
                after: i
                    .after
                    .iter()
                    .filter_map(|n| renumber(*n))
                    .filter(|a| *a != item)
                    .collect(),
                by: None,
            });
            for n in &i.notes {
                out.push(Event::Note {
                    item,
                    by: None,
                    text: n.clone(),
                });
            }
            if let Some(state) = i.state.filter(|s| *s != State::Todo) {
                // Imported work in progress has no holder here: it is to do again.
                let state = if state == State::Doing {
                    State::Todo
                } else {
                    state
                };
                out.push(Event::State { item, state });
            }
        }
        out
    }
}

/// An item's text as the export writes it: a line that would read as the list's own markup on
/// the way back (a heading, a quote, a box, a label of either language) starts with a backslash,
/// which the import takes off. Code fences stay as they are.
fn escaped(text: &str) -> String {
    let mut fence = false;
    // Allocated: the text, once per item exported.
    let mut out = String::with_capacity(text.len());
    for (k, line) in text.lines().enumerate() {
        if k > 0 {
            out.push('\n');
        }
        if line.trim_start().starts_with("```") {
            fence = !fence;
        }
        let t = line.trim_start();
        let markup = !fence
            && (t.starts_with('#')
                || t.starts_with('>')
                || t.starts_with('\\')
                || checkbox(line).is_some()
                || [STATE, AFTER, DONE_WHEN, NOTES]
                    .iter()
                    .any(|pair| after_label(line, *pair).is_some()));
        if markup {
            out.push('\\');
        }
        out.push_str(line);
    }
    out
}

/// `line` after one of `pair`'s words and its colon ("État :", "State:"), trimmed; None: it
/// starts with neither.
fn after_label<'a>(line: &'a str, pair: [&str; 2]) -> Option<&'a str> {
    let t = line.trim();
    pair.iter().find_map(|w| {
        let rest = t
            .get(..w.len())
            .filter(|h| h.to_lowercase() == w.to_lowercase())
            .map(|_| &t[w.len()..])?;
        let rest = rest.trim_start();
        rest.strip_prefix(':').map(str::trim)
    })
}

/// A state as either language says it.
fn state_named(word: &str) -> Option<State> {
    let w = word.trim().to_lowercase();
    if let Some(s) = State::from_word(&w) {
        return Some(s);
    }
    Some(match w.as_str() {
        "à faire" | "a faire" => State::Todo,
        "en cours" => State::Doing,
        "fait" | "faite" => State::Done,
        "vérifié" | "verifie" => State::Verified,
        "écarté" | "ecarte" => State::Dropped,
        _ => return None,
    })
}

/// A heading's number and title: "## 3. Title" gives (3, "Title").
fn heading(text: &str) -> (Option<u32>, String) {
    let t = text.trim();
    if let Some((n, rest)) = t.split_once('.')
        && let Ok(n) = n.trim().parse::<u32>()
    {
        return (Some(n), rest.trim().to_string());
    }
    (None, t.to_string())
}

/// A checklist line (`- [ ] text`, `- [x] text`): whether it is ticked, and its text.
fn checkbox(line: &str) -> Option<(bool, &str)> {
    let t = line
        .strip_prefix("- [")
        .or_else(|| line.strip_prefix("* ["))?;
    let (mark, rest) = t.split_once(']')?;
    let ticked = match mark {
        " " => false,
        "x" | "X" => true,
        _ => return None,
    };
    Some((ticked, rest.trim()))
}

/// A list read from Markdown (`export`'s shape, or a plain checklist).
pub fn import(text: &str) -> Read {
    let mut read = Read::default();
    // Headed when a heading stands outside the code fences.
    let mut fenced = false;
    let headed = text.lines().any(|l| {
        if l.trim_start().starts_with("```") {
            fenced = !fenced;
        }
        !fenced && (l.starts_with("## ") || l.starts_with("### "))
    });
    let mut current: Option<ReadItem> = None;
    // Which part of an item the lines go to: its text, or what holds once it is done.
    let mut in_done = false;
    let mut in_notes = false;
    let mut fence = false;
    let mut rules: Vec<&str> = Vec::new();
    let close = |item: Option<ReadItem>, read: &mut Read| {
        if let Some(mut i) = item {
            i.what = i.what.trim().to_string();
            i.done_when = i.done_when.trim().to_string();
            if !i.title.is_empty() {
                read.items.push(i);
            }
        }
    };
    for line in text.lines() {
        // A line the export escaped: its text as it is, in the item's part where it stands.
        if !fence
            && let Some(raw) = line.strip_prefix('\\')
            && let Some(item) = current.as_mut()
        {
            let into = if in_done {
                &mut item.done_when
            } else {
                &mut item.what
            };
            into.push_str(raw);
            into.push('\n');
            continue;
        }
        if line.trim_start().starts_with("```") {
            fence = !fence;
        }
        if !fence {
            if let Some(t) = line.strip_prefix("# ")
                && read.title.is_empty()
                && current.is_none()
            {
                read.title = t.trim().to_string();
                continue;
            }
            let item_head = line
                .strip_prefix("### ")
                .or_else(|| line.strip_prefix("## "))
                .filter(|_| headed);
            if let Some(h) = item_head {
                close(current.take(), &mut read);
                let (number, title) = heading(h);
                current = Some(ReadItem {
                    number,
                    title,
                    ..ReadItem::default()
                });
                in_done = false;
                in_notes = false;
                continue;
            }
            if !headed && let Some((ticked, t)) = checkbox(line) {
                read.items.push(ReadItem {
                    number: None,
                    title: t.to_string(),
                    state: ticked.then_some(State::Done),
                    ..ReadItem::default()
                });
                continue;
            }
        }
        let Some(item) = current.as_mut() else {
            if !fence && let Some(q) = line.strip_prefix('>') {
                rules.push(q.trim());
            }
            continue;
        };
        if !fence {
            if let Some(s) = after_label(line, STATE) {
                item.state = state_named(s).or(item.state);
                continue;
            }
            if let Some(a) = after_label(line, AFTER) {
                item.after = a
                    .split([',', ' '])
                    .filter_map(|n| n.trim().trim_start_matches('#').parse().ok())
                    .collect();
                continue;
            }
            if let Some(d) = after_label(line, DONE_WHEN) {
                in_done = true;
                in_notes = false;
                item.done_when.push_str(d);
                item.done_when.push('\n');
                continue;
            }
            if after_label(line, NOTES).is_some() && line.trim().ends_with(':') {
                in_notes = true;
                in_done = false;
                continue;
            }
            if let Some((true, t)) = checkbox(line) {
                let t = t.to_lowercase();
                if t.starts_with("vérifié") || t.starts_with("verified") {
                    item.state = Some(State::Verified);
                    continue;
                }
                if t.starts_with("fait") || t.starts_with("done") {
                    item.state = Some(
                        item.state
                            .filter(|s| *s == State::Verified)
                            .unwrap_or(State::Done),
                    );
                    continue;
                }
            }
            if let Some((false, t)) = checkbox(line) {
                let t = t.to_lowercase();
                if ["vérifié", "verified", "fait", "done"]
                    .iter()
                    .any(|w| t.starts_with(w))
                {
                    continue;
                }
            }
        }
        if in_notes {
            if let Some(n) = line.trim().strip_prefix("- ") {
                item.notes.push(n.trim().to_string());
            }
            continue;
        }
        let into = if in_done {
            &mut item.done_when
        } else {
            &mut item.what
        };
        into.push_str(line);
        into.push('\n');
    }
    close(current, &mut read);
    read.rules = rules.join("\n").trim().to_string();
    read
}
