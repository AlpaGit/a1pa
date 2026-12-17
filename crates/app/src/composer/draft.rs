//! The draft (AGENTS.md §3: what was typed is never lost): each conversation's, back in the
//! field when it is shown, saved at each keystroke, and joined by what the engine gives back (a
//! message that could not go, a queue a stop returns). What comes back while the user types
//! waits for them to pause (the focus guard), in the draft meanwhile.
//!
//! The same conversation may be open in a terminal too (one engine, `alpaa_engine::host`): what
//! it saves comes as `EngineEvent::Drafted`, and the field takes it in only if it holds nothing
//! this window has not saved yet, once the user pauses; else the field keeps its text, and its
//! next save keeps both (the rule: `alpaa_engine` drafts).

use std::collections::HashMap;
use std::time::{Duration, Instant};

use alpaa_engine::Engine;
use gpui::{App, Context, Global};

use super::Composer;
use crate::guard;
use crate::model::{Change, Model};

/// How long after a conversation's last keystroke its draft goes to the engine (which writes it
/// off the UI thread): a burst of keys costs one write.
pub(super) const SAVE_AFTER: Duration = Duration::from_millis(400);

/// The drafts typed and not handed to the engine yet, by conversation: quitting or closing the
/// window hands them over at once, so the last keystrokes are never lost.
#[derive(Default)]
pub struct PendingDrafts(HashMap<String, String>);

impl Global for PendingDrafts {}

impl PendingDrafts {
    fn take_all(&mut self) -> Vec<(String, String)> {
        let mut all: Vec<(String, String)> = self.0.drain().collect();
        all.sort();
        all
    }
}

/// A conversation's draft as another front end left it (`text`, the latest the list holds):
/// taken in by this window unless it holds text not saved yet, and never while the user types
/// (it is tried again once they pause). Taken in, it is saved as this window's own.
pub fn drafted(model: &mut Model, id: String, text: String, cx: &mut Context<Model>) {
    // A newer one came meanwhile: that one counts.
    if model.meta(&id).is_none_or(|m| m.draft != text) {
        return;
    }
    if cx.default_global::<PendingDrafts>().0.contains_key(&id)
        || model.drafts.get(&id) == Some(&text)
    {
        return;
    }
    if let Some(left) = guard::typing_for(model.typed_at, Instant::now()) {
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(left).await;
            this.update(cx, |m, cx| drafted(m, id, text, cx)).ok();
        })
        .detach();
        return;
    }
    model.drafts.insert(id.clone(), text.clone());
    model.engine.set_draft(&id, text);
    cx.emit(Change::Draft(id));
}

/// Conversation `id`'s draft and edit still waiting for their moment, to the engine now (the
/// composer that waited for it goes: its pane closed).
pub(super) fn hand_over(id: &str, engine: &Engine, cx: &mut App) {
    if let Some(text) = cx.default_global::<PendingDrafts>().0.remove(id) {
        engine.set_draft(id, text);
    }
    if let Some(edit) = cx
        .default_global::<super::edit::PendingEdits>()
        .0
        .remove(id)
    {
        engine.set_edit(id, Some(edit));
    }
}

/// Every draft and edit still waiting for its moment, to the engine now (the app quits, its
/// window closes). The engine's `shutdown` then writes them.
pub fn flush_drafts(engine: &Engine, cx: &mut App) {
    for (id, text) in cx.default_global::<PendingDrafts>().take_all() {
        engine.set_draft(&id, text);
    }
    // And the edits in progress, as typed.
    let edits = std::mem::take(&mut cx.default_global::<super::edit::PendingEdits>().0);
    for (id, edit) in edits {
        engine.set_edit(&id, Some(edit));
    }
}

impl Composer {
    /// The draft of its pane's conversation: when the pane shows another, its own comes back in
    /// the field. Text given back by the engine comes through `draft_came_back`, never from the
    /// meta here: a copy of the meta older than the last send would put the text just sent back.
    /// A room's field says how to speak to its members: set when what is shown becomes a
    /// room or stops being one, never at each change of the list.
    fn follow_hint(&mut self, cx: &mut Context<Self>) {
        let room = self.in_room(cx);
        if room == self.hint_of_room {
            return;
        }
        self.hint_of_room = room;
        let hint: fn() -> &'static str = match room {
            true => alpaa_engine::rooms::said::room_hint,
            false => crate::strings::composer_placeholder,
        };
        self.input
            .update(cx, |input, cx| input.set_placeholder_fn(hint, cx));
    }

    pub(super) fn follow_conversation(&mut self, cx: &mut Context<Self>) {
        // Its pane closed: nothing moves, the window sets its draft and edit aside (`set_aside`).
        if self.model.read(cx).panes.index_of(self.pane).is_none() {
            return;
        }
        // Copied: the field follows it until the pane shows another.
        let current = self.model.read(cx).pane_conv(self.pane).cloned();
        if current == self.draft_of {
            // A room just made is known as one when the list brings its meta.
            self.follow_hint(cx);
            return;
        }
        // The messages to go to were the conversation left's.
        if self.goto.take().is_some() {
            cx.notify();
        }
        // An edit in progress waits aside with its conversation, and comes back with it, in
        // whichever pane shows it next (AGENTS.md §3: what was typed is never lost).
        if let (Some(left), Some((first, _))) = (self.draft_of.clone(), self.editing.take()) {
            let text = self.field_text(cx);
            self.model
                .update(cx, |m, _| m.edits_aside.insert(left, (first, text)));
        }
        // The app's copy is current to the keystroke; the meta's is the draft of a
        // conversation not typed in since the app started.
        let draft = {
            let model = self.model.read(cx);
            current
                .as_ref()
                .and_then(|id| {
                    model
                        .drafts
                        .get(id)
                        .cloned()
                        .or_else(|| model.meta(id).map(|m| m.draft.clone()))
                })
                .unwrap_or_default()
        };
        let edit = current
            .as_ref()
            .and_then(|id| self.model.update(cx, |m, _| m.edits_aside.remove(id)));
        // Coming from no conversation (the first launch, the one shown deleted), what was typed
        // goes with the one that comes when it has no draft of its own: a folder, a file or a
        // context just made it, and nothing typed is lost (AGENTS.md §3).
        let carried = (self.draft_of.is_none() && current.is_some() && draft.is_empty())
            .then(|| self.field_text(cx))
            .filter(|t| !t.is_empty() && edit.is_none());
        self.draft_of = current;
        // The work an output was open for belongs to the conversation before.
        self.jobs_shown(cx);
        self.follow_hint(cx);
        self.held_back = None;
        self._held_until_pause = None;
        let carry = carried.is_some();
        let text = match edit {
            // The draft waits aside again, as when the edit began.
            Some((first, text)) => {
                self.editing = Some((first, draft));
                text
            }
            None => {
                self.editing = None;
                carried.unwrap_or(draft)
            }
        };
        // It comes in unfolded: the pastes known for it fold again (`folds`).
        self.show(text, cx);
        if carry {
            self.save_draft(cx);
        }
    }

    /// A message that could not go is back in its draft: the field shows it at once, unless the
    /// user is typing (it then waits for them to pause), and the draft waiting aside during an
    /// edit takes it.
    pub(super) fn draft_came_back(&mut self, id: &str, cx: &mut Context<Self>) {
        if self.draft_of.as_deref() != Some(id) {
            return;
        }
        let (draft, typing) = {
            let m = self.model.read(cx);
            let draft = m.drafts.get(id).cloned().unwrap_or_default();
            (draft, guard::typing_for(m.typed_at, Instant::now()))
        };
        if let Some((_, stash)) = &mut self.editing {
            *stash = draft;
            cx.notify();
            return;
        }
        let field = self.field_text(cx);
        match typing.zip(guard::given_back(&draft, &field)) {
            // It would move the caret under their fingers and ride along with the Enter they
            // are about to press.
            Some((left, back)) => {
                self.held_back = Some(back.to_string());
                self.land_after(left, cx);
            }
            None => {
                self.held_back = None;
                self._held_until_pause = None;
                if draft != field {
                    // The pastes it still holds stay folded.
                    self.show(draft, cx);
                }
            }
        }
        cx.notify();
    }

    fn land_after(&mut self, wait: Duration, cx: &mut Context<Self>) {
        self._held_until_pause = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(wait).await;
            this.update(cx, |this, cx| this.land_held(cx)).ok();
        }));
    }

    /// The user paused: what came back while they typed lands in the field, before what they
    /// wrote (the draft already holds it so).
    fn land_held(&mut self, cx: &mut Context<Self>) {
        let typing = guard::typing_for(self.model.read(cx).typed_at, Instant::now());
        if let Some(left) = typing {
            self.land_after(left, cx);
            return;
        }
        self._held_until_pause = None;
        if let Some(back) = self.held_back.take() {
            let text = guard::join(&back, &self.field_text(cx));
            self.show(text, cx);
            cx.notify();
        }
    }

    /// The conversation's draft as it stands: the field, after what came back while the user
    /// typed and waits to land.
    pub(super) fn draft_text(&self, cx: &App) -> String {
        let field = self.field_text(cx);
        match &self.held_back {
            Some(back) => guard::join(back, &field),
            None => field,
        }
    }

    /// The field's text as it stands for everything but its display: its long pastes unfolded
    /// (`folds`).
    pub(super) fn field_text(&self, cx: &App) -> String {
        // Owned: what reads it keeps it (a send, a draft, a queued message).
        self.input.read(cx).full_text().into_owned()
    }

    /// Shows `text` in the field (caret at the end, history cleared), the pastes known for its
    /// conversation folded again: every text that comes back to the field goes through here.
    pub(super) fn show(&mut self, text: String, cx: &mut Context<Self>) {
        let folds = cx
            .try_global::<super::folds::Known>()
            .map(|known| known.fold(self.draft_of.as_deref(), &text))
            // No paste folded yet in this run: nothing to fold again.
            .unwrap_or_default();
        self.input
            .update(cx, |i, cx| i.set_text_folded(&text, folds, cx));
    }

    /// Replaces the field's text programmatically (e.g. a prepared project request) and persists
    /// it as the conversation's draft so nothing is lost.
    pub fn prefill_draft(&mut self, text: String, cx: &mut Context<Self>) {
        self.show(text, cx);
        self.save_draft(cx);
        cx.notify();
    }

    /// Keeps the draft: at once for the app, on disk a moment after the last keystroke.
    pub(super) fn save_draft(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.draft_of.clone() else {
            return;
        };
        let text = self.draft_text(cx);
        self.model.update(cx, |m, _| {
            m.drafts.insert(id.clone(), text.clone());
        });
        cx.default_global::<PendingDrafts>()
            .0
            .insert(id.clone(), text);
        let engine = self.model.read(cx).engine.clone();
        let save = cx.spawn({
            let id = id.clone();
            async move |_, cx| {
                cx.background_executor().timer(SAVE_AFTER).await;
                cx.update(|cx| {
                    if let Some(text) = cx.default_global::<PendingDrafts>().0.remove(&id) {
                        engine.set_draft(&id, text);
                    }
                })
                .ok();
            }
        });
        // A new keystroke in the same conversation waits again; another conversation's wait
        // goes on.
        self.draft_saves.insert(id, save);
    }

    /// The field once a message went: empty, or holding what came back while it was typed. The
    /// app's own copy of the draft says so at once (an older copy of the meta must never put the
    /// text just sent back); the engine's, once the message is in its hands (`after_send`).
    pub(super) fn leave_field(&mut self, id: &str, cx: &mut Context<Self>) -> String {
        let rest = self.held_back.take().unwrap_or_default();
        self._held_until_pause = None;
        // The text that went is no longer a draft: its pending save goes too.
        self.draft_saves.remove(id);
        cx.default_global::<PendingDrafts>().0.remove(id);
        // Copied: the field shows it, the model keeps it as the draft.
        self.show(rest.clone(), cx);
        self.model.update(cx, |m, _| {
            m.drafts.insert(id.to_string(), rest.clone());
        });
        rest
    }

    /// Sending cleared the engine's draft: what the field holds now is the draft.
    pub(super) fn after_send(&self, id: &str, rest: String, cx: &App) {
        if !rest.is_empty() {
            self.model.read(cx).engine.set_draft(id, rest);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two conversations typed in turn: both drafts wait, each its latest text, and a flush
    /// hands over every one, once.
    #[test]
    fn every_pending_draft_is_handed_over_once() {
        let mut pending = PendingDrafts::default();
        pending.0.insert("a".into(), "brouillon".into());
        pending.0.insert("b".into(), "x".into());
        pending.0.insert("a".into(), "brouillon perdu".into());
        assert_eq!(
            pending.take_all(),
            vec![
                ("a".to_string(), "brouillon perdu".to_string()),
                ("b".to_string(), "x".to_string()),
            ]
        );
        assert!(pending.take_all().is_empty());
    }
}
