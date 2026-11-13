//! The work lists' panel beside the conversation (`alpaa_engine::worklists`): the lists of the
//! conversation's project, one shown at a time, its items in their rank with their state and the
//! conversation that holds each, the one main action that follows the list (start, pause,
//! resume), and a field to add an item. Closed by default, in the git panel's place (one of them
//! shows at a time). Every change says so in the window's notice, with Undo.

mod edits;
mod items;
mod menus;
mod view;

use std::sync::Arc;
use std::time::{Duration, Instant};

use alpaa_engine::worklists::{Edit, List, NewItem, State};
use alpaa_ui::{Menu, MenuDismissed, PointerMenu, TextArea, TextAreaEvent, TextSize};
use gpui::{AppContext, Context, Entity, EventEmitter, FocusHandle, Subscription, Window};

use crate::model::{Change, Model};

/// The panel's keys, opened and closed (`ToggleWorklist`).
pub const TOGGLE_KEYS: &str = "secondary-shift-k";

/// A click on a menu's own trigger closes it first (outside the menu): it must not reopen it.
const REOPEN_AFTER: Duration = Duration::from_millis(300);

pub enum WorklistEvent {
    Close,
    /// A conversation to show: an item's holder, the coordinator.
    Open(String),
    /// A change said in the window's notice, and what takes it back: edits of `list` applied in
    /// their order.
    Notice {
        text: String,
        undo: Option<(String, Vec<Edit>)>,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum MenuKind {
    /// The project's lists: show another, a new one, one imported.
    Lists,
    /// The list's other actions: how many at once, its profiles, rules, export, rename, trash.
    More,
    /// How many items at once, opened from `More` in its place.
    Parallel,
    /// The executor's preset (false) or the reviewer's (true), opened from `More` in its place.
    Profiles(bool),
}

impl MenuKind {
    /// The button it opens under: a choice opened from `More` stays under it.
    fn trigger(self) -> MenuKind {
        match self {
            MenuKind::Parallel | MenuKind::Profiles(_) => MenuKind::More,
            k => k,
        }
    }
}

struct OpenMenu {
    kind: MenuKind,
    menu: Entity<Menu>,
    /// Where the focus was: it goes back there when the menu closes.
    restore: Option<FocusHandle>,
    _dismissed: Subscription,
}

/// An item's texts being written: in place of its unfolded row.
struct Editing {
    item: u32,
    title: Entity<TextArea>,
    what: Entity<TextArea>,
    done_when: Entity<TextArea>,
    /// Their Enter, Ctrl+Enter and Escape.
    _subs: Vec<Subscription>,
}

/// A field in place of the list's title or rules.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Field {
    Title,
    Rules,
}

pub struct WorklistPanel {
    model: Entity<Model>,
    open: bool,
    /// The list shown, by id; None: the project's first.
    shown: Option<String>,
    /// The item unfolded (its texts, notes and actions), by its number.
    unfolded: Option<u32>,
    editing: Option<Editing>,
    /// The list's title or rules being written.
    field: Option<(Field, Entity<TextArea>)>,
    /// That field's Enter and Escape.
    field_sub: Option<Subscription>,
    /// The field that adds an item: its first line is its title, the rest what to do.
    add: Entity<TextArea>,
    /// The items as one tab stop, and the item its cursor is on.
    items_focus: FocusHandle,
    cursor: Option<u32>,
    menu: Option<OpenMenu>,
    menu_closed: Option<(MenuKind, Instant)>,
    item_menu: Option<PointerMenu>,
    /// The menus' triggers, tab stops like buttons.
    lists_trigger: FocusHandle,
    more_trigger: FocusHandle,
    _subs: Vec<Subscription>,
}

impl EventEmitter<WorklistEvent> for WorklistPanel {}

impl WorklistPanel {
    pub fn new(model: Entity<Model>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let add = cx.new(|cx| {
            TextArea::new(window, cx)
                .placeholder_fn(alpaa_engine::worklists::said::add_hint)
                .min_lines(1)
                .max_lines(6)
                .submit_on_enter(true)
                .text_size(TextSize::Sm)
        });
        let subs = vec![
            cx.subscribe_in(&add, window, |this: &mut Self, _, ev, window, cx| {
                if matches!(ev, TextAreaEvent::Submit) {
                    this.add_item(window, cx);
                }
            }),
            // The lists, as the engine tells them.
            cx.subscribe(&model, |_: &mut Self, _, ch: &Change, cx| {
                if matches!(ch, Change::Worklists | Change::List) {
                    cx.notify();
                }
            }),
        ];
        WorklistPanel {
            model,
            open: false,
            shown: None,
            unfolded: None,
            editing: None,
            field: None,
            field_sub: None,
            add,
            items_focus: cx.focus_handle().tab_stop(true),
            cursor: None,
            menu: None,
            menu_closed: None,
            item_menu: None,
            lists_trigger: cx.focus_handle().tab_stop(true),
            more_trigger: cx.focus_handle().tab_stop(true),
            _subs: subs,
        }
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    pub fn set_open(&mut self, open: bool, cx: &mut Context<Self>) {
        self.open = open;
        cx.notify();
    }

    /// The focus on the items, or on the field that adds one when there is none yet.
    pub fn focus_items(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let empty = self.list(cx).is_none_or(|l| l.items.is_empty());
        match empty {
            true => self.add.read(cx).focus(window),
            false => window.focus(&self.items_focus),
        }
        cx.notify();
    }

    /// Shows list `id` (one just made, imported, or picked in the palette), the panel opened.
    pub fn show_list(&mut self, id: String, cx: &mut Context<Self>) {
        self.shown = Some(id);
        self.unfolded = None;
        self.editing = None;
        self.field = None;
        self.open = true;
        cx.notify();
    }

    /// The folders of the conversation shown (none: a chat, or none shown).
    fn folders(&self, cx: &gpui::App) -> Vec<std::path::PathBuf> {
        let m = self.model.read(cx);
        // Copied: a few paths, out of the model's borrow.
        m.current
            .as_deref()
            .and_then(|id| m.meta(id))
            .map(|meta| meta.folders.clone())
            .unwrap_or_default()
    }

    /// The lists of the project of the conversation shown, oldest first.
    fn lists<'a>(&self, cx: &'a gpui::App) -> Vec<&'a List> {
        let folders = self.folders(cx);
        let m = self.model.read(cx);
        alpaa_engine::worklists::lists_for(&m.worklists, &folders, &m.projects)
    }

    /// The list shown: the one picked if it is still the project's, else its first.
    fn list<'a>(&self, cx: &'a gpui::App) -> Option<&'a List> {
        let lists = self.lists(cx);
        self.shown
            .as_deref()
            .and_then(|id| lists.iter().find(|l| l.id == id).copied())
            .or_else(|| lists.first().copied())
    }

    /// The id of the list shown, owned (a gesture outlives the model's borrow).
    fn list_id(&self, cx: &gpui::App) -> Option<String> {
        // Owned: the gesture's command takes it.
        self.list(cx).map(|l| l.id.clone())
    }

    /// A new list in the project of the conversation shown, shown at once, its title's field
    /// focused to name it.
    pub fn new_list(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.make_list(window, cx, |this, _, window, cx| {
            this.edit_field(Field::Title, window, cx)
        });
    }

    /// The engine, shared with the work done off the window's thread (its writes reach the disk).
    fn engine(&self, cx: &gpui::App) -> Arc<alpaa_engine::Engine> {
        Arc::clone(&self.model.read(cx).engine)
    }

    /// A new list in the project of the conversation shown, made off the window's thread, then
    /// shown and handed to `then` with its id.
    fn make_list(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        then: impl FnOnce(&mut Self, String, &mut Window, &mut Context<Self>) + 'static,
    ) {
        let project = {
            let folders = self.folders(cx);
            alpaa_engine::worklists::project_of(&folders, &self.model.read(cx).projects)
        };
        // Owned: the engine keeps the title.
        let title = alpaa_engine::worklists::said::untitled().to_string();
        let engine = self.engine(cx);
        cx.spawn_in(window, async move |this, cx| {
            let id = cx
                .background_spawn(async move { engine.worklist_new(project, title) })
                .await;
            this.update_in(cx, |this, window, cx| {
                // Copied: the panel keeps the id it shows, the caller the one it acts on.
                this.show_list(id.clone(), cx);
                then(this, id, window, cx);
            })
            .ok();
        })
        .detach();
    }

    /// The field's first line as the new item's title, the rest as what it is; Enter adds it.
    fn add_item(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.add.read(cx).text().trim().to_string();
        if text.is_empty() {
            return;
        }
        self.add.update(cx, |a, cx| a.clear(cx));
        self.add.read(cx).focus(window);
        let (title, what) = match text.split_once('\n') {
            // Owned: the item keeps its texts.
            Some((t, w)) => (t.trim().to_string(), w.trim().to_string()),
            None => (text, String::new()),
        };
        let item = NewItem {
            title,
            what,
            ..NewItem::default()
        };
        match self.list_id(cx) {
            Some(list) => self.add_to(list, item, cx),
            // No list yet: the first item makes one.
            None => self.make_list(window, cx, |this, list, _, cx| this.add_to(list, item, cx)),
        }
    }

    /// Item `item` added to list `list` off the window's thread, said with its Undo.
    fn add_to(&mut self, list: String, item: NewItem, cx: &mut Context<Self>) {
        let engine = self.engine(cx);
        cx.spawn(async move |this, cx| {
            // Copied: the engine takes the id, the notice keeps it.
            let to = list.clone();
            let added = cx
                .background_spawn(async move { engine.worklist_add(&to, item) })
                .await;
            let Some(n) = added else {
                return;
            };
            this.update(cx, |this, cx| {
                this.cursor = Some(n);
                cx.emit(WorklistEvent::Notice {
                    text: alpaa_engine::worklists::said::added().to_string(),
                    undo: Some((list, vec![Edit::Remove { item: n }])),
                });
            })
            .ok();
        })
        .detach();
    }

    /// The list's main action: start it, pause it, resume it; from the conversation shown,
    /// which coordinates it when it has none.
    fn run(&mut self, cx: &mut Context<Self>) {
        let Some((list, running)) = self.list(cx).map(|l| (l.id.clone(), l.running)) else {
            return;
        };
        // Copied: the command takes the conversation's id.
        let from = self.model.read(cx).current.clone();
        let engine = self.engine(cx);
        // Off the window's thread: a coordinator may be made, the list's file written.
        cx.background_spawn(async move { engine.worklist_run(&list, !running, from) })
            .detach();
    }

    /// A change of the list shown, told to the engine off the window's thread and said with its
    /// Undo (`back`: the edits that take it back, from the list as it is now).
    fn change(&mut self, edit: Edit, said: &str, back: Vec<Edit>, cx: &mut Context<Self>) {
        let Some(list) = self.list_id(cx) else {
            return;
        };
        let engine = self.engine(cx);
        // Owned: the notice outlives the gesture.
        let said = said.to_string();
        cx.spawn(async move |this, cx| {
            // Copied: the engine takes the id, the notice keeps it.
            let to = list.clone();
            let changed = cx
                .background_spawn(async move { engine.worklist_edit(&to, edit) })
                .await;
            if !changed {
                return;
            }
            this.update(cx, |_, cx| {
                cx.emit(WorklistEvent::Notice {
                    text: said,
                    undo: (!back.is_empty()).then_some((list, back)),
                })
            })
            .ok();
        })
        .detach();
    }

    /// Item `n` of the list shown, copied out of the model's borrow.
    fn item(&self, n: u32, cx: &gpui::App) -> Option<alpaa_engine::worklists::Item> {
        // Cloned: the gesture reads it after the model's borrow.
        self.list(cx).and_then(|l| l.item(n)).cloned()
    }

    /// Item `n` to a new state, with Undo back to its own (and to its chat: to do again, it has
    /// none).
    fn set_state(&mut self, n: u32, state: State, said: &str, cx: &mut Context<Self>) {
        let Some(was) = self.item(n, cx) else {
            return;
        };
        // Allocated: an edit or two, once per gesture.
        let mut back = Vec::new();
        if let (State::Todo, Some(by)) = (state, was.holder) {
            back.push(Edit::Hold {
                item: n,
                by,
                from: was.from,
            });
        }
        back.push(Edit::State {
            item: n,
            state: was.state,
        });
        self.change(Edit::State { item: n, state }, said, back, cx);
    }

    /// Item `n`, done and its review stopped, reviewed again (no Undo: Stop stops its reviewer).
    pub(super) fn review_again(&mut self, n: u32, cx: &mut Context<Self>) {
        use alpaa_engine::worklists::said;
        // A paused list reviews nothing yet: the notice says when it will.
        let words = match self.list(cx).is_some_and(|l| l.running) {
            true => said::review_asked(),
            false => said::review_asked_paused(),
        };
        self.change(Edit::Review { item: n }, words, Vec::new(), cx);
    }

    /// Item `n` one place up (`up`) or down, with Undo back to its place.
    fn move_item(&mut self, n: u32, up: bool, cx: &mut Context<Self>) {
        // Allocated: the items' numbers in their rank, once per gesture.
        let order: Vec<u32> = self
            .list(cx)
            .map(|l| l.items.iter().map(|i| i.id).collect())
            .unwrap_or_default();
        let Some(k) = order.iter().position(|i| *i == n) else {
            return;
        };
        let before = match up {
            true if k > 0 => Some(order[k - 1]),
            false if k + 1 < order.len() => order.get(k + 2).copied(),
            _ => return,
        };
        // Back where it was: before the item that followed it.
        let back = vec![Edit::Move {
            item: n,
            before: order.get(k + 1).copied(),
        }];
        self.change(
            Edit::Move { item: n, before },
            alpaa_engine::worklists::said::moved(),
            back,
            cx,
        );
        cx.notify();
    }

    fn toggle_menu(&mut self, kind: MenuKind, window: &mut Window, cx: &mut Context<Self>) {
        if self
            .menu_closed
            .take()
            .is_some_and(|(k, at)| k.trigger() == kind && at.elapsed() < REOPEN_AFTER)
        {
            return;
        }
        if self.menu.as_ref().is_some_and(|m| m.kind.trigger() == kind) {
            self.close_menu(window, cx);
            return;
        }
        let entries = match kind {
            MenuKind::Lists => self.list_entries(cx),
            MenuKind::More => self.more_entries(cx),
            MenuKind::Parallel => self.parallel_entries(cx),
            MenuKind::Profiles(reviewer) => self.profile_entries(reviewer, cx),
        };
        let restore = window.focused(cx);
        self.show_menu(kind, entries, restore, window, cx);
    }

    /// A choice opened from the `More` menu, in its place under the same button; the focus goes
    /// back where it was before the first one opened.
    fn open_choice(&mut self, kind: MenuKind, window: &mut Window, cx: &mut Context<Self>) {
        let restore = self.menu.take().and_then(|m| m.restore);
        let entries = match kind {
            MenuKind::Parallel => self.parallel_entries(cx),
            MenuKind::Profiles(reviewer) => self.profile_entries(reviewer, cx),
            MenuKind::Lists | MenuKind::More => return,
        };
        self.show_menu(kind, entries, restore, window, cx);
    }

    /// Menu `kind` open with `entries`, the focus going back to `restore` once it closes.
    fn show_menu(
        &mut self,
        kind: MenuKind,
        entries: Vec<alpaa_ui::MenuEntry>,
        restore: Option<FocusHandle>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if entries.is_empty() {
            return;
        }
        let menu = cx.new(|cx| Menu::new(entries, window, cx).width(alpaa_ui::size::MENU_WIDTH));
        let dismissed = cx.subscribe_in(
            &menu,
            window,
            |this: &mut Self, _, _: &MenuDismissed, window, cx| this.close_menu(window, cx),
        );
        self.menu = Some(OpenMenu {
            kind,
            menu,
            restore,
            _dismissed: dismissed,
        });
        cx.notify();
    }

    fn close_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(open) = self.menu.take() {
            self.menu_closed = Some((open.kind, Instant::now()));
            if let Some(f) = open.restore {
                window.focus(&f);
            }
            cx.notify();
        }
    }

    /// The menu of this kind, when it is the one open.
    fn menu_of(&self, kind: MenuKind) -> Option<Entity<Menu>> {
        // Shared: the panel draws the menu it keeps.
        self.menu
            .as_ref()
            .filter(|m| m.kind.trigger() == kind)
            .map(|m| m.menu.clone())
    }
}
