//! Which answers go to the agent as the user's message, and that message: one rule for a
//! conversation at rest (`settle`) and for the running call that admits them mid-turn
//! (`chat::pending`), so both send the same answers once.

use alpaa_core::{Answer, Question};

use super::{Set, prompt};
use crate::Inner;
use crate::conversations::Meta;

impl Inner {
    /// Whether set `s` of conversation `id` sends its answers as the user's message: asked here
    /// (not by another conversation), answered whole, with something the agent was not told, and
    /// no call waiting on it.
    fn ready(&self, id: &str, s: &Set) -> bool {
        s.from.is_none()
            && s.open() == 0
            && s.questions
                .iter()
                .any(|q| q.answer.as_ref().is_some_and(|t| !t.told))
            && !(s.cli && self.questions.waits(id, s.n))
    }

    /// Whether conversation `m` (of id `id`) holds answers ready to go as the user's message.
    pub(crate) fn answers_ready(&self, id: &str, m: &Meta) -> bool {
        m.questions.iter().any(|s| self.ready(id, s))
    }

    /// The user's message carrying the answers of conversation `m` (of id `id`) ready to go, all
    /// together; told to the agent from now on, they stay as quiet lines ("Change", "Always")
    /// until the user writes their own message (`questions_user_wrote`), as those a CLI's call
    /// took. None: none ready.
    pub(crate) fn tell_answers(&self, id: &str, m: &mut Meta) -> Option<String> {
        // Allocated: the ready sets' places (a few), read once: a call that stops waiting on its
        // set meanwhile never has it marked told without being in the message.
        let ready: Vec<usize> = (0..m.questions.len())
            .filter(|&k| self.ready(id, &m.questions[k]))
            .collect();
        // Borrowed: the message is made from the questions before they are marked told.
        let untold: Vec<(&Question, &Answer, Option<&str>)> = ready
            .iter()
            .flat_map(|&k| &m.questions[k].questions)
            .filter_map(|q| {
                let t = q.answer.as_ref().filter(|t| !t.told)?;
                // A secret's former answer is not repeated in the message.
                let was = q.was.as_deref().filter(|_| !q.question.secret);
                Some((&q.question, &t.answer, was))
            })
            .collect();
        if untold.is_empty() {
            return None;
        }
        let message = prompt::message(&untold);
        for k in ready {
            for q in &mut m.questions[k].questions {
                q.was = None;
                if let Some(t) = q.answer.as_mut() {
                    t.told = true;
                }
            }
        }
        Some(message)
    }
}
