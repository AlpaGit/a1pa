//! What the CLIs' own questions to the user share (Claude Code's `AskUserQuestion`, Codex's
//! `request_user_input`): where their answers wait for the reply that carries them, and the mark
//! a model puts after the choice it recommends.

use std::sync::{Arc, Mutex, PoisonError};

use alpaa_core::{Answer, BoxFuture, Decision, Questions, ToolHost};

/// Where the user's answers wait for the reply that carries them: filled by the wait, read by
/// the answer, which go apart (`Asking` resolves to a decision). Shared between the two (the
/// wait runs on its own task): two slots are the same when they are one.
// Clone: the wait and the tag each hold it.
#[derive(Clone, Debug, Default)]
pub(crate) struct Slot(Arc<Mutex<Option<Vec<Answer>>>>);

impl PartialEq for Slot {
    fn eq(&self, other: &Slot) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl Slot {
    pub(crate) fn fill(&self, answers: Vec<Answer>) {
        // A wait that panicked holding it left nothing half made: what it holds still stands.
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = Some(answers);
    }

    pub(crate) fn take(&self) -> Option<Vec<Answer>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).take()
    }
}

/// Asks `tools`' user `questions`: the slot their answers wait in, and the wait (allowed once
/// they come; refused when no one can answer).
pub(crate) fn ask(
    tools: &dyn ToolHost,
    questions: Questions,
) -> (Slot, BoxFuture<'static, Decision>) {
    let slot = Slot::default();
    // Shared: the wait fills it, the tag's reply reads it.
    let filled = slot.clone();
    let answers = tools.ask_user(questions);
    let wait: BoxFuture<'static, Decision> = Box::pin(async move {
        match answers.await {
            Some(a) => {
                filled.fill(a);
                Decision::Allow
            }
            None => Decision::Deny,
        }
    });
    (slot, wait)
}

/// What a model writes after its recommended choice's label, as its own guidance asks.
const RECOMMENDED: &str = "(Recommended)";

/// A label without its "(Recommended)", if it ends with it.
pub(crate) fn recommended(label: &str) -> Option<&str> {
    let at = label.len().checked_sub(RECOMMENDED.len())?;
    let tail = label.get(at..)?;
    tail.eq_ignore_ascii_case(RECOMMENDED)
        .then(|| label[..at].trim_end())
}

/// What the model reads when no one could answer: it goes on without the answers.
pub(crate) const UNANSWERED: &str = "The user could not be asked now. Go on with your recommended choices, and say in your reply which ones you took.";
