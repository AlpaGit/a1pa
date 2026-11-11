//! A message being edited (AGENTS.md §3, "Messages"): its words in the field and its files as
//! chips above it, as a draft's are (`Model::begin_edit`), never as the fences a model reads;
//! sending makes a branch with both, and the draft waits aside meanwhile. What is typed is kept
//! as a draft is: in the engine a moment after the last keystroke or chip (`Meta::edit`), so a
//! crash or a quit never loses it, and back as an edit when the app starts again. Leaving an
//! edit that changed the message (Escape) offers "Undo", and Cmd/Ctrl+Z right after takes it
//! back (AGENTS.md §3.7).

use std::collections::HashMap;

use alpaa_engine::conversations::{Attachment, Edit};
use gpui::{App, Context, Global, Window};

use super::Composer;
use super::draft::SAVE_AFTER;
use crate::model::{Item, Model, own_words};

/// The edits typed and not handed to the engine yet, by conversation: quitting or closing the
/// window hands them over at once (`flush_drafts`).
#[derive(Default)]
pub struct PendingEdits(pub(super) HashMap<String, Edit>);

impl Global for PendingEdits {}

/// An edit left with Escape: its conversation, its message's first id, the words and chips it
/// had.
pub struct LeftEdit {
    pub conversation: String,
    pub first: u64,
    pub text: String,
    pub files: Vec<Attachment>,
}

/// Tells the workspace an edit that changed its message was left, for its notice.
pub type EditLeftHook = Option<Box<dyn Fn(LeftEdit, &mut App)>>;

/// The words of a message as an edit shows them: its text less the files that end it, which
/// the edit shows as chips. Allocated: the field owns its words.
fn words_of(text: &str) -> String {
    let files = alpaa_engine::sent_files::split(text);
    own_words(text, files.as_ref()).to_string()
}

/// The edits the engine kept (the app quit or crashed during them), by conversation: each waits
/// with its conversation, as an edit left there for another one would, its chips in the model.
pub fn kept(model: &mut Model, cx: &mut Context<Model>) -> HashMap<String, (u64, String)> {
    // Owned: the edits leave the list before the model takes their chips.
    let edits: Vec<(String, Edit)> = model
        .list
        .iter()
        .filter_map(|m| m.edit.clone().map(|edit| (m.id.clone(), edit)))
        .collect();
    edits
        .into_iter()
        .map(|(id, edit)| {
            model.begin_edit(&id, edit.first, &edit.text, edit.files, cx);
            let words = words_of(&edit.text);
            (id, (edit.first, words))
        })
        .collect()
}

impl Composer {
    /// Edits a message (`text` as it was logged): its words in the field, its files as chips;
    /// sending makes a branch. The draft in the field waits aside and comes back after.
    pub fn edit(&mut self, first: u64, text: String, window: &mut Window, cx: &mut Context<Self>) {
        // An edit already under way is left as Escape leaves it (offered back if it changed):
        // what was typed in it is never written over.
        self.leave_edit(cx);
        let stash = self.draft_text(cx);
        self.held_back = None;
        self._held_until_pause = None;
        self.editing = Some((first, stash));
        if let Some(id) = self.draft_of.clone() {
            self.model
                .update(cx, |m, cx| m.begin_edit(&id, first, &text, None, cx));
        }
        // Its pastes known for the conversation fold again: an edit stays as light as the draft.
        self.show(words_of(&text), cx);
        self.save_edit(cx);
        self.focus(window, cx);
        cx.notify();
    }

    /// The last message the user sent, back in the field to edit it (a branch once sent).
    pub(super) fn edit_last(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // Its text copied: the field takes it, the thread keeps its own.
        let last = self
            .model
            .read(cx)
            .thread_of(self.draft_of.as_deref())
            .and_then(|t| {
                t.items.iter().rev().find_map(|i| match i {
                    Item::User { first, text, .. } => Some((*first, text.to_string())),
                    _ => None,
                })
            });
        if let Some((first, text)) = last {
            self.edit(first, text, window, cx);
        }
    }

    /// Escape on an edit: the draft that waited aside is back in the field, and an edit that
    /// changed its message is offered back (the workspace's notice).
    pub(super) fn leave_edit(&mut self, cx: &mut Context<Self>) {
        let Some((first, stash)) = self.editing.take() else {
            return;
        };
        // Owned: the field takes the stash back, and the notice keeps what the edit held.
        let text = self.field_text(cx);
        self.show(stash, cx);
        // Owned: the notice keeps it, and `forget_edit` borrows `self` mutably meanwhile.
        let Some(id) = self.draft_of.clone() else {
            return;
        };
        let touched = self.model.read(cx).edit_touched(&id);
        let files = self.forget_edit(&id, cx);
        let unchanged = !touched
            && self
                .model
                .read(cx)
                .thread_of(self.draft_of.as_deref())
                .is_some_and(|t| {
                    t.items.iter().any(|i| match i {
                        Item::User {
                            first: f,
                            text: was,
                            files: sent,
                            ..
                        } => *f == first && own_words(was, sent.as_deref()) == text,
                        _ => false,
                    })
                });
        if !unchanged && let Some(f) = &self.on_edit_left {
            let left = LeftEdit {
                conversation: id,
                first,
                text,
                files,
            };
            f(left, cx);
        }
    }

    /// The notice's "Undo": the edit left is an edit again, in the field if its conversation is
    /// shown (what the field holds then waits aside, as when an edit begins), else with its
    /// conversation, back when it is shown. An edit begun since is never written over: shown,
    /// it is left as Escape leaves it (offered back in turn); aside, it stays and this one goes.
    pub fn edit_again(&mut self, left: LeftEdit, cx: &mut Context<Self>) {
        let LeftEdit {
            conversation,
            first,
            text,
            files,
        } = left;
        if self.draft_of.as_deref() != Some(conversation.as_str()) {
            if self.model.read(cx).edits_aside.contains_key(&conversation) {
                return;
            }
            // Owned: the engine keeps the edit on disk, the model its chips, the composer its
            // words until it is shown.
            let edit = Edit {
                first,
                text: text.clone(),
                files: Some(files.clone()),
            };
            self.model.update(cx, |m, cx| {
                m.engine.set_edit(&conversation, Some(edit));
                m.begin_edit(&conversation, first, &text, Some(files), cx);
            });
            self.model
                .update(cx, |m, _| m.edits_aside.insert(conversation, (first, text)));
            return;
        }
        self.leave_edit(cx);
        let stash = self.draft_text(cx);
        self.held_back = None;
        self._held_until_pause = None;
        self.editing = Some((first, stash));
        self.model.update(cx, |m, cx| {
            m.begin_edit(&conversation, first, &text, Some(files), cx)
        });
        self.show(text, cx);
        self.save_edit(cx);
        cx.notify();
    }

    /// The chips of conversation `id` changed: an edit there is kept with them, shown (as a
    /// keystroke would) or aside (at once: nothing is being typed in it).
    pub(super) fn edit_chips_changed(&mut self, id: &str, cx: &mut Context<Self>) {
        if !self.model.read(cx).editing(id) {
            return;
        }
        if self.draft_of.as_deref() == Some(id) && self.editing.is_some() {
            self.save_edit(cx);
            return;
        }
        let m = self.model.read(cx);
        if let Some((first, text)) = m.edits_aside.get(id) {
            // Owned: the engine keeps the edit on disk.
            let edit = Edit {
                first: *first,
                text: text.clone(),
                files: Some(m.files(id).to_vec()),
            };
            m.engine.set_edit(id, Some(edit));
        }
    }

    /// Keeps the edit as typed: in the engine a moment after the last keystroke.
    pub(super) fn save_edit(&mut self, cx: &mut Context<Self>) {
        // Owned: the id keys the pending edit and the save's wait, which outlive this call.
        let (Some(id), Some((first, _))) = (self.draft_of.clone(), self.editing.as_ref()) else {
            return;
        };
        // Owned: the pending edit keeps the words and chips until the engine takes them.
        let edit = Edit {
            first: *first,
            text: self.field_text(cx),
            files: Some(self.model.read(cx).files(&id).to_vec()),
        };
        // A copy of the id for the map; the wait and `edit_saves` take the others.
        cx.default_global::<PendingEdits>()
            .0
            .insert(id.clone(), edit);
        // Shared: the engine outlives the wait.
        let engine = std::sync::Arc::clone(&self.model.read(cx).engine);
        let save = cx.spawn({
            // Owned: the wait outlives this call.
            let id = id.clone();
            async move |_, cx| {
                cx.background_executor().timer(SAVE_AFTER).await;
                cx.update(|cx| {
                    if let Some(edit) = cx.default_global::<PendingEdits>().0.remove(&id) {
                        engine.set_edit(&id, Some(edit));
                    }
                })
                .ok();
            }
        });
        // A new keystroke in the same edit waits again; another conversation's wait goes on.
        self.edit_saves.insert(id, save);
    }

    /// The edit of conversation `id` is over (sent as a branch, or left): nothing of it is kept,
    /// and the draft's files are shown again. Its chips.
    pub(super) fn forget_edit(&mut self, id: &str, cx: &mut Context<Self>) -> Vec<Attachment> {
        self.edit_saves.remove(id);
        cx.default_global::<PendingEdits>().0.remove(id);
        self.model.update(cx, |m, cx| {
            m.engine.set_edit(id, None);
            m.end_edit(id, cx)
        })
    }
}
