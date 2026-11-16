//! The track of the conversation shown's children (`alpaa_engine::subchats::track`): what each one
//! does, as the dock's line, the palette and the track's dialog say it, and what the user does
//! with them (open one, tidy the finished ones, stop all, detach one, go to the one that started
//! it), a tidying and a detaching undone by Ctrl+Z. Its CLI's own subagents follow the children
//! in the dialog (`subagents`): Enter opens one's thread, read only.

use alpaa_engine::conversations::Meta;
use alpaa_engine::subchats::track::{self, Child, Facts, State};

use super::App;
use super::list::Undo;
use crate::port::Port;

/// The track's dialog: its children, one row each, the highlighted one.
pub struct TrackDialog {
    pub sel: usize,
}

impl<P: Port> App<P> {
    /// What conversation `m` does now, as the terminal knows it from the engine's events: the
    /// engine's one rule (`track::state`).
    pub fn state_of(&self, m: &Meta) -> State {
        let thread = self.threads.get(&m.id);
        track::state(Facts::of(
            m,
            self.approvals.contains_key(&m.id),
            // At work as the list says it: never a wait for a limit's end.
            thread.is_some_and(|t| t.at_work()),
            thread.is_some_and(|t| t.failure.is_some()),
        ))
    }

    /// The children of conversation `id` in its track, each with what it does now (its family
    /// of branches' most pressing member, or what calls the user further down its track).
    pub fn track_of(&self, id: &str) -> Vec<(Child<'_>, State)> {
        let kids = track::children(&self.list, id);
        if kids.is_empty() {
            return Vec::new();
        }
        let below = track::Tracks::new(&self.list).below(&self.list, |m| self.state_of(m).calls());
        kids.into_iter()
            .map(|c| {
                let deeper = c.members.iter().any(|m| below.contains(m.id.as_str()));
                let state = track::most(
                    c.members
                        .iter()
                        .map(|m| self.state_of(m))
                        .chain(deeper.then_some(State::Below)),
                );
                (c, state)
            })
            .collect()
    }

    /// The conversations of the list under which something calls the user in a track, at any
    /// depth: made once per list laid out.
    pub(crate) fn risen(&self) -> std::collections::HashSet<&str> {
        track::Tracks::new(&self.list).risen(&self.list, |m| self.state_of(m).calls())
    }

    /// The conversation that started the one shown, while it is in its track: live, not
    /// detached.
    pub fn launched_by(&self) -> Option<&Meta> {
        // A child, or one of its branches: who started its family.
        track::launcher(&self.list, self.current.as_deref()?).map(|(_, by)| by)
    }

    /// The finished children of the conversation shown leave its track for the settled ones;
    /// those the host tidied come back by Ctrl+Z (`tidied`).
    pub(super) fn tidy_children(&mut self) {
        if let Some(id) = self.current.as_deref() {
            self.port.tidy(id);
        }
    }

    /// The host tidied `ids` out of `parent`'s track: offered back for a moment.
    pub(super) fn tidied(&mut self, parent: String, ids: Vec<String>) {
        let said = track::tidied(ids.len());
        self.undo = Some((Undo::Tidied { parent, ids, said }, self.now));
    }

    /// The conversation shown and every child it started stopped, at once.
    pub(super) fn stop_children(&mut self) {
        if let Some(id) = self.current.as_deref() {
            self.port.stop_all(id);
        }
    }

    /// The conversation shown, a conversation like any other from now on: in the list.
    pub(super) fn detach_shown(&mut self) {
        // Owned: the undo keeps the child.
        if let Some(id) = self.current.clone() {
            self.detach(id);
        }
    }

    /// Child `id` (or a branch of it) detached; Ctrl+Z puts it back in the track of the one that
    /// started it.
    pub(super) fn detach(&mut self, id: String) {
        // The family's root is what was started, and what is detached. Owned: the undo keeps
        // the child and the conversation it goes back under.
        let Some((root, from)) =
            track::launcher(&self.list, &id).map(|(root, by)| (root.id.clone(), by.id.clone()))
        else {
            return;
        };
        self.port.detach(&root);
        self.undo = Some((Undo::Detached { id: root, from }, self.now));
    }

    /// The conversation that started the one shown, shown.
    pub(super) fn open_parent(&mut self) {
        // Owned: the selection takes the id past the list's borrow.
        if let Some(id) = self.launched_by().map(|m| m.id.clone()) {
            self.select(&id);
        }
    }

    /// The track's dialog, open on its first row; nothing without children or subagents.
    pub(crate) fn open_track(&mut self) {
        let has = self.current.as_deref().is_some_and(|id| {
            !track::children(&self.list, id).is_empty() || !self.agents_shown(id).is_empty()
        });
        if has {
            self.overlay = Some(super::overlay::Overlay::Track(TrackDialog { sel: 0 }));
        } else {
            self.open_subagent_limits(false);
        }
    }

    /// A key in the track's dialog: the arrows move, Enter opens the child (its latest branch) or
    /// the subagent's thread, D detaches a child, T tidies the finished ones, S stops them all,
    /// Escape closes.
    pub(super) fn track_key(&mut self, k: crossterm::event::KeyEvent, ctrl: bool) {
        use crossterm::event::KeyCode;
        let Some(parent) = self.current.clone() else {
            self.overlay = None;
            return;
        };
        // Owned: the rows' ids outlive the list's borrow while the dialog acts (a few): a child's
        // root and latest branch, then each subagent's call.
        let mut rows: Vec<(String, String)> = self
            .track_of(&parent)
            .into_iter()
            .map(|(c, _)| (c.root.id.clone(), c.latest.id.clone()))
            .collect();
        let children = rows.len();
        rows.extend(
            self.agents_shown(&parent)
                .into_iter()
                .map(|a| (String::new(), a.call.clone())),
        );
        let Some(super::overlay::Overlay::Track(d)) = &mut self.overlay else {
            return;
        };
        if rows.is_empty() {
            self.overlay = None;
            return;
        }
        d.sel = d.sel.min(rows.len() - 1);
        let sel = d.sel;
        match k.code {
            KeyCode::Char('l' | 'L') if !ctrl => self.open_subagent_limits(false),
            KeyCode::Up => d.sel = sel.saturating_sub(1),
            KeyCode::Down | KeyCode::Tab => d.sel = (sel + 1).min(rows.len() - 1),
            KeyCode::Enter if sel >= children => {
                // Moved: the row's call, the dialog closing.
                let call = rows.swap_remove(sel).1;
                self.open_agent(parent, call);
            }
            KeyCode::Enter => {
                self.overlay = None;
                self.select(&rows[sel].1);
            }
            KeyCode::Char('d' | 'D') if !ctrl && sel < children => self.detach(rows[sel].0.clone()),
            // On a subagent's row, D does nothing: never a letter typed in the composer under
            // the dialog.
            KeyCode::Char('d' | 'D') if !ctrl => {}
            KeyCode::Char('t' | 'T') if !ctrl => self.tidy_children(),
            KeyCode::Char('s' | 'S') if !ctrl => self.stop_children(),
            KeyCode::Esc => self.overlay = None,
            KeyCode::Char(_) if !ctrl => self.type_in_composer(k),
            _ => {}
        }
    }

    /// The palette's entries of the track: its dialog, then what applies to its children.
    pub(super) fn track_actions(&self, out: &mut Vec<super::overlay::Action>) {
        use super::overlay::Action;
        if self.launched_by().is_some() {
            out.extend([Action::OpenParent, Action::Detach]);
        }
        let Some(id) = self.current.as_deref() else {
            return;
        };
        let track = self.track_of(id);
        if !track.is_empty() || !self.agents_shown(id).is_empty() {
            out.push(Action::Track);
        }
        if track.iter().any(|(_, s)| *s == State::AtRest) {
            out.push(Action::TidyChildren);
        }
        if track
            .iter()
            .any(|(_, s)| matches!(s, State::Working | State::Waiting | State::Below))
        {
            out.push(Action::StopChildren);
        }
    }
}
