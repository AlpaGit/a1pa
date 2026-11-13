//! A CLI's own subagents in the terminal (`alpaa_engine::cli_agents`, `subchats::track::agents`):
//! their rows in the track's dialog after the children, those kept beside the conversation read
//! once it opens, and one's thread read only in a dialog of its own (the arrows and the pages
//! scroll it, Escape closes it), live while it runs.

use alpaa_core::Kind;
use alpaa_engine::cli_agents::{CliAgent, Thread, ThreadEntry};

use super::App;
use super::overlay::Overlay;
use crate::port::Port;

/// A subagent's thread, read only.
pub struct AgentDialog {
    pub id: String,
    pub call: String,
    /// Its entries so far; None: not read yet.
    pub entries: Option<Vec<ThreadEntry>>,
    pub unreadable: bool,
    /// A read of the thread is on its way.
    pub reading: bool,
    /// The thread's length as the entries told while a read travels say it: longer than what
    /// the read brings, it is read again (an entry told after the read took its picture).
    pub told: usize,
    /// Lines scrolled up from the end, and the most there are (known once drawn).
    pub up: usize,
    pub most: std::cell::Cell<usize>,
    /// The thread's lines as last drawn, and what they were drawn from (its entries, whether it
    /// was unreadable, the width): Markdown is rendered again only when one of them changes.
    pub drawn: std::cell::RefCell<Option<Drawn>>,
}

/// A thread's lines as drawn, and what they were drawn from: its entries, whether it was
/// unreadable, the width.
pub type Drawn = (usize, bool, usize, Vec<ratatui::text::Line<'static>>);

/// Lines a Page Up or Down scrolls the thread.
const PAGE: usize = 10;

impl<P: Port> App<P> {
    /// A subagent's row, as the engine told it: put in the place of the one of the same call.
    pub(super) fn cli_agent_row(&mut self, id: String, agent: CliAgent) {
        let t = self.threads.entry(id).or_default();
        match t.agents.iter_mut().find(|a| a.call == agent.call) {
            Some(a) => *a = agent,
            None => t.agents.push(agent),
        }
    }

    /// The rows of conversation `id`'s subagents kept beside it, asked once per launch when it
    /// opens (those told since keep their place).
    pub(super) fn read_cli_agents(&mut self, id: &str) {
        let t = self.threads.entry(id.to_string()).or_default();
        if !std::mem::replace(&mut t.agents_read, true) {
            self.port.cli_agents(id);
        }
    }

    /// The rows asked came; None: the host did not answer, and the next opening asks again.
    pub(super) fn cli_agents_came(&mut self, id: String, rows: Option<Vec<CliAgent>>) {
        let t = self.threads.entry(id).or_default();
        let Some(rows) = rows else {
            t.agents_read = false;
            return;
        };
        for row in rows {
            if !t.agents.iter().any(|a| a.call == row.call) {
                t.agents.push(row);
            }
        }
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
            // A window around a far message holds no latest turn: those that run alone.
            .filter(|_| t.loaded_to.is_none());
        alpaa_engine::subchats::track::agents::shown(&t.agents, since)
    }

    /// Subagent `call` of conversation `id`, its thread read only, asked of the host.
    pub(super) fn open_agent(&mut self, id: String, call: String) {
        self.port.cli_agent(&id, &call);
        self.overlay = Some(Overlay::Agent(AgentDialog {
            id,
            call,
            entries: None,
            unreadable: false,
            reading: true,
            told: 0,
            up: 0,
            most: std::cell::Cell::new(0),
            drawn: std::cell::RefCell::new(None),
        }));
    }

    /// The thread asked for came (None: it cannot be read).
    pub(super) fn cli_agent_came(&mut self, id: String, call: String, thread: Option<Thread>) {
        let Some(Overlay::Agent(d)) = &mut self.overlay else {
            return;
        };
        if d.id != id || d.call != call {
            return;
        }
        d.unreadable = thread.is_none();
        d.reading = false;
        // A thread read whole is drawn again, whatever its length.
        d.drawn.get_mut().take();
        let entries = thread.map(|t| t.entries).unwrap_or_default();
        if d.told > entries.len() {
            d.reading = true;
            d.told = 0;
            self.port.cli_agent(&id, &call);
        }
        d.entries = Some(entries);
    }

    /// Entry `n` of a running subagent's thread: for its dialog, if it shows; one missed on the
    /// way reads the thread again.
    pub(super) fn cli_agent_entry(&mut self, id: String, call: String, n: usize, e: ThreadEntry) {
        let Some(Overlay::Agent(d)) = &mut self.overlay else {
            return;
        };
        if d.id != id || d.call != call {
            return;
        }
        if d.reading {
            d.told = d.told.max(n + 1);
            return;
        }
        let Some(entries) = &mut d.entries else {
            return;
        };
        match n.cmp(&entries.len()) {
            std::cmp::Ordering::Equal => entries.push(e),
            std::cmp::Ordering::Greater => {
                d.reading = true;
                d.told = 0;
                self.port.cli_agent(&id, &call);
            }
            std::cmp::Ordering::Less => {}
        }
    }

    /// The background work that stops subagent `call` of conversation `id`: one at work in the
    /// background has one.
    pub fn agent_job(&self, id: &str, call: &str) -> Option<&alpaa_core::Job> {
        let t = self.threads.get(id)?;
        t.agents
            .iter()
            .find(|a| a.call == call && a.background && a.ended.is_none())?;
        t.jobs.iter().find(|j| j.agent.as_deref() == Some(call))
    }

    /// A key in a subagent's thread: the arrows and the pages scroll, End goes back to the end,
    /// Delete stops one at work in the background, Escape closes.
    pub(super) fn agent_key(&mut self, k: crossterm::event::KeyEvent) {
        use crossterm::event::KeyCode;
        if k.code == KeyCode::Delete {
            if let Some(Overlay::Agent(d)) = &self.overlay
                && let Some(job) = self.agent_job(&d.id, &d.call)
            {
                self.port.stop_jobs(&d.id, Some(job.id.as_str()));
            }
            return;
        }
        let Some(Overlay::Agent(d)) = &mut self.overlay else {
            return;
        };
        let most = d.most.get();
        match k.code {
            KeyCode::Up => d.up = (d.up + 1).min(most),
            KeyCode::Down => d.up = d.up.saturating_sub(1),
            KeyCode::PageUp => d.up = (d.up + PAGE).min(most),
            KeyCode::PageDown => d.up = d.up.saturating_sub(PAGE),
            KeyCode::Home => d.up = most,
            KeyCode::End => d.up = 0,
            KeyCode::Esc => self.overlay = None,
            _ => {}
        }
    }
}
