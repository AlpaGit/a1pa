//! Forks (docs/MEMORY.md §8): a conversation copied as it stands, or through one of its
//! messages, into a new one that goes on beside it. The user forks from the palette, the list or
//! a message (`Engine::fork`); an agent forks its own conversation to explore another path
//! (`fork_chat`, `subchats::fork`), the fork then reporting to it as a sub-conversation does.
//!
//! A fork is a conversation of its own (`Meta::forked`), never a branch of its original's family:
//! its own row in the list, or its launcher's track. Its journal reads its past in the
//! original's, as a branch's does (`chat::past`): nothing of it is copied. It takes the
//! original's model and account, folders, mode, settings and tools (its first turn reads the
//! same cache), never its draft, its goal, its wake-ups nor its children (the original goes on
//! with them). The agent's own session goes along as a copy where its provider copies sessions
//! (`Native::fork`), and holds nothing past the cut; else the fork starts a session of its own,
//! handed the chat so far (docs/MEMORY.md §9 bis).

pub mod said;

#[cfg(test)]
mod tests;

use std::sync::Arc;

use crate::conversations::{Meta, Parent, Session};
use crate::{Engine, Inner};

/// Whether a fork is offered from conversation `meta`, `count` messages long as the interface
/// knows it (None: not read yet): one that holds something (or may), never a room. The same rule
/// in every interface.
pub fn offered(meta: &Meta, count: Option<u64>) -> bool {
    meta.room.is_none() && count.is_none_or(|n| n > 0)
}

/// Where a conversation is forked, read before the fork is made.
pub(crate) struct Cut {
    /// The fork's first own page: the original's pages before it are its past.
    pub at: u64,
    /// The agent's own session, to go on as a copy; None: the fork starts its own.
    pub session: Option<Session>,
}

impl Inner {
    /// Where conversation `id` is forked: through message `through`, its last page included
    /// (None, or a message past the end: all of it as it stands). None: no such conversation, a
    /// room (no turn runs there), or its journal does not open.
    pub(crate) async fn fork_cut(self: &Arc<Self>, id: &str, through: Option<u64>) -> Option<Cut> {
        if self.convs.lock().get(id).is_none_or(|m| m.room.is_some()) {
            return None;
        }
        let chat = self.chat_urgent(id).await?;
        let count = chat.mem.count();
        let at = match through {
            Some(m) if m < count => {
                let mut end = m;
                while chat.mem.message(end).is_some_and(|r| r.more) {
                    end += 1;
                }
                (end + 1).min(count)
            }
            _ => count,
        };
        // A turn at work has sent its messages to its session already: a copy of it made now
        // holds them all.
        // TEMP: the real trial of a copied session with Claude Code, Codex and an ACP agent, one
        // copied while its turn is at work too (the agent's own `fork_chat`: the copy holds a
        // tool call without its result), checked against the fakes only (waits for: the user's
        // approval of a real trial with their accounts)
        let whole = at == count && self.at_work(id);
        let session = self
            .convs
            .lock()
            .get(id)
            .and_then(|m| m.sessions.session.as_ref())
            // A session that took part past the cut would bring the original's later words.
            .filter(|s| s.upto <= at)
            // Cloned: the fork keeps its own copy (a few dozen bytes).
            .cloned()
            .map(|s| Session {
                upto: if whole { at } else { s.upto },
                ..s
            });
        Some(Cut { at, session })
    }

    /// Conversation `id` forked at `cut`, titled `title`: the new conversation's meta, told to
    /// every interface. None: `id` is gone, or a room.
    pub(crate) fn fork_from(&self, id: &str, cut: Cut, title: String) -> Option<Meta> {
        let mut convs = self.convs.lock();
        let parent = convs.get(id).filter(|m| m.room.is_none())?;
        // Cloned: the fork keeps its own copy of what it takes (a few short values).
        let (pick, folders, profile) = (
            parent.pick.clone(),
            parent.folders.clone(),
            parent.profile.clone(),
        );
        let marks: Vec<_> = parent
            .marks
            .iter()
            .filter(|m| m.at < cut.at)
            // Cloned: the marks before the cut say who answered its past.
            .cloned()
            .collect();
        // Plan as the user turned it on goes on with the mode it goes back to, not its plan.
        let plan = parent.plan.map(|p| crate::plus::plan::PlanWait {
            back: p.back,
            ready: None,
        });
        // Copied: a few plain values.
        let (prompt, late, mode, review, web, unreleased, answers, subagents, python, by_hand) = (
            parent.prompt,
            (parent.background_tools, parent.late_tools),
            parent.mode,
            parent.review,
            parent.web,
            parent.unreleased,
            parent.auto_answers,
            parent.subagents,
            parent.python_only,
            parent.by_hand,
        );
        let made = convs.create(pick, None, title, folders);
        let meta = convs.update(&made.id, |m| {
            // Owned: the fork names its original.
            m.forked = Some(Parent {
                id: id.to_string(),
                at: cut.at,
            });
            // Its tools as its original's: its first turn reads the same cache.
            m.prompt = prompt;
            (m.background_tools, m.late_tools) = late;
            m.mode = mode;
            m.plan = plan;
            m.review = review;
            m.web = web;
            m.unreleased = unreleased;
            m.auto_answers = answers;
            m.subagents = subagents;
            m.python_only = python;
            m.by_hand = by_hand;
            m.profile = profile;
            m.marks = marks;
            m.sessions.fork = cut.session.is_some();
            m.sessions.session = cut.session;
        });
        drop(convs);
        self.emit_conversations();
        meta
    }
}

impl Engine {
    /// Conversation `id` forked by the user: through message `through` (its last page included;
    /// None: as it stands), titled from its own title. Resolves to the fork's meta once made (on
    /// the engine's runtime: its journal opens off the caller's thread); None: no such
    /// conversation, a room, or its journal does not open.
    pub fn fork(
        &self,
        id: &str,
        through: Option<u64>,
    ) -> impl Future<Output = Option<Meta>> + Send + use<> {
        // Shared with the task; the id owned for it.
        let (inner, id) = (Arc::clone(&self.inner), id.to_string());
        let (tx, rx) = tokio::sync::oneshot::channel();
        self.inner.rt.spawn(async move {
            let made = match inner.fork_cut(&id, through).await {
                Some(cut) => {
                    // Copied: the title out of the list's lock.
                    let title = inner.convs.lock().get(&id).map(|m| m.title.clone());
                    title.and_then(|t| inner.fork_from(&id, cut, said::named(&t)))
                }
                None => None,
            };
            let _ = tx.send(made);
        });
        async move { rx.await.ok().flatten() }
    }
}
