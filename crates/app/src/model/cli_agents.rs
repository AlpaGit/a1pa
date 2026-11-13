//! A conversation's CLI's own subagents, as the window knows them (`alpaa_engine::cli_agents`):
//! their rows, told by the engine as they start, go on and end, and those kept beside it read
//! once when it first opens; the track shows them (`subchats::track::agents`), and one's thread
//! opens read only (`crate::cli_agent_view`).

use alpaa_core::Kind;
use alpaa_engine::cli_agents::{CliAgent, ThreadEntry};
use gpui::Context;

use super::{Change, Model};

impl Model {
    /// A subagent's row, as the engine told it: put in the place of the one of the same call.
    pub(super) fn cli_agent_row(&mut self, id: String, agent: CliAgent, cx: &mut Context<Self>) {
        let t = self.threads.entry(id.clone()).or_default();
        match t.agents.iter_mut().find(|a| a.call == agent.call) {
            Some(a) => *a = agent,
            None => t.agents.push(agent),
        }
        cx.emit(Change::Thread(id));
    }

    /// Entry `n` of a running subagent's thread: for the thread that shows it, if any.
    pub(super) fn cli_agent_entry(
        &mut self,
        id: String,
        call: String,
        n: usize,
        entry: ThreadEntry,
        cx: &mut Context<Self>,
    ) {
        cx.emit(Change::CliAgentEntry {
            id,
            call,
            n,
            entry: Box::new(entry),
        });
    }

    /// The rows of conversation `id`'s subagents kept beside it, read once per launch when it
    /// first opens (those told since keep their place).
    pub(super) fn read_cli_agents(&mut self, id: &str, cx: &mut Context<Self>) {
        let t = self.threads.entry(id.to_string()).or_default();
        if std::mem::replace(&mut t.agents_read, true) {
            return;
        }
        let read = self.engine.cli_agents(id);
        // Owned: the conversation the answer goes to.
        let id = id.to_string();
        cx.spawn(async move |this, cx| {
            let rows = read.await;
            this.update(cx, |this, cx| {
                let t = this.threads.entry(id.clone()).or_default();
                for row in rows {
                    if !t.agents.iter().any(|a| a.call == row.call) {
                        t.agents.push(row);
                    }
                }
                cx.emit(Change::Thread(id));
            })
            .ok();
        })
        .detach();
    }

    /// Conversation `id`'s subagents the track shows, borrowed: those that run, then those
    /// started since the user's last message loaded here.
    pub fn agents_shown(&self, id: &str) -> Vec<&CliAgent> {
        let Some(t) = self.threads.get(id) else {
            return Vec::new();
        };
        let since = t
            .roots
            .values()
            .rev()
            .find(|r| r.kind == Kind::User)
            .map(|r| r.date)
            .filter(|_| t.loaded_to.is_none());
        alpaa_engine::subchats::track::agents::shown(&t.agents, since)
    }
}
