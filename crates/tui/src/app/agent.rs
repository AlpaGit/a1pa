//! The conversation's coding agent, as the terminal shows it: the folders it works in, how
//! freely it acts (its mode, where its connector's agent has modes), and the approvals it waits
//! on, answered from here or from another front end (the first answer counts).
//!
//! An approval is never answered by a key meant for something else (AGENTS.md §3, "Focus"):
//! Enter and the arrows reach the card shown only once it has been on screen a moment, the
//! composer is empty and the user has paused; a key held down never answers; Tab gives it the
//! keys at any time.

use std::time::Instant;

use alpaa_core::{Approval, Mode};

use super::{ANSWERS, App, Focus, TYPING};
use crate::port::Port;

impl<P: Port> App<P> {
    /// The folders the conversation shown works in (none: a chat, no coding agent).
    pub fn folders(&self) -> &[std::path::PathBuf] {
        self.current
            .as_ref()
            .and_then(|id| self.meta(id))
            .map_or(&[], |m| m.folders.as_slice())
    }

    /// The modes the conversation shown can work in: its connector's agent's, once it works in
    /// folders; none: the mode has no effect there (a chat, or a connector that only chats).
    pub fn modes(&self) -> Vec<Mode> {
        if self.folders().is_empty() {
            return Vec::new();
        }
        self.pick()
            .and_then(|p| self.connectors.iter().find(|c| c.config.id == p.connector))
            .map(|c| c.modes.clone())
            .unwrap_or_default()
    }

    /// How freely the conversation shown's coding agent acts.
    pub fn mode(&self) -> Mode {
        self.current
            .as_ref()
            .and_then(|id| self.meta(id))
            .and_then(|m| m.mode)
            .unwrap_or(self.default_mode)
    }

    /// Whether the conversation shown chose its mode (else it works as the settings say).
    pub fn mode_picked(&self) -> bool {
        self.current
            .as_ref()
            .and_then(|id| self.meta(id))
            .is_some_and(|m| m.mode.is_some())
    }

    /// The conversation shown works in `mode` from its next call on: the user's choice, kept as
    /// chosen (the window keeps it so too), even when it is the settings' own; None: back to
    /// what the settings say, as they change.
    pub fn set_mode(&mut self, mode: Option<Mode>) {
        let Some(id) = self.current.clone() else {
            return;
        };
        let was = self.meta(&id).and_then(|m| m.mode);
        self.before_plan.note(&id, was, mode);
        if let Some(m) = self.list.iter_mut().find(|m| m.id == id) {
            m.mode = mode;
        }
        self.port.set_mode(&id, mode);
    }

    /// The approval the conversation shown waits on first, if any.
    pub fn approval(&self) -> Option<&Approval> {
        self.current
            .as_ref()
            .and_then(|id| self.approvals.get(id))
            .and_then(|a| a.first())
    }

    /// Approvals the conversation shown waits on.
    pub fn approvals_waiting(&self) -> usize {
        self.current
            .as_ref()
            .and_then(|id| self.approvals.get(id))
            .map_or(0, Vec::len)
    }

    /// Notes when the card on screen came up (a new one, or another conversation shown): its
    /// keys wait from then on.
    pub(super) fn note_card(&mut self, now: Instant) {
        let shown = self.approval().map(|a| a.id.clone());
        match (&self.card_since, shown) {
            (Some((id, _)), Some(s)) if *id == s => {}
            (_, Some(s)) => self.card_since = Some((s, now)),
            (_, None) => self.card_since = None,
        }
    }

    /// Whether the card's keys (← → and Enter, in an empty composer) answer it at `now`: it has
    /// been on screen a moment, and the user paused (any key counts, Enter included).
    pub fn card_ready(&self, now: Instant) -> bool {
        let since = self.card_since.as_ref().map(|(_, at)| *at);
        self.approval().is_some()
            && self
                .composer()
                .is_none_or(crate::composer::Composer::is_empty)
            && since.is_some_and(|at| now.saturating_duration_since(at) >= TYPING)
            && !self.typing(now)
    }

    /// Whether a message sent now answers the card shown (the engine declines it for the user,
    /// docs/CONNECTORS.md §6.3): it has shown a moment. Enter then sends rather than queue.
    pub fn card_takes_message(&self, now: Instant) -> bool {
        self.approval().is_some()
            && self
                .card_since
                .as_ref()
                .is_some_and(|(_, at)| now.saturating_duration_since(*at) >= TYPING)
    }

    /// When the card's keys will answer it, if they wait (the screen says so then).
    pub(super) fn card_ready_at(&self) -> Option<Instant> {
        self.approval()?;
        let since = self.card_since.as_ref().map(|(_, at)| *at + TYPING);
        let typed = self.typed_at.map(|t| t + TYPING);
        since.max(typed)
    }

    /// The answer highlighted goes to the approval shown; the card goes once the engine says
    /// it is resolved (here or elsewhere, the first answer counts). The next card waits its
    /// moment, and the keys go back to the composer.
    pub fn answer(&mut self) {
        let Some(id) = self.current.clone() else {
            return;
        };
        let Some(approval) = self.approval().map(|a| a.id.clone()) else {
            return;
        };
        let decision = ANSWERS[self.choice.min(ANSWERS.len() - 1)];
        self.port.answer(&id, &approval, decision);
        self.pressed();
        self.focus = Focus::Composer;
        // Shown as answered at once: the next one, if any, comes up.
        self.resolved(&id, &approval);
    }

    /// An approval resolved: its card goes; the focus it had goes back to the composer.
    pub(super) fn resolved(&mut self, id: &str, approval: &str) {
        if let Some(list) = self.approvals.get_mut(id) {
            list.retain(|a| a.id != approval);
            if list.is_empty() {
                self.approvals.remove(id);
            }
        }
        if self.current.as_deref() == Some(id) {
            self.choice = 0;
            if self.approval().is_none() && self.focus == Focus::Approval {
                self.focus = Focus::Composer;
            }
        }
        self.note_card(Instant::now());
    }

    /// A key that does something else than typing (Enter in a list, an answer): what comes on
    /// its own waits for the user's pause all the same.
    pub(super) fn pressed(&mut self) {
        self.typed_at = Some(Instant::now());
    }
}
