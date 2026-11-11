//! "Import conversations" in the terminal, from the palette: every conversation the import knows
//! of (`alpaa_engine::import::listing`), the newest first, as the window lists them: a filter
//! typed over the rows, the arrows, Space ticks the row under the cursor (it types once letters
//! were typed, until an arrow), Enter imports what is ticked (else that row). An export or a
//! session's log is added by typing or pasting its path (the terminal has no file picker): Enter
//! lists it. Once imported, one conversation opens, several show in the list, the first of them
//! open; Ctrl+Z puts what the import made in the trash.

use alpaa_engine::import::said as w;
use alpaa_engine::import::{Chosen, Found, Listing};
use alpaa_engine::picks::filter_words;
use crossterm::event::{KeyCode, KeyEvent};

use super::dialog_keys::edit_field;
use super::list::Undo;
use super::overlay::Overlay;
use super::{App, Focus};
use crate::composer::Composer;
use crate::port::Port;

/// The dialog, while it is open.
#[derive(Default)]
pub struct ImportPick {
    pub filter: Composer,
    /// The list as last told.
    pub listing: Listing,
    /// The rows the filter's words find, by their place in the list (made when either changes,
    /// never per frame).
    pub shown: Vec<usize>,
    /// The rows ticked, by their source's key: they stay ticked while the filter hides them.
    pub ticked: Vec<String>,
    /// The row under the cursor, by its key: it keeps its row as the list is read.
    pub cursor: Option<String>,
    /// An import asked here: the number of the last outcome before it, and its picks' keys.
    pub asked: Option<(u64, Vec<String>)>,
    /// Letters were typed in the filter since the cursor last moved: Space types too.
    pub typing: bool,
    /// How the last import or file asked here ended, when the dialog stays (it did not go
    /// through, brought nothing, or the path names no file), and whether that went wrong.
    pub said: Option<(String, bool)>,
}

impl ImportPick {
    /// The rows shown made again. The filter `typed`, the cursor goes to the first of them; the
    /// list told again, it keeps its row if that still shows.
    fn refilter(&mut self, typed: bool) {
        // Allocated: the words typed, folded once per change.
        let words = filter_words(&self.filter.text);
        let rows = &self.listing.rows;
        // Allocated: the rows shown, once per change of the list or the filter.
        self.shown = (0..rows.len())
            .filter(|&k| w::matches(&rows[k], &words))
            .collect();
        if typed || self.sel_of().is_none() {
            // Copied: the cursor names its row while the list changes.
            self.cursor = self.shown.first().map(|&k| rows[k].key.clone());
        }
    }

    /// The cursor's place among the rows shown.
    fn sel_of(&self) -> Option<usize> {
        let key = self.cursor.as_deref()?;
        self.shown
            .iter()
            .position(|&k| self.listing.rows[k].key == key)
    }

    /// The cursor's place among the rows shown (the first when none).
    pub fn sel(&self) -> usize {
        self.sel_of().unwrap_or(0)
    }

    /// The row under the cursor.
    pub fn cursor_row(&self) -> Option<&Found> {
        self.shown.get(self.sel()).map(|&k| &self.listing.rows[k])
    }

    fn set_sel(&mut self, at: usize) {
        if let Some(&k) = self.shown.get(at) {
            // Copied: the cursor names its row while the list changes.
            self.cursor = Some(self.listing.rows[k].key.clone());
        }
        self.typing = false;
    }

    /// A path is being typed in the filter (a folder's separator, or `~` first): Space types
    /// then, a path may hold one.
    pub fn typing_path(&self) -> bool {
        let text = self.filter.text.trim_start().trim_start_matches('"');
        text.contains(['/', '\\']) || text.starts_with('~')
    }

    /// The name of the file being typed (the end of its path), for the line that says Enter
    /// adds it; read in the text alone (the disk is looked at on Enter).
    pub fn typed_name(&self) -> Option<&str> {
        if !self.typing_path() {
            return None;
        }
        let text = self.filter.text.trim().trim_matches('"');
        text.rsplit(['/', '\\']).next().filter(|n| !n.is_empty())
    }

    /// What Enter imports: the rows ticked, else the one under the cursor.
    pub fn picks(&self) -> Vec<Chosen> {
        if self.ticked.is_empty() {
            return self
                .cursor_row()
                .filter(|r| r.pickable())
                .map(Found::chosen)
                .into_iter()
                .collect();
        }
        self.listing
            .rows
            .iter()
            .filter(|r| r.pickable() && self.ticked.contains(&r.key))
            .map(Found::chosen)
            .collect()
    }

    /// Text pasted (a path, or a drop): into the filter, on one line.
    pub fn paste(&mut self, text: &str) {
        self.filter.insert(&text.replace(['\r', '\n'], " "));
        self.typing = true;
        self.said = None;
        self.refilter(true);
    }
}

impl<P: Port> App<P> {
    pub(super) fn open_import(&mut self) {
        self.overlay = Some(Overlay::Import(ImportPick::default()));
        self.port.import_list();
    }

    /// The dialog closes: the list is no longer asked for.
    pub(super) fn close_import(&mut self) {
        self.overlay = None;
        self.port.import_list_stop();
    }

    /// Whatever dialog is open closes (a click beside it, a letter for the composer); the
    /// import's no longer asks for its list.
    pub(super) fn close_dialog(&mut self) {
        if matches!(self.overlay, Some(Overlay::Import(_))) {
            self.port.import_list_stop();
        }
        self.overlay = None;
    }

    /// A key in the dialog.
    pub(super) fn import_key(&mut self, k: KeyEvent, ctrl: bool) {
        let Some(Overlay::Import(p)) = &mut self.overlay else {
            return;
        };
        let n = p.shown.len();
        match k.code {
            KeyCode::Esc => self.close_import(),
            KeyCode::Up => p.set_sel(p.sel().saturating_sub(1)),
            KeyCode::Down | KeyCode::Tab => p.set_sel((p.sel() + 1).min(n.saturating_sub(1))),
            KeyCode::PageUp => p.set_sel(p.sel().saturating_sub(PAGE)),
            KeyCode::PageDown => p.set_sel((p.sel() + PAGE).min(n.saturating_sub(1))),
            KeyCode::Char(' ') if !ctrl && !p.typing && !p.typing_path() => self.import_tick(None),
            KeyCode::Enter if p.typing_path() => self.import_typed(),
            KeyCode::Enter => self.import_go(),
            _ => {
                if edit_field(&mut p.filter, k, ctrl) {
                    p.typing = !p.filter.text.is_empty();
                    p.said = None;
                    p.refilter(true);
                }
            }
        }
    }

    /// Enter on a path typed: the file it names listed, the filter emptied for its chats; a path
    /// that names no file here imports the rows it finds (a project's folder), or says so.
    fn import_typed(&mut self) {
        let Some(Overlay::Import(p)) = &mut self.overlay else {
            return;
        };
        let text = p.filter.text.trim().trim_matches('"');
        match alpaa_engine::import::typed_file(text) {
            Some(path) => {
                p.filter = Composer::default();
                p.typing = false;
                p.said = None;
                p.refilter(true);
                self.port.import_list_file(path);
            }
            None if !p.shown.is_empty() => self.import_go(),
            None => {
                let name = p.typed_name().unwrap_or(text);
                p.said = Some((w::pick_no_file().replace("{name}", name), true));
            }
        }
    }

    /// The box of row `at` (shown), else the cursor's, ticked or no longer.
    pub(super) fn import_tick(&mut self, at: Option<usize>) {
        let Some(Overlay::Import(p)) = &mut self.overlay else {
            return;
        };
        if p.asked.is_some() {
            return;
        }
        if let Some(at) = at {
            p.set_sel(at);
        }
        p.typing = false;
        let Some(row) = p.cursor_row() else {
            return;
        };
        if !row.pickable() {
            return;
        }
        match p.ticked.iter().position(|t| *t == row.key) {
            Some(i) => {
                p.ticked.remove(i);
            }
            // Owned: the ticks outlive the list they were made on.
            None => p.ticked.push(row.key.clone()),
        }
    }

    /// Enter: what is ticked (else the cursor's row) imported.
    fn import_go(&mut self) {
        let Some(Overlay::Import(p)) = &mut self.overlay else {
            return;
        };
        if p.asked.is_some() {
            return;
        }
        let picks = p.picks();
        if picks.is_empty() {
            return;
        }
        let after = p.listing.imported.as_ref().map_or(0, |i| i.n);
        // Copied: the outcome is known by its picks' keys (a few).
        p.asked = Some((after, picks.iter().map(|c| c.key.clone()).collect()));
        p.said = None;
        self.port.import_chosen(picks, after);
    }

    /// The list, as the engine tells it: shown, and an import asked here that ended says so.
    pub(super) fn listing_came(&mut self, listing: Listing) {
        let Some(Overlay::Import(p)) = &mut self.overlay else {
            return;
        };
        p.listing = listing;
        p.refilter(false);
        let Some((before, keys)) = &p.asked else {
            return;
        };
        // Its own outcome, never another interface's that ended first.
        let Some(done) = p
            .listing
            .imported
            .as_ref()
            .filter(|i| i.n > *before && i.keys == *keys)
        else {
            return;
        };
        // What did not go through stays told in the dialog, the rows saying what came.
        let stays = match &done.problem {
            Some(problem) => Some((w::problem(problem), true)),
            None if done.ids.is_empty() => Some((w::pick_empty().to_string(), false)),
            None => None,
        };
        if let Some(said) = stays {
            p.said = Some(said);
            p.asked = None;
            p.ticked.clear();
            return;
        }
        // Copied: the dialog closes before they are used (a few ids).
        let (ids, created) = (done.ids.clone(), done.created.clone());
        self.close_import();
        if let Some(first) = ids.first() {
            self.select(first);
            self.focus = Focus::Composer;
        }
        if ids.len() > 1 {
            self.list_shown = true;
        }
        if !created.is_empty() {
            let said = w::done(created.len());
            self.undo = Some((Undo::Import { ids: created, said }, self.now));
        }
    }

    /// Ctrl+Z on an import: what it made goes to the trash (restorable there).
    pub(super) fn trash_imported(&mut self, ids: &[String]) {
        for id in ids {
            self.port.trash(id);
            if let Some(m) = self.list.iter_mut().find(|m| m.id == *id) {
                // Shown at once; the engine's list follows.
                m.trashed = Some(self.now_ms);
            }
        }
        if self.current.as_ref().is_some_and(|c| ids.contains(c)) {
            self.current = None;
        }
    }
}

/// Rows a page key moves the cursor by.
const PAGE: usize = 8;
