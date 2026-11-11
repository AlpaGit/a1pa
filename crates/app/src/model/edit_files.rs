//! The chips of a message being edited (AGENTS.md §3, "Messages"): its files back as the
//! composer shows a draft's, never as the fences a model reads, in place of the draft's files
//! while the edit lasts (`Model::files`). Read off the UI thread (`Engine::edit_of`), kept with
//! the edit (`Meta::edit`), and sent with it on its branch.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use alpaa_engine::conversations::Attachment;
use gpui::{AppContext, Context};

use super::{Change, Model};

/// An edit's chips.
#[derive(Default)]
pub(super) struct EditChips {
    pub files: Vec<Attachment>,
    /// The user changed them (joined one, took one out, moved one): leaving the edit offers it
    /// back, as a change of its words does.
    pub touched: bool,
    /// Which edit they are: a read of an edit left meanwhile is not this one's.
    seq: u64,
}

impl Model {
    /// A message of conversation `id` edited (its first id, `text` as it was logged or as the
    /// edit kept it): its files become the chips in place of the draft's. `kept`: the chips an
    /// edit kept has (a quit or a crash came during it); None: a new edit. Its files are read
    /// from the message off the UI thread, counted as files on their way meanwhile so a send
    /// waits for them, unless a kept edit holds its words alone.
    pub fn begin_edit(
        &mut self,
        id: &str,
        first: u64,
        text: &str,
        kept: Option<Vec<Attachment>>,
        cx: &mut Context<Model>,
    ) {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let seq = NEXT.fetch_add(1, Ordering::Relaxed);
        // None: a new edit, or one an older build kept: its files are read from the message.
        let read = kept.is_none();
        let chips = EditChips {
            files: kept.unwrap_or_default(),
            touched: false,
            seq,
        };
        // Owned: the map keys the edit by its conversation for as long as it lasts.
        self.edit_files.insert(id.to_string(), chips);
        if read {
            // Owned: the count is keyed by the conversation.
            *self.joining.entry(id.to_string()).or_default() += 1;
            // Shared with the task that reads the message's files.
            let engine = Arc::clone(&self.engine);
            // Owned twice: the read runs on another thread, the answer names its conversation.
            let (conv, words) = (id.to_string(), text.to_string());
            let of = id.to_string();
            cx.spawn(async move |this, cx| {
                let (_, chips) = cx
                    .background_spawn(async move { engine.edit_of(&conv, first, &words) })
                    .await;
                this.update(cx, |m, cx| m.edit_read(&of, seq, chips, cx))
                    .ok();
            })
            .detach();
        }
        // Owned: the event names its conversation.
        cx.emit(Change::Files(id.to_string()));
        cx.notify();
    }

    /// The files of an edited message, read: its chips, before any joined meanwhile.
    fn edit_read(
        &mut self,
        id: &str,
        seq: u64,
        mut chips: Vec<Attachment>,
        cx: &mut Context<Model>,
    ) {
        if let Some(left) = self.joining.get_mut(id) {
            *left = left.saturating_sub(1);
            if *left == 0 {
                self.joining.remove(id);
            }
        }
        if let Some(e) = self.edit_files.get_mut(id).filter(|e| e.seq == seq) {
            for f in std::mem::take(&mut e.files) {
                if !chips.iter().any(|g| g.id == f.id) {
                    chips.push(f);
                }
            }
            e.files = chips;
        }
        // Owned: the event names its conversation.
        cx.emit(Change::Files(id.to_string()));
        cx.notify();
    }

    /// Whether conversation `id` has a message being edited, its chips in place of its draft's.
    pub fn editing(&self, id: &str) -> bool {
        self.edit_files.contains_key(id)
    }

    /// Whether the user changed the chips of conversation `id`'s edit.
    pub fn edit_touched(&self, id: &str) -> bool {
        self.edit_files.get(id).is_some_and(|e| e.touched)
    }

    /// The chips of conversation `id`'s edit from now on, changed by the user.
    pub(super) fn set_edit_chips(
        &mut self,
        id: &str,
        files: Vec<Attachment>,
        cx: &mut Context<Model>,
    ) {
        if let Some(e) = self.edit_files.get_mut(id) {
            e.files = files;
            e.touched = true;
        }
        // Owned: the event names its conversation.
        cx.emit(Change::Files(id.to_string()));
        cx.notify();
    }

    /// The edit of conversation `id` is over (sent as a branch, or left): its chips, and the
    /// draft's files are shown again.
    pub fn end_edit(&mut self, id: &str, cx: &mut Context<Model>) -> Vec<Attachment> {
        let chips = self.edit_files.remove(id).map(|e| e.files);
        if chips.is_some() {
            // Owned: the event names its conversation.
            cx.emit(Change::Files(id.to_string()));
            cx.notify();
        }
        chips.unwrap_or_default()
    }
}
