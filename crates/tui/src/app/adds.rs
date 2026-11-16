//! What the terminal adds to a message beside its files (the window's "+" menu, here in the
//! palette): another conversation's context (`ContextPick`: a conversation found by the words
//! typed, then its key points or its whole view, joined as a text file), the folders the
//! conversation works in (`Folders`: its own, the recent ones, a path typed to add one, one
//! untied), and
//! Plan mode, a shortcut to the mode (`alpaa_engine::plus`).

use std::path::{Path, PathBuf};

use alpaa_core::Mode;
use alpaa_engine::clip::Clip;
use alpaa_engine::plus::context::{Shape, Taken, others};
use alpaa_engine::plus::folders::{chosen, name, recent, restored, typed_here};
use alpaa_engine::plus::{folder_not_found, folder_removed};
use crossterm::event::{KeyCode, KeyEvent};

use super::App;
use super::dialog_keys::edit_field;
use super::list::Undo;
use super::overlay::Overlay;
use crate::composer::Composer;
use crate::port::Port;

/// Conversations listed at most: the words typed find the others.
const ROWS: usize = 40;

/// The two forms of a conversation's context, in their order.
pub const SHAPES: [Shape; 2] = [Shape::Points, Shape::View];

/// Another conversation's context being picked.
#[derive(Default)]
pub struct ContextPick {
    pub filter: Composer,
    /// The conversations found, by id and title, taken when it opens and as the filter changes:
    /// the rows never move as the list's order does.
    pub rows: Vec<(String, String)>,
    pub sel: usize,
    /// The conversation picked, by its id: its forms show.
    pub from: Option<String>,
}

/// A row of the folders' dialog.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FolderRow {
    /// One of the conversation's own, the first (where it works) marked.
    Linked(PathBuf, bool),
    Recent(PathBuf),
    Remove(PathBuf),
}

/// The folders' dialog.
pub struct Folders {
    pub rows: Vec<FolderRow>,
    pub sel: usize,
    /// A folder's path typed over the rows: Enter adds it (the terminal has no folder picker).
    pub input: Composer,
    /// Why the path typed was not taken (no such folder), until the next key.
    pub miss: Option<String>,
}

impl<P: Port> App<P> {
    /// Whether the conversation's agent works in Plan mode, and whether it does now.
    pub fn plan_here(&self) -> (bool, bool) {
        let offered = self.modes().contains(&Mode::Plan);
        (offered, offered && self.mode() == Mode::Plan)
    }

    /// Plan, or back to the mode the conversation had before it (supervised when it had none
    /// and the settings' mode is Plan: following them would stay in Plan).
    pub(super) fn toggle_plan(&mut self) {
        let (offered, on) = self.plan_here();
        if !offered {
            return;
        }
        let mode = match (on, self.current.as_deref()) {
            (true, Some(id)) => alpaa_engine::plus::plan::run_mode(
                None,
                self.meta(id).and_then(alpaa_engine::plus::plan::back),
                self.default_mode,
            ),
            _ => Some(Mode::Plan),
        };
        self.set_mode(mode);
    }

    /// Whether the conversation shown offers "Run the plan": the plan a turn in Plan answered
    /// is its last message (`alpaa_engine::plus::plan`).
    pub fn plan_offered(&self) -> bool {
        if self.python_only() {
            return false;
        }
        let Some(id) = self.current.as_deref() else {
            return false;
        };
        let (Some(meta), Some(t)) = (self.meta(id), self.thread()) else {
            return false;
        };
        alpaa_engine::plus::plan::offered(meta, t.running(), t.count)
    }

    /// The modes a plan of the conversation shown may run in besides its own (the mode before
    /// Plan, supervised when Plan is the settings'), the most supervised first, never Plan.
    pub(super) fn plan_modes(&self) -> Vec<Mode> {
        let Some(meta) = self.current.as_deref().and_then(|id| self.meta(id)) else {
            return Vec::new();
        };
        let runs_in = alpaa_engine::plus::plan::runs_in(meta, self.default_mode);
        let mut modes = self.modes();
        modes.retain(|m| *m != Mode::Plan && *m != runs_in);
        modes
    }

    /// Carries the plan out, in `mode` when one is asked (the engine sets the mode and sends the
    /// message); the turn it opens shows from its message, as one sent from here (AGENTS.md §3,
    /// "Streaming").
    pub(super) fn run_plan(&mut self, mode: Option<Mode>) {
        if !self.plan_offered() {
            return;
        }
        self.pressed();
        // Copied: the conversation's id, past the borrows of the calls below.
        let Some(id) = self.current.clone() else {
            return;
        };
        self.sent_from_here(&id);
        let id = id.as_str();
        if let Some(t) = self.threads.get_mut(id) {
            t.scroll = crate::app::Scroll {
                turn: t.count,
                ..Default::default()
            };
            t.failure = None;
        }
        self.port
            .run_plan(id, alpaa_engine::plus::plan_run_message(), mode);
    }

    /// Whether another conversation is there to take context from.
    pub(super) fn others(&self) -> bool {
        !others(&self.list, self.current.as_deref(), "", 1).is_empty()
    }

    pub(super) fn open_context_pick(&mut self) {
        if self.current.is_some() {
            let mut pick = ContextPick::default();
            pick.rows = self.context_rows(&pick);
            self.overlay = Some(Overlay::Context(pick));
        }
    }

    /// The other conversations found by the words typed, the most recent first: id and title.
    pub fn context_rows(&self, pick: &ContextPick) -> Vec<(String, String)> {
        let found = others(&self.list, self.current.as_deref(), &pick.filter.text, ROWS);
        // Copied: the rows outlive the list's borrow (forty short lines at most).
        found
            .into_iter()
            .map(|m| (m.id.clone(), m.title.clone()))
            .collect()
    }

    /// A key in the context's dialog.
    pub(super) fn context_key(&mut self, k: KeyEvent, ctrl: bool) {
        let Some(Overlay::Context(pick)) = &self.overlay else {
            return;
        };
        let n = match pick.from {
            Some(_) => SHAPES.len(),
            None => pick.rows.len(),
        };
        let Some(Overlay::Context(pick)) = &mut self.overlay else {
            return;
        };
        match k.code {
            KeyCode::Up => pick.sel = pick.sel.saturating_sub(1),
            KeyCode::Down | KeyCode::Tab => pick.sel = (pick.sel + 1).min(n.saturating_sub(1)),
            KeyCode::Esc => match pick.from.take() {
                // From the forms back to the list.
                Some(_) => pick.sel = 0,
                None => self.overlay = None,
            },
            // Copied: the overlay that holds it closes before it is read.
            KeyCode::Enter => match pick.from.clone() {
                None => {
                    // Copied: the forms name the conversation picked.
                    if let Some((id, _)) = pick.rows.get(pick.sel).cloned() {
                        pick.from = Some(id);
                        pick.sel = 0;
                    }
                }
                Some(from) => {
                    let shape = SHAPES.get(pick.sel).copied();
                    self.overlay = None;
                    if let Some(shape) = shape {
                        self.read_context(&from, shape);
                    }
                }
            },
            _ if pick.from.is_none() && edit_field(&mut pick.filter, k, ctrl) => {
                pick.sel = 0;
                let rows = self.context_rows_now();
                if let Some(Overlay::Context(pick)) = &mut self.overlay {
                    pick.rows = rows;
                }
            }
            _ => {}
        }
    }

    /// The rows for the context's dialog as it is now (its filter just changed).
    fn context_rows_now(&self) -> Vec<(String, String)> {
        match &self.overlay {
            Some(Overlay::Context(pick)) => self.context_rows(pick),
            _ => Vec::new(),
        }
    }

    /// Conversation `from`'s memory, read for the conversation shown; a chip on its way meanwhile.
    pub(super) fn read_context(&mut self, from: &str, shape: Shape) {
        // Copied: the count, the status line and the port each keep or take the id.
        let Some(id) = self.current.clone() else {
            return;
        };
        // Counted as a file on its way, so a send waits for it.
        *self.joining.entry(id.clone()).or_default() += 1;
        // Copied: the status line names the conversation read for.
        self.context_reading = Some(id.clone());
        self.context_empty = None;
        self.port.context(&id, from, shape);
    }

    /// What came of a context asked for conversation `id`: joined as a text file, or a line.
    pub(super) fn context_read(&mut self, id: String, taken: Option<Taken>) {
        self.context_reading = None;
        if let Some(left) = self.joining.get_mut(&id) {
            *left = left.saturating_sub(1);
            if *left == 0 {
                self.joining.remove(&id);
            }
        }
        match taken {
            Some(t) => self.join_to(
                id,
                vec![Clip::Excerpt {
                    name: t.name,
                    text: t.text,
                }],
            ),
            None => {
                if self
                    .send_when_joined
                    .as_ref()
                    .is_some_and(|(held, _)| *held == id)
                {
                    self.send_when_joined = None;
                }
                self.context_empty = Some(id);
            }
        }
    }

    /// `/issue <n>`: issue or pull request `n` of the first folder's forge, read to join the
    /// draft of the conversation shown.
    pub(super) fn issue_command(&mut self, words: &str) {
        use alpaa_engine::forge::said;
        // Copied: the count, the status line and the port each keep or take the id.
        let Some(id) = self.current.clone() else {
            return;
        };
        // Copied: the port's thread takes the folder.
        let folder = self.folders().first().cloned();
        let (Some(n), Some(folder)) = (said::number_in(words), folder) else {
            let why = match said::number_in(words) {
                None => said::forge_which(),
                Some(_) => said::forge_no_folder(),
            };
            // Owned: the status line keeps its words.
            self.forge_said = Some((id, why.to_string()));
            return;
        };
        // Counted as a file on its way, so a send waits for it.
        *self.joining.entry(id.clone()).or_default() += 1;
        // Allocated: the line while it is read.
        let reading = said::forge_reading().replace("{n}", &n.to_string());
        self.forge_said = Some((id.clone(), reading));
        self.port.forge_item(&id, folder, n);
    }

    /// What came of an issue or a pull request asked for conversation `id`: joined as a text
    /// file, or a line that says why not.
    pub(super) fn forge_item_read(
        &mut self,
        id: String,
        read: Option<Result<(String, String), alpaa_engine::forge::ForgeError>>,
    ) {
        if let Some(left) = self.joining.get_mut(&id) {
            *left = left.saturating_sub(1);
            if *left == 0 {
                self.joining.remove(&id);
            }
        }
        match read {
            Some(Ok((name, text))) => {
                self.forge_said = None;
                self.join_to(id, vec![Clip::Excerpt { name, text }]);
            }
            other => {
                if self
                    .send_when_joined
                    .as_ref()
                    .is_some_and(|(held, _)| *held == id)
                {
                    self.send_when_joined = None;
                }
                let why = match other {
                    Some(Err(e)) => alpaa_engine::forge::said::error(&e),
                    // Owned: the line keeps its words.
                    _ => alpaa_engine::forge::said::forge_too_long().to_string(),
                };
                self.forge_said = Some((id, why));
            }
        }
    }

    /// The status line's words for `/issue`, in the conversation shown.
    pub fn forge_line(&self) -> Option<&str> {
        let current = self.current.as_deref()?;
        self.forge_said
            .as_ref()
            .filter(|(of, _)| of == current)
            .map(|(_, line)| line.as_str())
    }

    /// The status line's words for the context asked last.
    pub fn context_line(&self) -> Option<&'static str> {
        let current = self.current.as_deref()?;
        if self.context_reading.as_deref() == Some(current) {
            return Some(alpaa_engine::plus::context_reading());
        }
        (self.context_empty.as_deref() == Some(current)).then(alpaa_engine::plus::context_empty)
    }

    /// The folders' dialog: the conversation's own, the recent ones, adding one, untying one.
    pub(super) fn open_folders(&mut self) {
        let linked = self.folders();
        // Allocated: the dialog's rows, made when it opens; each owns its path, copied from the
        // list, since the dialog outlives the list's borrow (a few paths).
        let mut rows: Vec<FolderRow> = linked
            .iter()
            .enumerate()
            .map(|(k, f)| FolderRow::Linked(f.clone(), k == 0))
            .collect();
        rows.extend(
            recent(&self.list, linked, &self.worked_in)
                .into_iter()
                .map(FolderRow::Recent),
        );
        rows.extend(linked.iter().cloned().map(FolderRow::Remove));
        self.overlay = Some(Overlay::Folders(Folders {
            rows,
            sel: 0,
            input: Composer::default(),
            miss: None,
        }));
    }

    /// A key in the folders' dialog.
    pub(super) fn folders_key(&mut self, k: KeyEvent, ctrl: bool) {
        let Some(Overlay::Folders(d)) = &mut self.overlay else {
            return;
        };
        d.miss = None;
        // A path typed: Enter adds it, made whole (`~`, a path from where the terminal runs) and
        // only once it is a folder of this PC; else the dialog says why and stays.
        if k.code == KeyCode::Enter && !d.input.text.trim().is_empty() {
            match typed_here(&d.input.text) {
                Some(path) => {
                    self.overlay = None;
                    self.add_folder(path);
                }
                None => {
                    // Allocated: the line, shown until the next key.
                    d.miss = Some(folder_not_found().replace("{path}", d.input.text.trim()));
                }
            }
            return;
        }
        match k.code {
            KeyCode::Up => d.sel = d.sel.saturating_sub(1),
            KeyCode::Down | KeyCode::Tab => d.sel = (d.sel + 1).min(d.rows.len().saturating_sub(1)),
            KeyCode::Esc => self.overlay = None,
            // Copied: the dialog, which holds the row, closes before its path is used.
            KeyCode::Enter => match d.rows.get(d.sel).cloned() {
                Some(FolderRow::Linked(f, _) | FolderRow::Recent(f)) if self.current.is_none() => {
                    // From no conversation: a new one, in it.
                    self.overlay = None;
                    self.new_in(vec![f]);
                }
                Some(FolderRow::Linked(f, _) | FolderRow::Recent(f)) => {
                    self.overlay = None;
                    self.choose_folder(f);
                }
                Some(FolderRow::Remove(f)) => {
                    self.overlay = None;
                    self.unlink_folder(f);
                }
                None => {}
            },
            _ => {
                edit_field(&mut d.input, k, ctrl);
            }
        }
    }

    /// The conversation shown works in `folder` from now on: one of its own comes first,
    /// another takes the first one's place.
    fn choose_folder(&mut self, folder: PathBuf) {
        let list = chosen(self.folders(), folder);
        self.set_folders_here(list);
    }

    fn add_folder(&mut self, folder: PathBuf) {
        let Some(id) = self.current.as_deref() else {
            // From no conversation: a new one, in it.
            self.new_in(vec![folder]);
            return;
        };
        if let Some(m) = self.list.iter_mut().find(|m| m.id == id)
            && !m.folders.contains(&folder)
        {
            // Copied: the list shows it now; the engine keeps its own.
            m.folders.push(folder.clone());
        }
        self.port.add_folder(id, folder);
    }

    /// Unties `folder` at once, offered back a moment (Ctrl+Z).
    fn unlink_folder(&mut self, folder: PathBuf) {
        let Some(id) = self.current.as_deref() else {
            return;
        };
        let Some(m) = self.list.iter_mut().find(|m| m.id == id) else {
            return;
        };
        // Copied: the list as it was, for the undo; the line names the folder.
        let before = m.folders.clone();
        m.folders.retain(|f| *f != folder);
        let said = folder_removed().replace("{name}", &name(&folder));
        // Copied: the undo names its conversation.
        let id = id.to_string();
        self.port.remove_folder(&id, folder.clone());
        let undo = Undo::Folder {
            id,
            before,
            gone: folder,
            said,
        };
        self.undo = Some((undo, self.now));
    }

    /// Ctrl+Z on a folder untied: back in the list as it is now (`plus::folders::restored`).
    pub(super) fn put_folder_back(&mut self, id: &str, before: &[PathBuf], gone: &Path) {
        let now = self.meta(id).map_or(&[][..], |m| m.folders.as_slice());
        let list = restored(now, before, gone, None);
        if let Some(m) = self.list.iter_mut().find(|m| m.id == id) {
            // Copied: the list shows them now; the engine keeps its own.
            m.folders = list.clone();
        }
        self.port.set_folders(id, list);
    }

    /// The conversation shown works in `list` from now on: shown at once, kept by the engine.
    fn set_folders_here(&mut self, list: Vec<PathBuf>) {
        let Some(id) = self.current.as_deref() else {
            return;
        };
        if let Some(m) = self.list.iter_mut().find(|m| m.id == id) {
            // Copied: the list shows them now; the engine keeps its own.
            m.folders = list.clone();
        }
        self.port.set_folders(id, list);
    }
}
