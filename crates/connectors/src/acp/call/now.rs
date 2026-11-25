//! A message sent now while a prompt runs (AGENTS.md §3, "Send now"): the protocol takes no
//! message into a turn, so once the turn is between two steps (no tool call started and not
//! ended, no permission waiting), the prompt is cancelled (`session/cancel`). Its end then goes
//! as any prompt's (`answered`): the reply checked and logged, and the message, still in the
//! engine's queue until then, taken at the next prompt's admission (`flush_pending`).

use super::*;

impl Call<'_> {
    /// Whether one of our prompts runs now.
    fn prompting(&self) -> bool {
        self.sent.values().any(|s| matches!(s, Sent::Prompt(_)))
    }

    /// Cancels the prompt under way for a message handed to the call, once its turn is between
    /// two steps; until then, nothing (the next update looks again).
    pub(super) fn send_now(&mut self) {
        let between_steps = !self.updates.tool_running() && self.pending.is_empty();
        if !self.steer
            || self.answering
            || self.outcome.is_some()
            || self.session.is_none()
            || !self.prompting()
            || !between_steps
        {
            return;
        }
        // A reply that may still be the agent's failure or its plan's limit is never cut: it is
        // waited for whole (`antigravity::may_fail`).
        let reply = self.updates.writing();
        if self.updates.screen
            && !reply.trim().is_empty()
            && super::super::antigravity::may_fail(reply)
        {
            return;
        }
        // A message taken back is still in the engine's queue: it asks for nothing more.
        self.queued
            .retain(|i| !matches!(i, alpaa_core::Input::Pending(t) if !t.pending()));
        self.steer = false;
        if self.queued.is_empty() {
            return;
        }
        self.answering = true;
        if let Some(session) = &self.session {
            // Owned wire value: the writer holds the cancel after this borrow ends.
            self.line(&json!({"jsonrpc": "2.0", "method": "session/cancel", "params": {"sessionId": session}}));
        }
    }
}
