//! The goal's dialog (`alpaa_engine::goal`), the window's card in the terminal: the whole
//! objective, who set it and where it stands, the rounds, the reviewer's last word and next
//! step, the user's limit, and its gestures (Pause or Resume, Edit, Clear). Opened by the palette
//! ("Show the goal") and `/goal` alone; it closes as the goal goes.

use alpaa_engine::goal::said::{self, Action as GoalAction};
use crossterm::event::{KeyCode, KeyEvent};

use super::App;
use super::overlay::Overlay;
use crate::port::Port;

pub struct GoalDialog {
    pub sel: usize,
    /// The conversation whose goal it shows: another one shown, it closes.
    pub id: String,
}

/// A row of the dialog the keys move on. Copied: a tag.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GoalRow {
    /// The user's limit, changed with the arrows or Enter (`said::LIMITS`).
    Limit,
    /// The one action the goal's state calls for (Pause, Resume, Reply).
    Act(GoalAction),
    Edit,
    Clear,
}

impl<P: Port> App<P> {
    /// The goal's action in its state now, as the window's line offers it.
    pub(crate) fn goal_action(&self) -> GoalAction {
        let Some((id, goal)) = self.current.as_deref().zip(self.goal_shown()) else {
            return GoalAction::None;
        };
        let turn = self.threads.get(id).and_then(|t| t.turn.as_ref());
        said::action(said::shown(goal, turn, self.approvals_waiting() > 0))
    }

    /// The dialog's rows, in their order.
    pub fn goal_rows(&self) -> Vec<GoalRow> {
        // Allocated: four rows at most, once per key or drawing.
        let mut rows = vec![GoalRow::Limit];
        match self.goal_action() {
            GoalAction::None => {}
            a => rows.push(GoalRow::Act(a)),
        }
        rows.extend([GoalRow::Edit, GoalRow::Clear]);
        rows
    }

    /// The goal's dialog; with none, the field offers to set one.
    pub(super) fn open_goal(&mut self) {
        if let (Some(id), Some(_)) = (self.current.clone(), self.goal_shown()) {
            self.overlay = Some(Overlay::Goal(GoalDialog { sel: 0, id }));
        } else if let Some(id) = self.current.clone() {
            let c = self.drafts.entry(id.clone()).or_default();
            // Allocated: the command, waiting for its objective.
            c.insert(&format!("/{} ", alpaa_engine::slash::Cmd::Goal.name()));
            self.typed(&id);
        }
    }

    /// The dialog closes once the goal it shows is gone (met and said, or cleared elsewhere).
    pub(super) fn goal_dialog_follows(&mut self) {
        if let Some(Overlay::Goal(d)) = &self.overlay
            && (self.goal_shown().is_none() || self.current.as_deref() != Some(d.id.as_str()))
        {
            self.overlay = None;
        }
    }

    pub(super) fn goal_key(&mut self, k: KeyEvent, ctrl: bool) {
        let rows = self.goal_rows();
        let Some(Overlay::Goal(d)) = &mut self.overlay else {
            return;
        };
        d.sel = d.sel.min(rows.len().saturating_sub(1));
        let sel = d.sel;
        let row = rows.get(sel).copied();
        match k.code {
            KeyCode::Up => d.sel = sel.saturating_sub(1),
            KeyCode::Down | KeyCode::Tab => d.sel = (sel + 1).min(rows.len().saturating_sub(1)),
            KeyCode::Esc => self.overlay = None,
            KeyCode::Left if row == Some(GoalRow::Limit) => self.goal_limit_by(-1, false),
            KeyCode::Right if row == Some(GoalRow::Limit) => self.goal_limit_by(1, false),
            KeyCode::Enter | KeyCode::Char(' ') => match row {
                Some(GoalRow::Limit) => self.goal_limit_by(1, true),
                Some(GoalRow::Act(a)) => match said::action_command(a) {
                    Some(words) => self.goal_command(words),
                    // Blocked: the user's next message resumes it, written in the field.
                    None => self.overlay = None,
                },
                Some(GoalRow::Edit) => {
                    self.overlay = None;
                    self.goal_command("edit");
                }
                Some(GoalRow::Clear) => {
                    self.overlay = None;
                    self.goal_command("clear");
                }
                None => {}
            },
            KeyCode::Char(_) if !ctrl => self.type_in_composer(k),
            _ => {}
        }
    }

    /// The user's limit moved `by` places among those offered: the arrows stop at the ends,
    /// Enter (`wrap`) goes round.
    fn goal_limit_by(&mut self, by: isize, wrap: bool) {
        let Some((id, goal)) = self.current.clone().zip(self.goal_shown()) else {
            return;
        };
        let at = said::LIMITS
            .iter()
            .position(|l| *l == goal.limit)
            .unwrap_or(0) as isize;
        let len = said::LIMITS.len() as isize;
        let to = if wrap {
            (at + by).rem_euclid(len)
        } else {
            (at + by).clamp(0, len - 1)
        } as usize;
        if to as isize != at {
            self.port.goal_limit(&id, said::LIMITS[to]);
        }
    }
}
