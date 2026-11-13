//! When a conversation rests, for a command that waits on it (`wait`, `run`, `send`): not at the
//! first end of a turn, but once nothing it holds leads to another turn on its own: no turn at
//! work, judged, waiting to ask again or following a turn (its report, its reviewer,
//! `chat::Following`), nothing queued, on its way or in its mail, and none of the conversations it
//! started (or theirs) in any of these states, since their reports open a turn of its own (a
//! reviewer's among them), and none of the work lists it coordinates with items still to do.
//! A question a1pa's `ask` tool left for the user does not keep it: the agent went on without the
//! answer. An approval asked, or a CLI's question that holds its call, keeps it, and is told; so
//! is a turn waiting to ask again, and work left in the background, whose end opens another turn
//! later.

use crate::Inner;

/// How deep the conversations started by others are followed (a chain of children).
const DEPTH: usize = 64;

/// Where a conversation stands for a command that waits on it. Copied: four flags.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Rest {
    pub rest: bool,
    /// It or one it waits on asks the user's approval.
    pub asks: bool,
    /// It or one it waits on waits to ask again on its own (a usage limit, an outage).
    pub waiting: bool,
    /// Work it left in the background still runs: its end opens another turn.
    pub jobs: bool,
}

impl Inner {
    /// Where conversation `id` stands for a command that waits on it.
    pub(crate) fn rest_of(&self, id: &str) -> Rest {
        // Owned: the ids looked at, past the list's lock (a few: the conversation and its
        // children); each level's found under one hold of the lock.
        let mut level = vec![id.to_string()];
        let mut out = Rest {
            rest: true,
            jobs: !self.jobs.of(id).is_empty(),
            ..Rest::default()
        };
        for _ in 0..DEPTH {
            if level.is_empty() {
                break;
            }
            // Owned: the next level's ids, read under the lock.
            let (held, next): (bool, Vec<String>) = {
                let convs = self.convs.lock();
                let held = level.iter().any(|c| {
                    convs.get(c).is_some_and(|m| {
                        !m.queue.is_empty() || !m.mail.is_empty() || !m.sending.is_empty()
                    })
                });
                // A question of a CLI that holds its call waits for the user, as an approval.
                if level
                    .iter()
                    .any(|c| convs.get(c).is_some_and(crate::questions::waits_for_user))
                {
                    out.asks = true;
                }
                let next = convs
                    .iter()
                    .filter(|m| m.trashed.is_none())
                    .filter(|m| {
                        m.launched_by
                            .as_deref()
                            .is_some_and(|by| level.iter().any(|c| c == by))
                    })
                    .map(|m| m.id.clone())
                    .collect();
                (held, next)
            };
            // A work list it coordinates, running with items still to do: its next item opens a
            // turn soon, behind a lock the turn's end does not hold (an item done waits on its
            // reviewer, a child; one no reviewer can read stays done, and would keep it forever).
            let leads = !self
                .worklists
                .each(|l| {
                    let mine = l.running
                        && !l.trashed
                        && l.coordinator
                            .as_deref()
                            .is_some_and(|c| level.iter().any(|x| x == c));
                    let open = l.items.iter().any(|i| {
                        matches!(
                            i.state,
                            crate::worklists::State::Todo | crate::worklists::State::Doing
                        )
                    });
                    (mine && open).then_some(())
                })
                .is_empty();
            if held || leads {
                out.rest = false;
            }
            for c in &level {
                if self.approvals.waits(c) {
                    out.asks = true;
                }
                let (quiet, waiting) = self.quiet(c);
                out.rest &= quiet;
                out.waiting |= waiting;
            }
            level = next;
        }
        out
    }

    /// Whether conversation `id` has no turn at work, being judged (its goal), followed (`Following`) or
    /// waiting to ask again, and nothing on its way to its journal; and whether it waits to ask
    /// again at its time.
    fn quiet(&self, id: &str) -> (bool, bool) {
        let logging = self.lanes.lock().get(id).is_some_and(|l| !l.is_empty());
        let began = self.began.lock().contains_key(id);
        // Shared with this read: the conversation's state, taken alone.
        let chat = self.chats.lock().get(id).map(std::sync::Arc::clone);
        let (busy, calm) = chat.map_or((false, true), |c| {
            let st = c.st.lock();
            let calm = st.asking.is_none() && st.judge.is_none() && st.following == 0;
            (st.busy, calm)
        });
        // Not at work, not calling, its turn begun: waiting to ask again at its time.
        let waiting = began && !busy && !logging;
        (calm && !busy && !logging && !began, waiting)
    }
}
