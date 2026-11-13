//! A command a reply wrote (`/review 12`, item 16 of the third list of reprises), put in the
//! field where a command runs, with a space after it and the caret there, the focus in the field,
//! nothing sent. Never mixed with what was typed, whose words it would take as its own: a field
//! that holds other words puts them aside first (`stash`, offered back by its notice); one that
//! starts with the command already only gets the caret after it. An edit under way is left as
//! Escape leaves it (offered back if it changed).

use gpui::{Context, Window};

use super::Composer;
use super::stash::StashNews;

/// Where a command goes in a field that holds `draft`.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Placed {
    /// The field starts with the command and a space already: only the caret moves, here.
    There(usize),
    /// The field holds only blanks, or the command alone: it becomes the command and a space.
    Put,
    /// The field holds other words: they are put aside first, then as `Put`.
    Aside,
}

/// Where command `command` goes in a field that holds `draft`.
pub(super) fn placed(draft: &str, command: &str) -> Placed {
    match draft.strip_prefix(command) {
        Some(rest) if rest.starts_with(' ') => Placed::There(command.len() + 1),
        _ if draft.trim().is_empty() || draft.trim_end() == command => Placed::Put,
        _ => Placed::Aside,
    }
}

impl Composer {
    /// Puts `command` in the field (`placed`), the focus there.
    pub fn put_command(&mut self, command: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.leave_edit(cx);
        let draft = self.draft_text(cx);
        // A draft held back from another interface is part of what was typed: put aside too.
        let placed = match self.held_back.is_some() && !draft.trim().is_empty() {
            true => Placed::Aside,
            false => placed(&draft, command),
        };
        if placed == Placed::Aside {
            // Its notice says the field must be empty again to take it back: it holds the
            // command from now on.
            self.put_aside(draft, StashNews::PutForCommand, window, cx);
        }
        self.focus(window, cx);
        // Allocated: the command and its space, once per gesture.
        let line = format!("{command} ");
        self.input.update(cx, |i, cx| match placed {
            Placed::There(at) => i.move_caret(at, cx),
            Placed::Put | Placed::Aside => {
                let all = 0..i.text().len();
                i.replace_range(all, &line, cx);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::{Placed, placed};

    /// A command takes an empty field, or one that holds only it; the caret only moves when the
    /// field starts with it; any other words go aside first, never behind or after it.
    #[test]
    fn a_command_never_takes_what_was_typed_as_its_words() {
        assert_eq!(placed("", "/triage 12"), Placed::Put);
        assert_eq!(placed("  \n", "/triage 12"), Placed::Put);
        assert_eq!(placed("/triage 12", "/triage 12"), Placed::Put);
        assert_eq!(placed("/triage 12 merci", "/triage 12"), Placed::There(11));
        assert_eq!(placed("/triage 12 ", "/triage 12"), Placed::There(11));
        assert_eq!(placed("merci", "/triage 12"), Placed::Aside);
        assert_eq!(placed("/model opus", "/effort high"), Placed::Aside);
        // Another command that starts with the same letters is other words.
        assert_eq!(placed("/triage 123", "/triage 12"), Placed::Aside);
    }
}
