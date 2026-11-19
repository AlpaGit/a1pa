//! The badge on a1pa's button in the taskbar (`crate::badge`) follows the list: what waits for the
//! user among the conversations of the list (never the sub-agents attached to a track; what waits
//! in one rises to its parent, as on its row).

use std::time::Duration;

use alpaa_engine::conversations::Meta;
use alpaa_engine::subchats::track::Tracks;
use gpui::{Context, Window};

use super::Workspace;
use crate::badge::Tally;
use crate::family::Family;
use crate::model::{Model, Thread};

/// How long the badge waits before it reads the list: a burst of changes is read once, and a
/// turn that ends as the queue's next one starts leaves the button as it was.
const SETTLE: Duration = Duration::from_millis(300);

impl Workspace {
    /// Something the badge says may have changed: it reads the list again, a moment later.
    pub(super) fn follow_badge(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.badge_planned {
            return;
        }
        self.badge_planned = true;
        // Detached: it ends with the window, and the flag stops a second one meanwhile.
        cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(SETTLE).await;
            this.update_in(cx, |this, window, cx| {
                this.badge_planned = false;
                let tally = this.tally(cx);
                if tally != this.badge {
                    this.badge = tally;
                    crate::badge::show(window, tally);
                }
            })
            .ok();
        })
        .detach();
    }

    /// What the badge says now.
    fn tally(&self, cx: &Context<Self>) -> Tally {
        let model = self.model.read(cx);
        // What calls the user in the tracks, risen to the conversation of the list above it.
        // Allocated: the ids, borrowed, once per reading.
        let risen = Tracks::new(&model.list).risen(&model.list, |m| calls_user(model, m));
        // The list's conversations, by family of branches: the children of a track are not.
        // Allocated: made once per reading, at most one per `SETTLE` after a change; the list's
        // rows hold only the families they show (a folded project or "Show more" hides some).
        let families = model.families();
        Tally::of(families.iter().map(|f| {
            family_calls_user(model, f) || f.members.iter().any(|m| risen.contains(m.as_str()))
        }))
    }
}

/// Whether a family of branches waits on the user, as the notifications have it
/// (`alpaa_engine::notify`): one of its branches asks (an approval, a question, whether the agent
/// waits on it or went on), shows a failure only the user repairs or a reply cut, or its latest
/// has a goal blocked on the user's answer. A failure that repairs itself (a limit, a breakdown)
/// calls nobody: the list's marks say it. The list's own wait mark is not this one.
fn family_calls_user(model: &Model, f: &Family) -> bool {
    f.members
        .iter()
        .any(|m| thread_calls_user(model.threads.get(m)))
        || meta_calls_user(&f.latest)
}

/// The same, for one conversation (a child in a track).
fn calls_user(model: &Model, m: &Meta) -> bool {
    thread_calls_user(model.threads.get(&m.id)) || meta_calls_user(m)
}

/// What its thread shows: an approval or a question of its CLI open, a failure that calls the
/// user back.
fn thread_calls_user(t: Option<&Thread>) -> bool {
    t.is_some_and(|t| {
        t.asks.waits()
            || t.failure
                .as_ref()
                .is_some_and(|f| alpaa_engine::notify::failure_calls_user(f.kind))
    })
}

/// What its meta says: a question of the agent open, a goal blocked on the user's answer.
fn meta_calls_user(m: &Meta) -> bool {
    alpaa_engine::questions::asks_user(m) || alpaa_engine::goal::waits_for_user(m.goal.as_ref())
}

#[cfg(test)]
mod tests {
    use alpaa_engine::{Failure, FailureKind};

    use super::*;

    /// A failure only the user repairs, or a reply cut, calls the user back; one that repairs
    /// itself (a limit, a breakdown) leaves the button bare, as a quiet thread does.
    #[test]
    fn only_a_failure_the_user_repairs_reaches_the_badge() {
        let failed = |kind| {
            let mut t = Thread::default();
            t.failure = Some(Failure {
                kind,
                text: String::new(),
                connector: None,
            });
            t
        };
        assert!(thread_calls_user(Some(&failed(FailureKind::Auth))));
        assert!(thread_calls_user(Some(&failed(FailureKind::Cut))));
        assert!(!thread_calls_user(Some(&failed(FailureKind::Limit))));
        assert!(!thread_calls_user(Some(&failed(FailureKind::Down))));
        assert!(!thread_calls_user(Some(&Thread::default())));
        assert!(!thread_calls_user(None));
    }
}
