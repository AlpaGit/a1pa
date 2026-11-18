//! Branches (docs/MEMORY.md §8): a conversation forked before one of its messages, an edit or a
//! new answer on it, or the same message answered by another model (`fan`).

use std::sync::Arc;

use alpaa_core::Pick;

use crate::conversations::{self, Meta, Parent};
use crate::drafts::Writer;
use crate::{Edited, EngineEvent, Inner, attach, chat};

impl Inner {
    /// A branch of `id` cut before message `at` (`Engine::branch_as`); its opening told to front
    /// end `w` (None: to none, a branch nobody shows yet). With `fan`, it is a message sent to
    /// several models at once (`fan`): answered by that model, the change marked where the branch
    /// starts so its thread says which model answers, with no goal of its own (the conversation
    /// keeps working on it), and in its folders read only (Plan): the conversation's own model is
    /// the one that changes its files.
    pub(crate) fn branch_on(
        self: &Arc<Self>,
        w: Option<Writer>,
        id: &str,
        at: u64,
        edit: Option<Edited>,
        fan: Option<Pick>,
    ) -> Option<Meta> {
        let parent = self.convs.lock().get(id).cloned()?;
        // A room is never forked: an edit or a relaunch there would start a turn where none
        // ever runs (docs/MEMORY.md §7.8).
        if parent.room.is_some() {
            return None;
        }
        // Cloned: the branch keeps its own pick (a connector's id and a model's name).
        let own = fan.clone().or_else(|| parent.pick.clone());
        let meta = self.convs.lock().create(
            own,
            Some(Parent {
                id: id.to_string(),
                at,
            }),
            parent.title.clone(),
            // A branch works in the same folders as the conversation it forks.
            parent.folders.clone(),
        );
        let meta = self.inherit_marks(meta, &parent.marks, at);
        // Before the message on the other model, or before its new answer.
        let meta = match (&parent.pick, &fan) {
            (Some(from), Some(to)) => self.mark_branch(meta, at, from, to, edit.is_none()),
            _ => meta,
        };
        // And its Smart-Compact: its choice, and where it changed before the cut.
        let meta = self.inherit_smart(meta, &parent, at);
        // And in its mode, its agent's profile, and its goal (not one met): the branch's first
        // turn is reviewed at its end.
        let goal = parent
            .goal
            .as_ref()
            .filter(|g| g.state != crate::goal::GoalState::Done && fan.is_none())
            .map(|g| crate::goal::Goal {
                checking: false,
                // Cloned: the branch keeps its own copy of the objective.
                ..g.clone()
            });
        let mode = match fan {
            Some(_) if !parent.folders.is_empty() => Some(alpaa_core::Mode::Full),
            _ => parent.mode,
        };
        // A branch the user goes on in keeps Plan as the user turned it on, the mode it goes
        // back to with it; a message's answer on another model is in Plan by a1pa's doing.
        let plan = match fan {
            None if mode == Some(alpaa_core::Mode::Plan) => {
                parent.plan.map(|p| crate::plus::plan::PlanWait {
                    back: p.back,
                    ready: None,
                })
            }
            _ => None,
        };
        let meta = if mode.is_some()
            || parent.profile.is_some()
            || goal.is_some()
            || parent.review.is_some()
            || parent.web.is_some()
            || parent.unreleased
            || parent.subagents.is_some()
            || parent.python_only
        {
            self.convs
                .lock()
                .update(&meta.id, |m| {
                    m.mode = mode;
                    m.plan = plan;
                    m.review = parent.review;
                    m.subagents = parent.subagents;
                    m.python_only = parent.python_only;
                    // The user's word on the provider's web search: the branch keeps its
                    // parent's tools, and so its cache.
                    m.web = parent.web;
                    m.unreleased = parent.unreleased;
                    // Cloned: the branch keeps its own (a connector's id and a profile's).
                    m.profile = parent.profile.clone();
                    m.goal = goal;
                })
                .unwrap_or(meta)
        } else {
            meta
        };
        // Its wake-ups go with a branch the user goes on in (an edit, a new answer): the
        // conversation it forks wakes no more. A message's answer on another model leaves them,
        // the user staying where the message was sent (decision of 2026-11-11).
        let meta = match fan.is_none() && !parent.wakes.is_empty() {
            true => {
                let mut convs = self.convs.lock();
                convs.update(id, |m| m.wakes.clear());
                convs
                    .update(&meta.id, |m| {
                        // Cloned: the branch keeps the parent's wake-ups as they were.
                        m.wakes = parent.wakes.clone();
                        for w in &mut m.wakes {
                            w.waiting = false;
                        }
                    })
                    .unwrap_or(meta)
            }
            false => meta,
        };
        self.emit_conversations();
        let regenerate = edit.is_none();
        let out = match edit {
            None => None,
            Some(Edited::Out(out)) => Some(out),
            Some(Edited::Words(text)) => {
                // Words alone: the message's images stay with it (read in the conversation it
                // forks, open since the user edits one of its messages).
                let images = self.images_of(id, at);
                let files = attach::back(&self.files, &images);
                Some(conversations::Out { text, files })
            }
        };
        if let Some(out) = out {
            self.post(&meta.id, out, None);
        }
        // A message's answer on another model: listed with its conversation's last message, so a
        // stop of the conversation reaches it (`fan`).
        let fanned = fan.is_some() && regenerate;
        if fanned && let Some(list) = self.fanned.lock().get_mut(id) {
            // Copied: the list names the branch until the conversation's next message.
            list.push(meta.id.clone());
        }
        // Owned: the opening's task checks the list under the parent's id.
        let parent_id = id.to_string();
        // Shared with the opening's task, which outlives this call; the branch's id copied for it.
        let (inner, bid) = (Arc::clone(self), meta.id.clone());
        self.rt.spawn(async move {
            if let Some(chat) = inner.chat(&bid).await
                && let Some(w) = w
            {
                inner.events.send_to(
                    w,
                    EngineEvent::Opened {
                        id: bid.clone(),
                        count: chat.mem.count(),
                    },
                );
            }
            // Stopped before it began (`take_fanned`): it stays unanswered.
            let stopped = fanned
                && !inner
                    .fanned
                    .lock()
                    .get(&parent_id)
                    .is_some_and(|l| l.contains(&bid));
            if regenerate && !stopped {
                chat::regenerate(&inner, &bid).await;
            }
        });
        Some(meta)
    }
}
