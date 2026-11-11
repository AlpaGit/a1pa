//! The commit, from the message field: the main action proposes it (with a push when it does);
//! an empty field has a quick model write the message first (`message`), else, with no model at
//! hand, a message is written from what the commit carries; the field's message goes once the
//! commit went through, unless the user typed another meanwhile.

use std::time::Duration;

use alpaa_engine::git::{Next, Op, Probe};
use gpui::Context;

use super::{GitPanel, rows};
use crate::strings as s;

/// How long a success shows in the main button.
const DONE_FOR: Duration = Duration::from_millis(1500);

impl GitPanel {
    /// An action the user ran in the folder shown ended: once through, the main button says so a
    /// moment, in its place, then shows what comes next.
    pub(super) fn note_done(&mut self, cx: &mut Context<Self>) {
        let Some(folder) = self.shown.clone() else {
            return;
        };
        let Some(repo) = self.model.read(cx).repos.get(&folder).cloned() else {
            return;
        };
        // Asked before the match takes the repository apart.
        let moved = super::pr::pr_moved(&repo);
        match (repo.busy, self.running.clone()) {
            (Some(op), _) if op != Op::Fetch => self.running = Some((folder, op)),
            (None, Some((f, op))) if f == folder => {
                self.running = None;
                // What went to the remote may have a pull request, or change its checks.
                if repo.error.is_none() && (matches!(op, Op::Push | Op::CommitPush(_)) || moved) {
                    self.look_pr(cx);
                }
                if repo.error.is_none()
                    && repo.last.as_ref() == Some(&op)
                    && done_text(&op).is_some()
                {
                    self.done = Some((folder, op));
                    self._done_clear = Some(cx.spawn(async move |this, cx| {
                        cx.background_executor().timer(DONE_FOR).await;
                        this.update(cx, |this, cx| {
                            this.done = None;
                            cx.notify();
                        })
                        .ok();
                    }));
                    cx.notify();
                }
            }
            _ => {}
        }
    }

    /// What the main button says of the action that just went through in the folder shown.
    pub(super) fn done_label(&self) -> Option<&'static str> {
        self.done
            .as_ref()
            .filter(|(f, _)| self.shown.as_ref() == Some(f))
            .and_then(|(_, op)| done_text(op))
    }
    /// Runs an action of the folder shown; a commit takes the message being written.
    pub(super) fn act(&mut self, next: Next, cx: &mut Context<Self>) {
        if next.commits() {
            self.commit(next, cx);
        } else {
            self.run(next.op(String::new()), cx);
        }
    }

    /// The commit the main action proposes (with a push when it does), from the message field.
    pub(super) fn commit_next(&mut self, cx: &mut Context<Self>) {
        let next = match self.model.read(cx).repo().and_then(|r| r.probe.as_ref()) {
            Some(Probe::Repo(st)) => st.next().filter(|n| n.commits()),
            _ => None,
        };
        self.commit(next.unwrap_or(Next::Commit), cx);
    }

    fn commit(&mut self, next: Next, cx: &mut Context<Self>) {
        let (status, busy, folder) = {
            let m = self.model.read(cx);
            let Some(repo) = m.repo() else { return };
            let Some(Probe::Repo(status)) = repo.probe.clone() else {
                return;
            };
            (status, repo.busy.clone(), m.folder())
        };
        if status.changes.is_empty()
            || status.conflicts() > 0
            || busy.is_some_and(|op| op != Op::Fetch)
            || self.writing_message(cx)
        {
            return;
        }
        let typed = self.message.read(cx).text().trim().to_string();
        // No message: a quick model writes it first, in the field, for the user to commit.
        if typed.is_empty() && status.operation.is_none() && self.can_write(cx) {
            self.write_message(cx);
            return;
        }
        let sent = typed.clone();
        // No message is no reason to refuse: a merge keeps its own, otherwise one is written from
        // what the commit carries.
        let message = match (typed.is_empty(), status.operation.is_some()) {
            (false, _) => typed,
            (true, true) => String::new(),
            (true, false) => {
                let staged: Vec<_> = status
                    .changes
                    .iter()
                    .filter(|c| c.staged)
                    .cloned()
                    .collect();
                rows::default_message(if staged.is_empty() {
                    &status.changes
                } else {
                    &staged
                })
            }
        };
        self.committing = folder.map(|f| (f, sent));
        self.run(next.op(message), cx);
    }
}

/// An action gone through, as its button says it a moment; None for those that say nothing.
fn done_text(op: &Op) -> Option<&'static str> {
    match op {
        Op::Commit(_) => Some(s::git_done_commit()),
        Op::CommitPush(_) => Some(s::git_done_commit_push()),
        Op::Push => Some(s::git_done_push()),
        Op::Pull => Some(s::git_done_pull()),
        _ => None,
    }
}

/// Whether the field still holds the message a commit took: only then does the commit, once
/// through, take it away. A message typed while the commit ran is the next one.
pub(super) fn sent_unchanged(field: &str, sent: &str) -> bool {
    field.trim() == sent
}

#[cfg(test)]
mod tests {
    use super::sent_unchanged;

    #[test]
    fn a_message_typed_while_the_commit_runs_stays() {
        assert!(sent_unchanged("fix the parser", "fix the parser"));
        assert!(sent_unchanged(
            "fix the parser
",
            "fix the parser"
        ));
        assert!(!sent_unchanged("next: the tests", "fix the parser"));
        // A commit without a message (one was written for it): the field was empty.
        assert!(sent_unchanged("", ""));
        assert!(!sent_unchanged("typed meanwhile", ""));
    }
}
