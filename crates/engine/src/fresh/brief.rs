//! A brief as every interface shows it (the same rule for each), its bound, and the note that
//! opens the new conversation, read back for the interfaces to show in their language.

use std::borrow::Cow;

use serde::{Deserialize, Serialize};

use super::said;
use crate::side::SideFailure;

/// A brief's bytes at most: a model that writes more is cut at the end of a line within it.
pub const MAX: usize = 8 * 1024;

/// What a brief being written tells the front ends.
// Cloned: an event goes to each front end.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum BriefUpdate {
    /// The brief as far as it came (whole words, within `MAX`); empty when a new attempt starts
    /// over.
    Text(String),
    /// The brief, whole (cut to `MAX`).
    Done(String),
    /// No brief: why (none when the user stopped it).
    Failed(Option<SideFailure>),
}

/// A conversation's brief as a front end shows it, from what the engine tells, and how long the
/// conversation was when it was asked (one grown since asks for a new brief).
#[derive(Debug, PartialEq)]
pub struct Brief {
    /// The words so far, or the whole brief once written.
    pub text: String,
    pub state: BriefState,
    /// The conversation's messages when it was asked (None: asked by another front end).
    pub at: Option<u64>,
}

/// Where a brief is.
#[derive(Debug, PartialEq)]
pub enum BriefState {
    Writing,
    Written,
    /// The user stopped it (what was written stays).
    Stopped,
    /// None came: why.
    Failed(SideFailure),
}

impl Brief {
    /// A brief asked for, the conversation `at` messages long, not told yet.
    pub fn asked(at: Option<u64>) -> Brief {
        Brief {
            text: String::new(),
            state: BriefState::Writing,
            at,
        }
    }

    pub fn apply(&mut self, update: BriefUpdate) {
        match update {
            BriefUpdate::Text(text) => {
                self.text = text;
                self.state = BriefState::Writing;
            }
            BriefUpdate::Done(text) => {
                self.text = text;
                self.state = BriefState::Written;
            }
            BriefUpdate::Failed(None) => self.state = BriefState::Stopped,
            BriefUpdate::Failed(Some(why)) => self.state = BriefState::Failed(why),
        }
    }

    pub fn writing(&self) -> bool {
        self.state == BriefState::Writing
    }

    /// Whether the dialog opened again shows it as it is: being written, or written (or
    /// stopped by the user with words kept) for the conversation as long as it is now
    /// (`count`); else a new one is asked.
    pub fn shows(&self, count: Option<u64>) -> bool {
        let now = self.at.is_some() && self.at == count;
        match self.state {
            BriefState::Writing => true,
            BriefState::Written => now,
            BriefState::Stopped => now && !self.text.trim().is_empty(),
            BriefState::Failed(_) => false,
        }
    }

    /// What the preview says of it: the brief being prepared (the conversation read, then its
    /// words), or why none came.
    pub fn said(&self) -> Option<Cow<'static, str>> {
        match &self.state {
            BriefState::Writing => Some(Cow::Borrowed(said::fresh_writing())),
            BriefState::Failed(why) => Some(said::why(why)),
            BriefState::Written | BriefState::Stopped => None,
        }
    }

    /// Whether "Write again" is offered: never while it is written, nor over words the user
    /// typed (`typed`: the field holds them), which it would replace.
    pub fn again(&self, typed: bool) -> bool {
        !self.writing() && !typed
    }

    /// Whether its failure is mended in the settings (a connector to add, to sign in again).
    pub fn mend_in_settings(&self) -> bool {
        matches!(&self.state, BriefState::Failed(why) if why.in_settings())
    }
}

/// `text` cut to `MAX` bytes (a model that wrote more than asked): at the end of a line within
/// it when one is near the bound, else of a word; a code fence it leaves open is closed, within
/// the bound.
pub fn bounded(text: &str) -> Cow<'_, str> {
    let text = text.trim();
    if text.len() <= MAX {
        return Cow::Borrowed(text);
    }
    // Room kept for a fence to close.
    let mut end = MAX - FENCE.len();
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    let head = &text[..end];
    let cut = match head.rfind('\n').filter(|at| *at > end / 4 * 3) {
        Some(at) => head[..at].trim_end(),
        None => head[..head.rfind(' ').unwrap_or(end)].trim_end(),
    };
    let open = cut
        .lines()
        .filter(|l| {
            let l = l.trim_start();
            l.starts_with("```") || l.starts_with("~~~")
        })
        .count()
        % 2
        == 1;
    match open {
        // Allocated: the brief with its fence closed, once.
        true => Cow::Owned(format!("{cut}{FENCE}")),
        false => Cow::Borrowed(cut),
    }
}

/// What closes a code fence left open.
const FENCE: &str = "\n```";

/// How the note begins and what follows the title, as the model reads it (English).
pub(crate) const NOTE_HEAD: &str = "Key points of \"";
pub(crate) const NOTE_TAIL: &str = "\", the conversation this one carries on from:\n\n";
pub(crate) const UNTITLED: &str = "an untitled conversation";

/// The note that opens the new conversation, for the model: where it comes from, then the brief.
pub fn note(title: &str, brief: &str) -> String {
    let title = match title.trim() {
        "" => UNTITLED,
        t => t,
    };
    // Built once, as the new conversation opens; the brief as a message is sent.
    format!(
        "{NOTE_HEAD}{title}{NOTE_TAIL}{}",
        crate::conversations::as_sent(brief)
    )
}

/// A note that opens a fresh start, read back: the title it names (None: untitled) and the
/// brief, for the interfaces to show its head in their language. None: another note.
pub fn read_note(text: &str) -> Option<(Option<&str>, &str)> {
    let rest = text.strip_prefix(NOTE_HEAD)?;
    let (title, brief) = rest.split_once(NOTE_TAIL)?;
    Some(((title != UNTITLED).then_some(title), brief))
}

/// The head of a fresh start's note as the interfaces show it: « Points clés de « Titre » ».
pub fn note_head(title: Option<&str>) -> String {
    let title = title.map_or(Cow::Borrowed(said::fresh_untitled()), |t| {
        Cow::Owned(crate::words::plain(t))
    });
    // Allocated: the head's words, once per drawing of the note.
    said::fresh_note_head().replace("{title}", &title)
}
