//! Completed child families leave the active list without ending their reusable conversations.

use crate::{
    Inner,
    conversations::{Conversations, Meta},
};

pub(super) fn branch_root<'a>(convs: &'a Conversations, id: &'a str) -> Option<&'a Meta> {
    let parent = |id| convs.get(id)?.parent.as_ref().map(|p| p.id.as_str());
    let (mut at, mut fast) = (Some(id), Some(id));
    while let Some(id) = at {
        let m = convs.get(id)?;
        if m.parent.is_none() {
            return Some(m);
        }
        at = parent(id);
        fast = fast.and_then(parent).and_then(parent);
        if at.is_some() && at == fast {
            return None;
        }
    }
    None
}

pub(super) fn reaches(convs: &Conversations, id: &str, ancestor: &str, launches: bool) -> bool {
    let parent = |id| {
        let m = convs.get(id)?;
        m.parent
            .as_ref()
            .map(|p| p.id.as_str())
            .or_else(|| launches.then_some(m.launched_by.as_deref()).flatten())
    };
    let (mut at, mut fast) = (Some(id), Some(id));
    while let Some(id) = at {
        if id == ancestor {
            return true;
        }
        at = parent(id);
        fast = fast.and_then(parent).and_then(parent);
        if at.is_some() && at == fast {
            break;
        }
    }
    false
}

fn pending(m: &Meta) -> bool {
    !m.queue.is_empty()
        || !m.mail.is_empty()
        || m.sending.iter().any(|s| !s.taken && !s.returned)
        || !m.wakes.is_empty()
        || crate::questions::waits_for_user(m)
        || m.goal
            .as_ref()
            .is_some_and(|g| g.state != crate::goal::GoalState::Done)
}

impl Inner {
    pub(super) fn archive_finished_child(&self, id: &str) {
        // A new admission cannot race the final activity check and metadata update.
        let _launch = self.subchats.launching.lock();
        if self.at_work(id) || self.jobs.runs(id) || self.approvals.waits(id) {
            return;
        }
        let changed = {
            let mut convs = self.convs.lock();
            let Some(root) = branch_root(&convs, id).filter(|m| m.launched_by.is_some()) else {
                return;
            };
            if convs.iter().any(|m| {
                m.trashed.is_none()
                    && reaches(&convs, &m.id, &root.id, true)
                    && (pending(m)
                        || m.id != id
                            && (self.subagent_active(m)
                                || self.subchats.failing.lock().contains(&m.id)))
            }) {
                return;
            }
            // Only family ids survive the borrow while metadata is updated. No meta or journal
            // is cloned; the same vector archives the root and its inactive branches atomically.
            let family: Vec<String> = convs
                .iter()
                .filter(|m| !m.settled && reaches(&convs, &m.id, &root.id, false))
                .map(|m| m.id.clone())
                .collect();
            let changed = !family.is_empty();
            for id in family {
                convs.update(&id, |m| {
                    m.settled = true;
                    m.back = None;
                });
            }
            changed
        };
        if changed {
            self.emit_conversations();
        }
    }
}
