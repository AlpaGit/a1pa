//! "Import conversations": every conversation the import knows of, listed without importing any
//! (`alpaa_engine::import::listing`), to import the ones picked. Each row says its name, the date
//! and time of its last message, its source and its project, and what importing it would do
//! (already imported, new messages, in the trash). The list comes from the engine as it is read,
//! off this thread; its rows keep their places meanwhile. A filter, a box per row, a cursor (the
//! arrows, Space ticks, Enter imports what is ticked, else the row under the cursor), and one
//! main button. Opened on the rows: Space and Enter work at once, and what is typed goes to the
//! filter. Once imported, one conversation opens, several show in the list, with Undo
//! (`ImportPickEvent::Done`); what did not go through stays told here.

#[path = "import_pick_view.rs"]
mod view;

use alpaa_engine::import::said as w;
use alpaa_engine::import::{Chosen, Found, Listing, Shelf};
use alpaa_engine::picks::filter_words;
use alpaa_ui::TextArea;
use alpaa_ui::TextAreaEvent;
use gpui::{
    AppContext, Context, Entity, EventEmitter, FocusHandle, KeyDownEvent, PathPromptOptions,
    ScrollStrategy, SharedString, Subscription, Task, UniformListScrollHandle, Window,
};

use crate::model::Model;

pub enum ImportPickEvent {
    Dismiss,
    /// The picked conversations are imported: what they are now, those the import made (an undo
    /// puts these in the trash), and whether it logged anything.
    Done {
        ids: Vec<String>,
        created: Vec<String>,
        news: bool,
    },
}

/// Rows a page key moves the cursor by (about what the dialog shows at once).
const PAGE: usize = 8;

/// A row shown, its words made once per change of the list or the filter (never a frame).
struct Shown {
    /// Its place in the list.
    at: usize,
    /// Its element's id, stable as the list changes (its source's key).
    id: SharedString,
    title: SharedString,
    date: SharedString,
    about: SharedString,
    state: Option<SharedString>,
}

/// An import asked here: the number of the last outcome before it, and its picks' keys.
struct Asked {
    before: u64,
    keys: Vec<String>,
}

pub struct ImportPick {
    model: Entity<Model>,
    filter: Entity<TextArea>,
    /// The rows, as one tab stop: its cursor, Space, Enter.
    list_focus: FocusHandle,
    /// The list as last told (a share of the engine's).
    listing: std::sync::Arc<Listing>,
    shown: Vec<Shown>,
    /// The rows ticked, by their source's key: they stay ticked while the filter hides them.
    ticked: Vec<String>,
    /// The row under the cursor, by its key: it keeps its row as the list is read.
    cursor: Option<String>,
    scroll: UniformListScrollHandle,
    asked: Option<Asked>,
    /// How the last import asked here ended, when the dialog stays (it did not go through, or
    /// brought nothing), and whether that went wrong; until another is asked.
    said: Option<(SharedString, bool)>,
    _watch: Task<()>,
    _subs: Vec<Subscription>,
}

impl EventEmitter<ImportPickEvent> for ImportPick {}

impl ImportPick {
    pub fn new(model: Entity<Model>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let filter = cx.new(|cx| {
            TextArea::new(window, cx)
                .placeholder_fn(w::pick_filter)
                .max_lines(1)
                .submit_on_enter(true)
        });
        // Allocated: the dialog's one subscription, kept while it lives.
        let subs = vec![cx.subscribe(
            &filter,
            |this: &mut ImportPick, _, ev: &TextAreaEvent, cx| match ev {
                TextAreaEvent::Changed => this.refilter(true, cx),
                TextAreaEvent::Submit => this.confirm(cx),
                TextAreaEvent::Cancel => cx.emit(ImportPickEvent::Dismiss),
                _ => {}
            },
        )];
        // A share of the engine's handle, read past the model's borrow.
        let engine = model.read(cx).engine.clone();
        // The sources looked at again; what was read before shows meanwhile.
        engine.import_list();
        let mut told = engine.listing_watch();
        // Shared: the list as told, a pointer (the engine keeps it).
        let listing = std::sync::Arc::clone(&told.borrow_and_update());
        let watch = cx.spawn(async move |this, cx| {
            while told.changed().await.is_ok() {
                // Shared: the list as told, a pointer.
                let listing = std::sync::Arc::clone(&told.borrow_and_update());
                if this.update(cx, |p, cx| p.told(listing, cx)).is_err() {
                    return;
                }
            }
        });
        let mut pick = ImportPick {
            model,
            filter,
            list_focus: cx.focus_handle().tab_stop(true),
            listing,
            shown: Vec::new(),
            ticked: Vec::new(),
            cursor: None,
            scroll: UniformListScrollHandle::new(),
            asked: None,
            said: None,
            _watch: watch,
            _subs: subs,
        };
        pick.refilter(false, cx);
        pick
    }

    /// The dialog opens on its rows.
    pub fn focus(&self, window: &mut Window) {
        window.focus(&self.list_focus);
    }

    /// The engine told the list again: shown, and the import asked here, once it ended, says so.
    fn told(&mut self, listing: std::sync::Arc<Listing>, cx: &mut Context<Self>) {
        self.listing = listing;
        self.refilter(false, cx);
        let Some(asked) = &self.asked else {
            return;
        };
        // Its own outcome, never another interface's that ended first.
        let Some(done) = self
            .listing
            .imported
            .as_ref()
            .filter(|i| i.n > asked.before && i.keys == asked.keys)
        else {
            return;
        };
        self.asked = None;
        self.ticked.clear();
        // What did not go through stays told here, the dialog open, the rows saying what came.
        if let Some(p) = &done.problem {
            self.said = Some((w::problem(p).into(), true));
        } else if done.ids.is_empty() {
            self.said = Some((w::pick_empty().into(), false));
        } else {
            cx.emit(ImportPickEvent::Done {
                // Copied: the event outlives the list it comes from (a few ids).
                ids: done.ids.clone(),
                created: done.created.clone(),
                news: done.messages > 0,
            });
        }
        cx.notify();
    }

    /// The rows the filter's words find, their words made now. The filter `typed`, the cursor
    /// goes to the first of them; the list told again, it keeps its row if that still shows.
    fn refilter(&mut self, typed: bool, cx: &mut Context<Self>) {
        // Allocated: the words typed, folded once per change (never a frame).
        let words = filter_words(self.filter.read(cx).text());
        let rows = &self.listing.rows;
        // Allocated: the rows shown and their words, once per change of the list or the filter.
        self.shown = (0..rows.len())
            .filter(|&k| w::matches(&rows[k], &words))
            .map(|at| shown(at, &rows[at]))
            .collect();
        let keeps = !typed
            && self
                .cursor
                .as_ref()
                .is_some_and(|c| self.shown.iter().any(|s| rows[s.at].key == *c));
        if !keeps {
            // Copied: the cursor names its row while the list changes.
            self.cursor = self.shown.first().map(|s| rows[s.at].key.clone());
            self.scroll.scroll_to_item(0, ScrollStrategy::Top);
        }
        cx.notify();
    }

    /// The row under the cursor.
    fn cursor_row(&self) -> Option<&Found> {
        let key = self.cursor.as_deref()?;
        self.listing.rows.iter().find(|r| r.key == key)
    }

    /// The cursor's place among the rows shown.
    fn cursor_at(&self) -> Option<usize> {
        let key = self.cursor.as_deref()?;
        self.shown
            .iter()
            .position(|s| self.listing.rows[s.at].key == key)
    }

    fn set_cursor(&mut self, at: usize, cx: &mut Context<Self>) {
        if let Some(s) = self.shown.get(at) {
            // Copied: the cursor names its row while the list changes.
            self.cursor = Some(self.listing.rows[s.at].key.clone());
            self.scroll.scroll_to_item(at, ScrollStrategy::Center);
            cx.notify();
        }
    }

    /// Down and Up: from the filter, Down goes to the rows; on the first row, Up goes back to
    /// the filter.
    fn step(&mut self, down: bool, window: &mut Window, cx: &mut Context<Self>) {
        let in_filter = !self.list_focus.is_focused(window);
        if in_filter {
            if down && !self.shown.is_empty() {
                window.focus(&self.list_focus);
                cx.notify();
            }
            return;
        }
        let at = self.cursor_at().unwrap_or(0);
        match (down, at) {
            (false, 0) => self.filter.read(cx).focus(window),
            (false, at) => self.set_cursor(at - 1, cx),
            (true, at) => self.set_cursor((at + 1).min(self.shown.len().saturating_sub(1)), cx),
        }
    }

    /// Page Up and Page Down: the cursor a page of rows further, on the rows.
    fn page(&mut self, down: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.shown.is_empty() {
            return;
        }
        window.focus(&self.list_focus);
        let at = self.cursor_at().unwrap_or(0);
        let last = self.shown.len() - 1;
        let to = if down {
            (at + PAGE).min(last)
        } else {
            at.saturating_sub(PAGE)
        };
        self.set_cursor(to, cx);
    }

    /// Space, or a click on a row: its box ticked, or no longer.
    fn toggle(&mut self, key: &str, cx: &mut Context<Self>) {
        let pickable = self
            .listing
            .rows
            .iter()
            .any(|r| r.key == key && r.pickable());
        if !pickable || self.asked.is_some() {
            return;
        }
        match self.ticked.iter().position(|k| k == key) {
            Some(at) => {
                self.ticked.remove(at);
            }
            // Owned: the ticks outlive the list they were made on.
            None => self.ticked.push(key.to_string()),
        }
        cx.notify();
    }

    /// How many conversations Enter and the main button would import: the rows ticked, else the
    /// one under the cursor (counted, nothing made, each frame).
    fn pick_count(&self) -> usize {
        if self.ticked.is_empty() {
            return usize::from(self.cursor_row().is_some_and(Found::pickable));
        }
        self.listing
            .rows
            .iter()
            .filter(|r| r.pickable() && self.ticked.contains(&r.key))
            .count()
    }

    /// What Enter and the main button import: the rows ticked, else the one under the cursor.
    fn picks(&self) -> Vec<Chosen> {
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

    fn confirm(&mut self, cx: &mut Context<Self>) {
        if self.asked.is_some() {
            return;
        }
        let picks = self.picks();
        if picks.is_empty() {
            return;
        }
        self.said = None;
        self.asked = Some(Asked {
            before: self.listing.imported.as_ref().map_or(0, |i| i.n),
            // Copied: the outcome is known by its picks' keys (a few).
            keys: picks.iter().map(|p| p.key.clone()).collect(),
        });
        self.model.read(cx).engine.import_chosen(picks);
        cx.notify();
    }

    /// Exports picked with the system's picker, read and listed with the rest.
    fn add_export(&mut self, cx: &mut Context<Self>) {
        // A share of the engine's handle, for the task that waits for the picker.
        let engine = self.model.read(cx).engine.clone();
        let picked = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: None,
        });
        cx.spawn(async move |_, _| {
            let Ok(Ok(Some(paths))) = picked.await else {
                return;
            };
            for path in paths {
                engine.import_list_file(path);
            }
        })
        .detach();
    }

    /// A key typed on the rows that writes a character goes to the filter (Space ticks), and so
    /// does Backspace.
    fn type_on_rows(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let m = &ev.keystroke.modifiers;
        // AltGr comes as Ctrl+Alt: it types characters too.
        if m.platform || m.function || m.control != m.alt {
            return;
        }
        if ev.keystroke.key == "backspace" {
            let text = self.filter.read(cx).text();
            if let Some((cut, _)) = text.char_indices().next_back() {
                // Owned: the field's text without its last character.
                let left = text[..cut].to_string();
                self.filter.update(cx, |f, cx| f.set_text(left, cx));
                self.refilter(true, cx);
            }
            self.filter.read(cx).focus(window);
            cx.stop_propagation();
            return;
        }
        let Some(text) = ev.keystroke.key_char.as_deref() else {
            return;
        };
        if text.is_empty() || text == " " || text.chars().any(char::is_control) {
            return;
        }
        self.filter.read(cx).focus(window);
        self.filter.update(cx, |f, cx| f.insert(text, cx));
        cx.stop_propagation();
    }

    /// What the line beside the buttons says: how far the import under way is (the button says
    /// that it runs) or why it did not go through, else the last file added.
    fn status(&self) -> Option<(SharedString, bool)> {
        let l = &self.listing;
        if self.asked.is_some() {
            // Allocated: the line drawn, once per frame while an import runs.
            let said = match &l.importing {
                Some(i) if i.waiting => w::pick_waiting().to_string(),
                Some(i) if i.total > 1 => w::pick_importing_of()
                    .replace("{done}", &i.done.to_string())
                    .replace("{total}", &i.total.to_string()),
                _ => return None,
            };
            return Some((said.into(), false));
        }
        if let Some(said) = &self.said {
            // A share of the line kept.
            return Some(said.clone());
        }
        let (path, shelf) = l.exports.last()?;
        Some((
            w::shelf(path, shelf).into(),
            matches!(shelf, Shelf::Failed(_)),
        ))
    }
}

/// A row's words, made when the list or the filter changes.
fn shown(at: usize, row: &Found) -> Shown {
    // Allocated: the row's words and id, kept while the list and the filter stay as they are.
    Shown {
        at,
        id: format!("import-row-{}", row.key).into(),
        title: if row.read || row.title.is_some() {
            w::title(row).to_string().into()
        } else {
            "…".into()
        },
        date: w::when(row.last.unwrap_or(row.when)).into(),
        about: w::about(row).into(),
        state: w::state(row).map(SharedString::from),
    }
}
