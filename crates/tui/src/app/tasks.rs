//! The scheduled tasks in the terminal (`alpaa_engine::schedules`): `/schedule` sets one from the
//! conversation shown, and the tasks' dialog (the palette) lists them, each run now, paused or
//! resumed, removed (Ctrl+Z puts it back); Enter opens its latest run. Every conversation's
//! wake-ups follow them in the same dialog (`alpaa_engine::wake::all`), each paused or resumed,
//! stopped (Ctrl+Z puts it back); Enter opens its conversation.

use alpaa_engine::schedules::{Edit, said};
use alpaa_engine::slash::Cmd;

use super::App;
use super::list::Undo;
use crate::port::Port;

/// The tasks' dialog: the highlighted row.
pub struct TasksDialog {
    pub sel: usize,
}

impl<P: Port> App<P> {
    /// `/schedule <when> <instruction>`: a task set up from the conversation shown, said in the
    /// line at once (the host answers nothing to a command that goes); alone, the tasks' dialog;
    /// words that set nothing wait in the field, and the line says why.
    pub(crate) fn schedule_command(&mut self, words: &str) {
        if words.trim().is_empty() {
            self.open_tasks();
            return;
        }
        match alpaa_engine::schedules::preview(words) {
            Ok((name, when)) => {
                self.port.schedule_words(self.current.as_deref(), words);
                self.said_line = Some(
                    // Allocated: the line, once per task set.
                    said::schedule_set()
                        .replace("{name}", &name)
                        .replace("{when}", &when)
                        .into(),
                );
            }
            Err(why) => {
                if let Some(id) = self.current.clone() {
                    let c = self.drafts.entry(id.clone()).or_default();
                    // Allocated: the command and its words, to be fixed.
                    c.insert(&format!("/{} {words}", Cmd::Schedule.name()));
                    self.typed(&id);
                }
                self.said_line = Some(why.into());
            }
        }
    }

    /// Opens the tasks' dialog.
    pub(super) fn open_tasks(&mut self) {
        self.overlay = Some(super::overlay::Overlay::Tasks(TasksDialog { sel: 0 }));
    }

    /// A key in the tasks' dialog: the arrows move, Enter opens the task's latest run, R runs it
    /// now, P pauses or resumes it, Delete removes it (Ctrl+Z puts it back), Escape closes. On a
    /// wake-up's row, under the tasks', Enter opens its conversation, P pauses or resumes it and
    /// Delete stops it.
    pub(super) fn tasks_key(&mut self, k: crossterm::event::KeyEvent, ctrl: bool) {
        use crossterm::event::KeyCode;
        let Some(super::overlay::Overlay::Tasks(d)) = &mut self.overlay else {
            return;
        };
        let tasks = self.schedules.len();
        // Owned: the highlighted wake-up's conversation and name, past the list's borrow.
        let wakes: Vec<(String, String, bool)> = alpaa_engine::wake::all(&self.list)
            .into_iter()
            .map(|(m, w)| (m.id.clone(), w.name.clone(), w.paused))
            .collect();
        let n = tasks + wakes.len();
        if n == 0 {
            if matches!(k.code, KeyCode::Esc | KeyCode::Enter) {
                self.overlay = None;
            }
            return;
        }
        d.sel = d.sel.min(n - 1);
        let sel = d.sel;
        if let Some((id, name, paused)) = sel.checked_sub(tasks).and_then(|w| wakes.get(w)) {
            match k.code {
                KeyCode::Up => d.sel = sel.saturating_sub(1),
                KeyCode::Down | KeyCode::Tab => d.sel = (sel + 1).min(n - 1),
                KeyCode::Enter => {
                    self.overlay = None;
                    self.select(id);
                }
                KeyCode::Char('p' | 'P') if !ctrl => self.port.pause_wake(id, name, !paused),
                // Copied: the stop keeps the conversation for its Undo.
                KeyCode::Delete | KeyCode::Backspace => self.stop_wake_of(id.clone(), name),
                KeyCode::Esc => self.overlay = None,
                _ => {}
            }
            return;
        }
        match k.code {
            KeyCode::Up => d.sel = sel.saturating_sub(1),
            KeyCode::Down | KeyCode::Tab => d.sel = (sel + 1).min(n - 1),
            KeyCode::Enter => {
                // Copied: the id outlives the list's borrow.
                let latest = alpaa_engine::schedules::runs_of(&self.list, &self.schedules[sel].id)
                    .first()
                    .map(|m| m.id.clone());
                if let Some(id) = latest {
                    self.overlay = None;
                    self.select(&id);
                }
            }
            KeyCode::Char('r' | 'R') if !ctrl => {
                let t = &self.schedules[sel];
                let gone =
                    alpaa_engine::schedules::owner_of(t, &self.list, "") == said::Owner::Gone;
                if !t.text.trim().is_empty() && !gone {
                    self.port.run_schedule(&t.id);
                    // Its title as the engine gives it, at this minute.
                    let title = said::run_title(&t.name, alpaa_engine::conversations::now_ms());
                    self.said_line =
                        Some(said::schedule_started().replace("{title}", &title).into());
                }
            }
            KeyCode::Char('p' | 'P') if !ctrl => {
                let t = &self.schedules[sel];
                self.port.edit_schedule(&t.id, Edit::Paused(!t.paused));
            }
            KeyCode::Delete | KeyCode::Backspace => {
                // Moved out: the copy kept for Ctrl+Z, the host's list follows at once.
                let schedule = self.schedules.remove(sel);
                self.port.remove_schedule(&schedule.id);
                self.undo = Some((
                    Undo::Schedule {
                        at: sel,
                        schedule: Box::new(schedule),
                    },
                    self.now,
                ));
            }
            KeyCode::Esc => self.overlay = None,
            _ => {}
        }
    }
}
