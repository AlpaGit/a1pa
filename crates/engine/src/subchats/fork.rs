//! `fork_chat`: a conversation's agent forks its own conversation to explore another path
//! (`fork`, docs/MEMORY.md §7.2): the fork is its child as one `start_chat` makes, admitted under
//! the same limits, reporting the same way, shown the same way.

use std::sync::Arc;
use std::time::Duration;

use serde_json::Value;

use super::prompt;
use super::tools::field;
use crate::Inner;

impl Inner {
    /// Tool `fork_chat`, called by conversation `caller`'s agent with `input`: what it answers.
    pub(super) async fn fork_chat(self: &Arc<Self>, caller: &str, input: &Value) -> String {
        let (Some(title), Some(task)) = (field(input, "title"), field(input, "task")) else {
            return prompt::NEEDS_FORK.into();
        };
        // What the fork runs on: its original's choice.
        let Some(pick) = self.pick_of(caller) else {
            return prompt::NO_CONNECTOR.into();
        };
        let Some(cut) = self.fork_cut(caller, None).await else {
            return prompt::no_chat(caller);
        };
        // Copied: the task names the chat it was forked from by its title.
        let Some(from) = self.convs.lock().get(caller).map(|m| m.title.clone()) else {
            return prompt::no_chat(caller);
        };
        let text = prompt::fork_task(&from, caller, task);
        let made = {
            let _launch = self.subchats.launching.lock();
            if let Err(said) = self.admit_subagent(caller) {
                return said;
            }
            // Owned: the meta keeps its title.
            let Some(made) = self.fork_from(caller, cut, title.to_string()) else {
                return prompt::no_chat(caller);
            };
            self.convs.lock().update(&made.id, |m| {
                // Owned: the fork reports to the chat that made it.
                m.launched_by = Some(caller.to_string());
                // Every sub-conversation starts in Full access (docs/MEMORY.md §7.2).
                m.mode = Some(alpaa_core::Mode::Full);
                m.plan = None;
                m.mail.push(crate::conversations::Mail::new(text));
            });
            made
        };
        self.emit_conversations();
        // Its task first, at once: nothing to gather before it.
        super::mail::arm(self, &made.id, Duration::ZERO);
        prompt::forked(&made.id, title, &pick.connector, &pick.model)
    }
}
