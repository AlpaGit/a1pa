//! The composer's "+" menu, the same in every interface: what can be added to the message being
//! written, only what applies to the conversation (`entries`), in the interface's language.
//!
//! - Files: the file picker (a photo on a phone).
//! - The editor's selection (`editor`): a PC's editor, never on a phone.
//! - Context from another conversation (`context`): its memory's key points or its whole view,
//!   a text file of the draft.
//! - Work in a folder (`folders`): the folders the conversation works in, the same picker as the
//!   git panel's and the folder chip over the field.
//! - Plan mode: a shortcut to the mode, which the mode's menu keeps.
//! - Goal: the conversation's goal (`goal`): set one, or open it.
//!
//! `@` at the start of a word (`mention`) offers the same conversations as the context's list,
//! and joins the key points of the one picked.

pub mod context;
pub mod folders;
pub mod mention;
pub mod plan;
pub mod said;

use std::collections::HashMap;

use alpaa_core::Mode;

pub use said::*;

/// A row of the "+" menu. Copied: a plain tag.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Entry {
    Files,
    Editor,
    Context,
    Folder,
    Goal,
    Plan,
    // TEMP: the browser (item 53) joins the menu here, after Goal, once it exists (waits for:
    // item 53).
}

/// What the menu knows of where it opens.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Facts {
    /// The interface reads an editor beside it (the window, the terminal; not a phone).
    pub editor: bool,
    /// Another conversation is there to take context from.
    pub others: bool,
    /// The conversation's agent works in Plan mode (a coding agent, in folders).
    pub plan: bool,
}

/// The menu's rows, in their order: only what applies.
pub fn entries(facts: Facts) -> Vec<Entry> {
    // Allocated: six rows at most, made when the menu opens.
    let mut out = vec![Entry::Files];
    if facts.editor {
        out.push(Entry::Editor);
    }
    if facts.others {
        out.push(Entry::Context);
    }
    out.push(Entry::Folder);
    out.push(Entry::Goal);
    if facts.plan {
        out.push(Entry::Plan);
    }
    out
}

/// A row's words.
pub fn label(entry: Entry) -> &'static str {
    match entry {
        Entry::Files => plus_files(),
        Entry::Editor => crate::editor::said::attach_editor(),
        Entry::Context => plus_context(),
        Entry::Folder => plus_folder(),
        Entry::Goal => crate::goal::said::goal_title(),
        Entry::Plan => plus_plan(),
    }
}

/// The mode each conversation had before Plan, so turning the "+" menu's Plan off goes back to
/// it rather than to the settings' mode (a Supervised conversation never lands in full access
/// that way). Kept in memory by each interface, a few bytes per conversation; one put in Plan
/// elsewhere (another interface, an earlier run) goes back to the settings' mode.
#[derive(Debug, Default)]
pub struct BeforePlan(HashMap<String, Option<Mode>>);

impl BeforePlan {
    /// Conversation `id`'s mode changes from `was` to `now` (None: as the settings say).
    pub fn note(&mut self, id: &str, was: Option<Mode>, now: Option<Mode>) {
        match (was, now) {
            (Some(Mode::Plan), Some(Mode::Plan)) => {}
            (_, Some(Mode::Plan)) => {
                // Copied: the map outlives the id's borrow (one entry per conversation in Plan).
                self.0.insert(id.to_string(), was);
            }
            _ => {
                self.0.remove(id);
            }
        }
    }

    /// The mode conversation `id` goes back to when Plan is turned off.
    pub fn back(&self, id: &str) -> Option<Mode> {
        self.0.get(id).copied().flatten()
    }
}

#[cfg(test)]
mod tests;
