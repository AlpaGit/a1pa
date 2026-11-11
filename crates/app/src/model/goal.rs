//! A conversation's goal changed from the window (`alpaa_engine::goal`): what a clear or a
//! replace takes away is offered back for a moment (`Change::GoalGone`, AGENTS.md §3: undo
//! rather than confirm).

use alpaa_engine::goal::{Asked, GoalState, asked};
use gpui::Context;

use super::{Change, Model};

impl Model {
    /// `/goal <words>` for conversation `id`.
    pub fn goal_command(&mut self, id: &str, words: String, cx: &mut Context<Self>) {
        // Cloned: the goal as it was, for the notice's Undo (the engine's copy changes now).
        let before = self.meta(id).and_then(|m| m.goal.clone());
        let asked_now = asked(&words);
        let replaced = match asked_now {
            Asked::Clear => Some(false),
            Asked::Set(_) => Some(true),
            _ => None,
        };
        // A goal set or resumed here: its end is this window's to tell (`sent_here`).
        if matches!(asked_now, Asked::Set(_) | Asked::Resume) {
            // Copied: the set keeps the conversation's id.
            self.sent_here.insert(id.to_string());
        }
        self.engine.goal(id, words);
        // A goal met is gone anyway: nothing to offer back.
        if let (Some(replaced), Some(goal)) = (replaced, before)
            && goal.state != GoalState::Done
        {
            cx.emit(Change::GoalGone {
                // Owned: the event outlives the borrow.
                id: id.to_string(),
                goal: Box::new(goal),
                replaced,
            });
        }
    }
}
