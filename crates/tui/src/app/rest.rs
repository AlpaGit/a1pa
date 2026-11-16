//! A conversation put out of the way from the palette: snoozed until a preset's time (it keeps
//! working, comes back early when it waits for the user, and wakes on its own at its time), or
//! settled (its work is done); each with an undo a moment after. And the project of the
//! conversation shown: a new conversation in it, pinned among the projects or unpinned.

use std::path::PathBuf;

use alpaa_engine::projects::ProjectState;
use alpaa_engine::sections::{Snooze, snooze_until};

use super::App;
use super::list::Undo;
use super::overlay::Action;
use crate::port::Port;
use crate::texts;

impl<P: Port> App<P> {
    /// What the palette offers to put the conversation shown out of the way, and for its
    /// project.
    pub(super) fn rest_actions(&self) -> Vec<Action> {
        let Some(family) = self.shown_family() else {
            return Vec::new();
        };
        // Where it shows says what is offered: wake one snoozed, bring back one settled (by hand,
        // or for its inactivity).
        let placed = self.placed_of(&family, &self.risen());
        // A few actions, once per opening of the palette.
        let mut out = Vec::new();
        match alpaa_engine::sections::snoozed(&placed, self.now_ms) {
            true => out.push(Action::Wake),
            false => out.extend(Snooze::ALL.map(Action::Snooze)),
        }
        out.push(
            match alpaa_engine::sections::settled(&placed, self.put_away_days, self.now_ms) {
                true => Action::Unsettle,
                false => Action::Settle,
            },
        );
        if let Some(key) = self.shown_project() {
            out.push(Action::NewInProject);
            out.push(match self.projects.state(&key).pinned {
                Some(_) => Action::UnpinProject,
                None => Action::PinProject,
            });
        }
        out
    }

    /// The project of the conversation shown, if it is tied to a folder.
    pub(super) fn shown_project(&self) -> Option<PathBuf> {
        let meta = self.current.as_ref().and_then(|id| self.meta(id))?;
        // Owned: the caller keeps it (a short path).
        Some(self.projects.of(meta.folders.first()?).to_path_buf())
    }

    /// The conversation shown snoozed until `preset`'s time (None: woken), with an undo.
    pub(super) fn snooze(&mut self, preset: Option<Snooze>) {
        // From the list's own clock, in the local time zone (a moment out of chrono's range,
        // which no clock gives: the wall clock's).
        let now = chrono::DateTime::from_timestamp_millis(self.now_ms)
            .map_or_else(chrono::Local::now, |t| t.with_timezone(&chrono::Local));
        let until = preset.map(|p| snooze_until(p, &now));
        self.rest_shown(Some(until), None);
    }

    /// The conversation shown settled, or brought back, with an undo.
    pub(super) fn settle(&mut self, settled: bool) {
        self.rest_shown(None, Some(settled));
    }

    fn rest_shown(&mut self, snoozed: Option<Option<i64>>, settled: Option<bool>) {
        // Cloned: the id outlives the borrow of the list the changes below take.
        let Some(id) = self.current.clone() else {
            return;
        };
        let Some(meta) = self.meta(&id) else {
            return;
        };
        let said = match (snoozed, settled) {
            (Some(Some(_)), _) => texts::snoozed_line(),
            (Some(None), _) => texts::woken_line(),
            (_, Some(true)) => texts::settled_line(),
            _ => texts::unsettled_line(),
        };
        let was = Undo::Rest {
            said,
            // Copied: the undo keeps the conversation it puts back.
            id: id.clone(),
            snoozed: meta.snoozed,
            settled: meta.settled,
        };
        self.set_rest(&id, snoozed, settled);
        self.undo = Some((was, self.now));
    }

    /// Snoozed or woken, settled or brought back: here at once (the engine's list follows) and
    /// in the engine. The highlighted row follows its conversation where it shows (into a folded
    /// section, it does not: the row stays where it was).
    pub(super) fn set_rest(
        &mut self,
        id: &str,
        snoozed: Option<Option<i64>>,
        settled: Option<bool>,
    ) {
        if let Some(m) = self.list.iter_mut().find(|m| m.id == id) {
            if let Some(until) = snoozed {
                m.snoozed = until;
            }
            if let Some(settled) = settled {
                m.settled = settled;
                // Brought back: its inactive delay counts from now (the engine says the same).
                m.back = (!settled).then_some(self.now_ms);
            }
        }
        if let Some(until) = snoozed {
            self.port.set_snoozed(id, until);
        }
        if let Some(settled) = settled {
            self.port.set_settled(id, settled);
        }
        let rows = self.listed();
        match rows.iter().position(|r| {
            r.family()
                .is_some_and(|f| f.members.iter().any(|m| m == id))
        }) {
            Some(k) => self.list_sel = k,
            None => self.list_sel = self.list_sel.min(rows.len().saturating_sub(1)),
        }
    }

    /// The project of the conversation shown pinned among the projects (now), or unpinned with
    /// an undo.
    pub(super) fn toggle_project_pin(&mut self) {
        let Some(key) = self.shown_project() else {
            return;
        };
        let was = self.projects.state(&key);
        let state = ProjectState {
            pinned: match was.pinned {
                Some(_) => None,
                None => Some(self.now_ms),
            },
            // Copied: the undo keeps the state before.
            ..was.clone()
        };
        if state.pinned.is_none() {
            // Copied: the undo keeps the project it pins again.
            self.undo = Some((
                Undo::Project {
                    key: key.clone(),
                    state: was,
                },
                self.now,
            ));
        }
        self.set_project(key, state);
    }

    /// What is said of project `key`: here at once (the engine tells every interface after), and
    /// in the engine.
    pub(super) fn set_project(&mut self, key: PathBuf, state: ProjectState) {
        // Cloned: the engine gets its own copy (a few bytes), this one stays here.
        self.port.set_project(&key, state.clone());
        match state == ProjectState::default() {
            true => self.projects.states.remove(&key),
            false => self.projects.states.insert(key, state),
        };
    }
}
