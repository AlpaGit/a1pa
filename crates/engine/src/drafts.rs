//! A conversation's draft when several front ends show it at once (the window, a terminal, later
//! a phone): each has its own composer, the conversation has one draft, and nothing typed in any
//! of them is ever lost (AGENTS.md §3).
//!
//! - A front end saves its field. The engine remembers, for each front end, the draft as that
//!   front end last had it: as it saved it last, or as it was when it opened the conversation.
//!   If the draft is still that, the field replaces it. Else another front end changed it since,
//!   and both texts are kept: the other's new lines, then this field (`sync::merge_draft`).
//! - A message sent takes out of the draft what its front end had saved of it; what another
//!   front end typed stays.
//! - Every change is told (`EngineEvent::Drafted`). A front end showing the conversation takes it
//!   in only if its field holds nothing it has not saved (empty, or as it last saved it), and
//!   only once the user pauses (1.5 s, AGENTS.md §3 "Focus"); then it saves what it took in, so
//!   that it is its own from then on. A field holding more keeps it: its next save keeps both.

use std::collections::HashMap;

use parking_lot::Mutex;

use crate::sync::merge_draft;
use crate::{EngineEvent, Inner};

/// Who writes a draft: the front end in this process (`LOCAL`), or a client of the host, by the
/// number it chose for its process (the same across its reconnections).
pub type Writer = u64;

pub const LOCAL: Writer = 0;

/// The draft as each front end last had it, per conversation.
#[derive(Default)]
pub(crate) struct Bases(Mutex<HashMap<(Writer, String), String>>);

impl Inner {
    /// Front end `w` opened the conversation: until it saves, its field holds the draft as it is.
    /// Answers the draft as `w` has it from now on (the client keeps it, `Front`).
    pub(crate) fn draft_seen(&self, w: Writer, id: &str) -> String {
        let Some(now) = self.convs.lock().get(id).map(|m| m.draft.clone()) else {
            return String::new();
        };
        self.drafts
            .0
            .lock()
            .entry((w, id.to_string()))
            .or_insert(now)
            .clone()
    }

    /// Front end `w` had the draft as `base` with an engine before this one (its host changed):
    /// its next save merges from there, so nothing typed elsewhere meanwhile is replaced.
    pub(crate) fn draft_known(&self, w: Writer, id: &str, base: String) {
        self.drafts.0.lock().insert((w, id.to_string()), base);
    }

    /// Front end `w` saved its field: it replaces the draft, or joins it if another front end
    /// changed it since `w` last had it.
    pub(crate) fn save_draft(&self, w: Writer, id: &str, field: String) {
        let changed = {
            let mut convs = self.convs.lock();
            let Some(current) = convs.get(id).map(|m| m.draft.clone()) else {
                return;
            };
            let base = self
                .drafts
                .0
                .lock()
                .insert((w, id.to_string()), field.clone())
                .unwrap_or_else(|| current.clone());
            let draft = if current == base {
                field
            } else {
                merge_draft(&base, &field, &current).0
            };
            (draft != current).then(|| {
                convs.update(id, |m| m.draft = draft.clone());
                draft
            })
        };
        if let Some(text) = changed {
            self.emit(EngineEvent::Drafted {
                id: id.to_string(),
                text,
            });
        }
    }

    /// Front end `w` sent what its field held: what it had saved of it leaves the draft.
    pub(crate) fn sent_draft(&self, w: Writer, id: &str) {
        self.save_draft(w, id, String::new());
    }

    /// Files sent with a message leave the draft's files; those joined since stay.
    pub(crate) fn sent_files(&self, id: &str, sent: &[crate::files::Attachment]) {
        if sent.is_empty() {
            return;
        }
        let gone = |f: &crate::files::Attachment| sent.iter().any(|s| s.id == f.id);
        {
            let mut convs = self.convs.lock();
            if !convs.get(id).is_some_and(|m| m.files.iter().any(gone)) {
                return;
            }
            convs.update(id, |m| m.files.retain(|f| !gone(f)));
        }
        self.emit_conversations();
    }

    /// `text` back before what every front end's field holds (a message that could not go, what
    /// a stop took back, another process's draft lines: `EngineEvent::Draft`). Each one puts it
    /// in front of its field, as the conversation's draft got it: the draft as each one has it
    /// gets it in front too, so its next save does not take that text for another's and add it
    /// once more.
    pub(crate) fn draft_back(&self, id: &str, text: String) {
        for ((_, conv), base) in self.drafts.0.lock().iter_mut() {
            if conv == id {
                *base = put_before(&text, base);
            }
        }
        self.emit(EngineEvent::Draft {
            id: id.to_string(),
            text,
        });
    }

    /// Front end `w` went: the drafts as it had them go too (back, it says them again).
    pub(crate) fn forget_drafts(&self, w: Writer) {
        self.drafts.0.lock().retain(|(writer, _), _| *writer != w);
    }
}

/// `text` before `draft`, as text comes back to a draft and to a field (a blank line between).
pub(crate) fn put_before(text: &str, draft: &str) -> String {
    if draft.trim().is_empty() {
        text.to_string()
    } else {
        format!("{text}\n\n{draft}")
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::time::Duration;

    use alpaa_core::Pick;

    use super::*;
    use crate::config::Paths;
    use crate::{Engine, Options, demo};

    const TERMINAL: Writer = 7;

    fn engine(dir: &std::path::Path) -> (tokio::runtime::Runtime, Engine) {
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .unwrap();
        let options = Options {
            paths: Paths::in_dir(dir),
            factory: demo::factory(Duration::ZERO, None),
            pricer: Arc::new(|_: &Pick, _: &alpaa_core::Usage| 0),
            features: Default::default(),
        };
        let (engine, _rx) = Engine::start_on(rt.handle().clone(), options);
        (rt, engine)
    }

    fn draft(e: &Engine, id: &str) -> String {
        e.inner
            .convs
            .lock()
            .get(id)
            .map(|m| m.draft.clone())
            .unwrap()
    }

    /// Both type in the same conversation: neither text is lost, each save keeps the other's.
    #[test]
    fn two_front_ends_typing_keep_both_texts() {
        let dir = tempfile::tempdir().unwrap();
        let (_rt, e) = engine(dir.path());
        let id = e.create().id;
        e.inner.draft_seen(LOCAL, &id);
        e.inner.draft_seen(TERMINAL, &id);
        e.inner.save_draft(LOCAL, &id, "from the window".into());
        // The terminal never saw it: its text joins the window's.
        e.inner
            .save_draft(TERMINAL, &id, "from the terminal".into());
        assert_eq!(draft(&e, &id), "from the window\n\nfrom the terminal");
        // The window goes on typing from what it had: the terminal's text stays.
        e.inner
            .save_draft(LOCAL, &id, "from the window, longer".into());
        assert_eq!(
            draft(&e, &id),
            "from the terminal\n\nfrom the window, longer"
        );
    }

    /// A front end that took in the draft and deletes a line deletes it: it had it.
    #[test]
    fn deleting_what_was_taken_in_deletes_it() {
        let dir = tempfile::tempdir().unwrap();
        let (_rt, e) = engine(dir.path());
        let id = e.create().id;
        e.inner.draft_seen(TERMINAL, &id);
        e.inner
            .save_draft(LOCAL, &id, "keep\nthis line goes".into());
        // Taken in by the terminal (its field held nothing more): saved as its own.
        e.inner
            .save_draft(TERMINAL, &id, "keep\nthis line goes".into());
        e.inner.save_draft(TERMINAL, &id, "keep".into());
        assert_eq!(draft(&e, &id), "keep");
    }

    /// A stop gives text back before every field: a front end that kept typing saves its field
    /// with that text in front, and the draft has it once.
    #[test]
    fn text_given_back_is_never_added_twice() {
        let dir = tempfile::tempdir().unwrap();
        let (_rt, e) = engine(dir.path());
        let id = e.create().id;
        e.inner.draft_seen(LOCAL, &id);
        e.inner.save_draft(LOCAL, &id, "x".into());
        e.inner.draft_seen(TERMINAL, &id);
        // As a stop gives it back: the draft first, then every field.
        e.inner
            .convs
            .lock()
            .update(&id, |m| m.draft = put_before("hello", &m.draft));
        e.inner.draft_back(&id, "hello".into());
        // The terminal had typed " y" meanwhile, unsaved; it puts the text before its field.
        e.inner.save_draft(TERMINAL, &id, "hello\n\nx y".into());
        assert_eq!(draft(&e, &id), "hello\n\nx y");
    }

    /// A message sent from the window leaves the draft; what the terminal typed stays.
    #[test]
    fn a_message_sent_leaves_the_other_front_ends_text() {
        let dir = tempfile::tempdir().unwrap();
        let (_rt, e) = engine(dir.path());
        let id = e.create().id;
        e.inner.draft_seen(LOCAL, &id);
        e.inner.draft_seen(TERMINAL, &id);
        e.inner.save_draft(LOCAL, &id, "hello wor".into());
        e.inner.save_draft(TERMINAL, &id, "a note".into());
        // Sent with more typed than saved: the saved part goes all the same.
        e.send(&id, "hello world".into());
        assert_eq!(draft(&e, &id), "a note");
    }

    /// A message being edited is kept as a draft is, its chips too: back after a restart (or a
    /// crash), and gone once the edit ends.
    #[test]
    fn an_edit_in_progress_survives_a_restart() {
        let dir = tempfile::tempdir().unwrap();
        let edit = Some(crate::conversations::Edit {
            first: 0,
            text: "le texte modifié".into(),
            files: Some(vec![crate::files::Attachment {
                id: "ab".repeat(16),
                name: "Makefile".into(),
            }]),
        });
        let id = {
            let (_rt, e) = engine(dir.path());
            let id = e.create().id;
            e.set_edit(&id, edit.clone());
            e.shutdown();
            id
        };
        let (_rt, e) = engine(dir.path());
        let kept = |e: &Engine| {
            e.conversations()
                .into_iter()
                .find(|m| m.id == id)
                .unwrap()
                .edit
        };
        assert_eq!(kept(&e), edit);
        e.set_edit(&id, None);
        assert_eq!(kept(&e), None);
    }
}
