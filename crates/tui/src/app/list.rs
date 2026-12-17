//! The list's rows and what acts on them: the engine's sections (`items::listed`), folded and
//! unfolded here; pinning, with an undo a moment after unpinning (AGENTS.md §3: undo rather than
//! confirm); the account CLIs found while no connector is set up, offered in the palette.

use std::time::{Duration, Instant};

use alpaa_engine::sections::{Placed, Section};

use super::{App, Overlay};
use crate::items::{self, Family, Layout, Listed};
use crate::port::Port;

/// How long an undo is offered.
pub const UNDO: Duration = Duration::from_secs(5);
/// How often the account CLIs are looked for again, at most (the terminal coming back into
/// focus looks again: one installed or signed in meanwhile shows up).
const LOOK_AGAIN: Duration = Duration::from_secs(60);

/// What can be undone a moment after it was done (copied out of its offer to be undone: a few
/// bytes).
#[derive(Clone, Debug)]
pub enum Undo {
    /// A family unpinned: its root, and when it had been pinned (its place among the pinned).
    Unpin { root: String, at: i64 },
    /// A side chat cleared (its conversation).
    Side { id: String },
    /// A file taken out of a conversation's draft: its place there.
    File {
        id: String,
        at: usize,
        file: alpaa_engine::conversations::Attachment,
    },
    /// A conversation snoozed, woken, settled or brought back: what says so, and its state
    /// before.
    Rest {
        said: &'static str,
        id: String,
        snoozed: Option<i64>,
        settled: bool,
    },
    /// A project unpinned: what was said of it before.
    Project {
        key: std::path::PathBuf,
        state: alpaa_engine::projects::ProjectState,
    },
    /// A banked reset of this ChatGPT account, spent once the moment ends (`usage`): taken
    /// back, nothing is spent.
    /// Conversations an import made, and the words that say so: Ctrl+Z puts them in the trash.
    Import { ids: Vec<String>, said: String },
    /// A folder untied from a conversation: its folders before, the one untied, the words.
    Folder {
        id: String,
        before: Vec<std::path::PathBuf>,
        gone: std::path::PathBuf,
        said: String,
    },
    /// A goal cleared or replaced: back as it was, and the words that say so. Boxed: an
    /// objective may be long.
    Goal {
        id: String,
        goal: Box<alpaa_engine::goal::Goal>,
        said: &'static str,
    },
    /// Children tidied out of conversation `parent`'s track, and the words that say so: back in
    /// it.
    Tidied {
        parent: String,
        ids: Vec<String>,
        said: String,
    },
    /// Child `id` detached from the track of `from`: back in it.
    Detached { id: String, from: String },
    /// Fork `id` of conversation `from`: to the trash, `from` shown again.
    Fork { id: String, from: String },
    /// A scheduled task removed, at its place: back. Boxed: larger than most.
    Schedule {
        at: usize,
        schedule: Box<alpaa_engine::schedules::Schedule>,
    },
    /// Presets removed in a row, each with its place as the host told it: back, the last first.
    Preset(Vec<(usize, alpaa_engine::presets::Preset)>),
    /// A ready-made agent back to its defaults: as it was, and the words that say so. Boxed:
    /// larger than most.
    ReadyAgent {
        was: Box<alpaa_engine::ready::Changed>,
        said: String,
    },
    /// A wake-up of conversation `id` stopped, at its place: back. Boxed: larger than most.
    Wake {
        id: String,
        at: usize,
        wake: Box<alpaa_engine::wake::Wake>,
    },
    /// Rules a project kept in one tool only, added to their shared files, and the words that say
    /// so: taken back out.
    Rules {
        added: Vec<alpaa_engine::tool_rules::add::Added>,
        said: String,
    },
    /// An answer written as a rule in a folder's instructions file ("Always"), and the words
    /// that say so: taken back out. Boxed: a path and a line, larger than most.
    Always {
        rule: Box<alpaa_engine::questions::always::Rule>,
        said: String,
    },
    /// A gesture on the rooms (`rooms`): each room as it was, a room merged away back, and the
    /// words that say what was done.
    Room {
        rooms: Vec<(String, alpaa_engine::rooms::Room)>,
        restore: Option<String>,
        said: String,
    },
    /// A change of work list `list`: the edits that take it back, in their order, and the words
    /// that say what was done.
    Worklist {
        list: String,
        edits: Vec<alpaa_engine::worklists::Edit>,
        said: &'static str,
    },
}

impl<P: Port> App<P> {
    /// The list's rows, as the keys move on them.
    pub fn listed(&self) -> Vec<Listed> {
        let families = self.families();
        // Each family's project: from its active branch's first folder (its repository in a copy).
        let keys: Vec<Option<std::path::PathBuf>> = families
            .iter()
            .map(|f| {
                let meta = self.family_meta(f);
                let folder = match meta.in_copy() {
                    Some(copy) => &copy.repo,
                    None => meta.folders.first()?,
                };
                Some(self.projects.of(folder).to_path_buf())
            })
            .collect();
        // What the sections know of each family: read from the threads and the approvals.
        let risen = self.risen();
        // Each family's working copy, owned: the families move into their rows below (a short
        // path for each in a copy).
        let copies: Vec<Option<std::path::PathBuf>> = families
            .iter()
            .map(|f| self.family_meta(f).in_copy().map(|c| c.path.clone()))
            .collect();
        let placed: Vec<Placed> = families
            .iter()
            .zip(&keys)
            .zip(&copies)
            .map(|((f, key), copy)| Placed {
                project: key.as_deref(),
                copy: copy.as_deref(),
                ..self.placed_of(f, &risen)
            })
            .collect();
        let layout = Layout {
            projects: &self.projects,
            grouping: self.grouping,
            days: self.put_away_days,
            now: self.now_ms,
            open: &self.side_open,
            more: &self.side_more,
        };
        items::listed(families, &placed, &layout)
    }

    /// What the sections know of family `f`, its project aside (read from the threads and the
    /// approvals): its menus ask where it shows.
    /// `risen`: what calls the user in the tracks (`risen`).
    pub(super) fn placed_of(
        &self,
        f: &Family,
        risen: &std::collections::HashSet<&str>,
    ) -> Placed<'static> {
        let threads = || f.members.iter().filter_map(|m| self.threads.get(m));
        let target = self.family_member(f);
        let meta = self.family_meta(f);
        let unseen = self.seen.of(target);
        // A question or a goal waiting on any branch calls the user from the row, whichever
        // branch it opens.
        let asks = |m: &alpaa_engine::conversations::Meta| {
            alpaa_engine::goal::waits_for_user(m.goal.as_ref())
                || alpaa_engine::questions::waits_for_user(m)
        };
        let metas_ask = match f.members.len() {
            1 => asks(meta),
            _ => f.members.iter().filter_map(|m| self.meta(m)).any(asks),
        };
        Placed {
            project: None,
            pinned: f.pinned,
            created: f.created,
            updated: meta.updated,
            working: threads().any(|t| t.running()),
            waiting: f.members.iter().any(|m| self.approvals.contains_key(m))
                || threads().any(|t| t.failure.is_some())
                || metas_ask
                // What waits for the user in a track, not in the list, rises here.
                || f.members.iter().any(|m| risen.contains(m.as_str())),
            snoozed: meta.snoozed,
            settled: meta.settled,
            back: meta.back,
            room: meta.room.is_some(),
            failed_unseen: unseen == Some(alpaa_engine::unseen::Unseen::Failed),
            done_unseen: unseen == Some(alpaa_engine::unseen::Unseen::Finished),
            // Its working copy: set by who lays the list out (a borrow of the families).
            copy: None,
            shown: self.current.as_ref().is_some_and(|c| f.members.contains(c)),
        }
    }

    /// The family of the list's highlighted row; None on a section's or a project's row.
    pub(super) fn listed_family(&self) -> Option<Family> {
        match self.listed().into_iter().nth(self.list_sel)? {
            Listed::Family(f) => Some(*f),
            _ => None,
        }
    }

    /// The row of the family conversation `id` is in; hidden in a folded section, the sections
    /// open to show it; in a closed project, its project's row.
    pub(super) fn list_row_of(&mut self, id: &str) -> Option<usize> {
        let mine = |r: &Listed| {
            r.family()
                .is_some_and(|f| f.members.iter().any(|m| m == id))
        };
        if let Some(k) = self.listed().iter().position(mine) {
            return Some(k);
        }
        for s in [
            Section::Pinned,
            Section::Working,
            Section::Snoozed,
            Section::Settled,
        ] {
            self.side_open.insert(s, true);
        }
        let rows = self.listed();
        if let Some(k) = rows.iter().position(mine) {
            return Some(k);
        }
        let folder = self.meta(id).and_then(|m| m.folders.first().cloned())?;
        let key = self.projects.of(&folder);
        rows.iter()
            .position(|r| matches!(r, Listed::Project { key: k, .. } if k == key))
    }

    /// A section's or a project's row folded or unfolded: a section here, a project for every
    /// interface (`projects.json`), shown at once.
    pub(super) fn fold(&mut self, row: Listed) {
        match row {
            Listed::Section { section, open, .. } => {
                self.side_open.insert(section, !open);
            }
            Listed::Project { key, .. } => {
                let mut state = self.projects.state(&key);
                state.closed = !state.closed;
                self.set_project(key, state);
            }
            Listed::More { key, .. } => {
                if !self.side_more.remove(&key) {
                    self.side_more.insert(key);
                }
            }
            Listed::Family(_) => {}
        }
    }

    /// The family of the conversation shown.
    pub(super) fn shown_family(&self) -> Option<Family> {
        let id = self.current.as_deref()?;
        self.families()
            .into_iter()
            .find(|f| f.members.iter().any(|m| m == id))
    }

    /// Whether the conversation shown is pinned (None: none is shown).
    pub fn shown_pinned(&self) -> Option<bool> {
        self.shown_family().map(|f| f.pinned.is_some())
    }

    /// Pins the family of the conversation shown, or unpins it (Ctrl+Z puts it back a moment
    /// after, in its place).
    pub(super) fn toggle_pin(&mut self) {
        let Some(f) = self.shown_family() else {
            return;
        };
        match f.pinned {
            Some(at) => {
                self.set_pin(&f.root, None);
                self.undo = Some((Undo::Unpin { root: f.root, at }, self.now));
            }
            None => self.set_pin(&f.root, Some(self.now_ms)),
        }
    }

    /// The pin set here at once (the engine's list follows) and in the engine.
    fn set_pin(&mut self, root: &str, at: Option<i64>) {
        if let Some(m) = self.list.iter_mut().find(|m| m.id == root) {
            m.pinned = at;
        }
        self.port.set_pinned(root, at);
        // The highlighted row follows its conversation to its new place.
        if let Some(k) = self.list_row_of(root) {
            self.list_sel = k;
        }
    }

    /// The undo offered now, while its moment lasts.
    pub fn undo_offered(&self) -> Option<&Undo> {
        self.undo
            .as_ref()
            .filter(|(_, at)| self.now.saturating_duration_since(*at) < UNDO)
            .map(|(u, _)| u)
    }

    /// Ctrl+Z: the last action undone, while it is offered; whether one was.
    pub(crate) fn undo(&mut self) -> bool {
        // A banked reset counting down is taken back first: nothing else stands in its way.
        if self.reset_wait.take().is_some() {
            return true;
        }
        // Cloned: the root outlives the borrow of the offer.
        let Some(undo) = self.undo_offered().cloned() else {
            return false;
        };
        self.undo = None;
        match undo {
            Undo::Unpin { root, at } => self.set_pin(&root, Some(at)),
            Undo::Side { id } => self.port.side(&id, crate::port::Side::Restore),
            Undo::File { id, at, file } => self.put_file_back(&id, at, file),
            Undo::Rest {
                id,
                snoozed,
                settled,
                ..
            } => self.set_rest(&id, Some(snoozed), Some(settled)),
            Undo::Project { key, state } => self.set_project(key, state),
            Undo::Folder {
                id, before, gone, ..
            } => self.put_folder_back(&id, &before, &gone),
            Undo::Import { ids, .. } => self.trash_imported(&ids),
            Undo::Goal { id, goal, .. } => self.port.goal_restore(&id, Some(*goal)),
            Undo::Tidied { parent, ids, .. } => self.port.untidy(&parent, ids),
            Undo::Detached { id, from } => self.port.reattach(&id, &from),
            Undo::Fork { id, from } => self.trash_fork(&id, &from),
            Undo::Wake { id, at, wake } => self.port.put_wake(&id, at, *wake),
            Undo::Schedule { at, schedule } => self.port.put_schedule(at, *schedule),
            Undo::Preset(kept) => {
                for (at, preset) in kept.into_iter().rev() {
                    // Shown at once at its place, as the host puts it back.
                    let place = at.min(self.order.presets.len());
                    // Copied: the one kept here until the settings are read again.
                    self.order.presets.insert(place, preset.clone());
                    if let Some(Overlay::Presets(d)) = &mut self.overlay {
                        d.sel = place;
                    }
                    self.port.put_preset(at, preset);
                }
            }
            Undo::ReadyAgent { was, .. } => _ = self.ready_put(*was),
            Undo::Always { rule, .. } => self.port.always_undo(*rule),
            Undo::Rules { added, .. } => self.port.tool_rules_undo(added),
            Undo::Room { rooms, restore, .. } => self.room_undo(rooms, restore),
            Undo::Worklist { list, edits, .. } => {
                for edit in edits {
                    self.port.worklist_edit(&list, edit);
                }
            }
        }
        true
    }

    /// Looks for the account CLIs while no connector is set up or the providers' dialog is open
    /// (at start, when the dialog opens, and when the terminal comes back into focus, once a
    /// minute at most); otherwise, what was found goes.
    pub(super) fn look_for_clis(&mut self, now: Instant) {
        if !self.wants_clis() {
            // Looked for again at once the next time they are wanted.
            self.found = None;
            self.found_at = None;
            return;
        }
        if self
            .found_at
            .is_some_and(|at| now.saturating_duration_since(at) < LOOK_AGAIN)
        {
            return;
        }
        self.found_at = Some(now);
        self.port.found_clis();
    }

    /// Whether what the machine holds is on screen: the welcome (no connector) or the
    /// providers' dialog.
    pub(super) fn wants_clis(&self) -> bool {
        self.connectors.is_empty() || matches!(self.overlay, Some(Overlay::Providers(_)))
    }
}
