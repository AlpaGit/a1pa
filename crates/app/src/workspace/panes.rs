//! The panes side by side (`alpaa_engine::panes`): up to four conversations, each with its own
//! thread and composer. The active one is where the user types, and "the conversation shown" for
//! all the rest (the title bar, the git panel, the palette, the list's mark).
//!
//! - One pane: the conversation as it always was.
//! - Two: side by side; three: two on a row and one alone on the other (at the top or the bottom,
//!   as it was dragged); four: a square. A split is dragged; a double click evens them.
//! - From two panes, each says its conversation in a quiet line at its top, its close button
//!   there on hover and on the keyboard's focus. Too small for them (`size::PANE_MIN_W`,
//!   `PANE_MIN_H`), the panes become quiet tabs at the top, the active one shown: none closes.
//! - A pane becomes the active one when the user presses in it (before the press acts), or when
//!   the focus reaches anything in it (F6, Tab, Alt+1 to 4, a menu of its composer).
//! - A conversation dragged from the list opens beside at a side of the panes' area, or in place
//!   of the pane it is dropped on.

use alpaa_engine::conversations::Out;
use alpaa_engine::panes::Edge;
use gpui::{App, AppContext, Context, Entity, FocusHandle, SharedString, Subscription, Window};

use super::Workspace;
use super::notice::Undoable;
use crate::composer::Composer;
use crate::model::Model;
use crate::strings as s;
use crate::thread::ThreadView;

/// What each pane holds in the window: its thread, its composer, the thread's zone of F6, what
/// holds the whole pane (the focus anywhere in it), and the names its hover groups go by.
pub(super) struct PaneViews {
    pub(super) key: u64,
    pub(super) thread: Entity<ThreadView>,
    pub(super) composer: Entity<Composer>,
    pub(super) zone: FocusHandle,
    pub(super) root: FocusHandle,
    pub(super) group: SharedString,
    pub(super) tab_group: SharedString,
    _subs: Vec<Subscription>,
}

impl PaneViews {
    /// Whether the focus is in this pane: its thread, its composer, a menu of its composer.
    pub(super) fn has_focus(&self, window: &Window, cx: &App) -> bool {
        self.root.contains_focused(window, cx)
    }
}

/// Makes the views of pane `key`, and says what they ask of the window.
pub(super) fn make_pane(
    model: &Entity<Model>,
    key: u64,
    window: &mut Window,
    cx: &mut Context<Workspace>,
) -> PaneViews {
    // Shared: each view holds the one model (a counted handle).
    let thread = cx.new(|cx| ThreadView::new(model.clone(), key, window, cx));
    let composer = cx.new(|cx| Composer::new(model.clone(), key, window, cx));
    let zone = cx.focus_handle();
    let root = cx.focus_handle();
    // Shared: the thread draws its cursor's ring while its zone has the focus.
    thread.update(cx, |t, _| t.set_zone(zone.clone()));
    wire(&thread, &composer, cx);
    // The focus reached the pane (Tab, a click, a menu of its composer): it is the active one.
    let subs = vec![
        cx.on_focus_in(&root, window, move |this: &mut Workspace, window, cx| {
            this.pane_focused(key, window, cx)
        }),
    ];
    PaneViews {
        key,
        thread,
        composer,
        zone,
        root,
        // Allocated: the pane's hover groups' names, once, as the pane opens.
        group: format!("pane-{key}").into(),
        tab_group: format!("pane-tab-{key}").into(),
        _subs: subs,
    }
}

/// What a pane's thread and composer ask of the window: a page, a branch, a notice. What acts on
/// the composer acts on the pane's own.
fn wire(thread: &Entity<ThreadView>, composer: &Entity<Composer>, cx: &mut Context<Workspace>) {
    let weak = cx.entity().downgrade();
    let own = composer.downgrade();
    let own_thread = thread.downgrade();
    thread.update(cx, |t, _| {
        let w = weak.clone();
        t.on_settings = Some(Box::new(move |window, cx| {
            w.update(cx, |this, cx| this.show(super::Page::Settings, window, cx))
                .ok();
        }));
        let w = weak.clone();
        t.on_provider = Some(Box::new(move |id, window, cx| {
            w.update(cx, |this, cx| this.show_provider(id, window, cx))
                .ok();
        }));
        let c = own.clone();
        t.on_pick_model = Some(Box::new(move |window, cx| {
            // Another model: the list at once, in this pane's composer.
            c.update(cx, |c, cx| c.open_model_list(window, cx)).ok();
        }));
        let c = own.clone();
        t.on_edit = Some(Box::new(move |first, text, window, cx| {
            c.update(cx, |c, cx| c.edit(first, text, window, cx)).ok();
        }));
        let w = weak.clone();
        t.on_open = Some(Box::new(move |id, window, cx| {
            w.update(cx, |this, cx| this.select(&id, window, cx)).ok();
        }));
        // Weak workspace handle: a link opens the existing shared browser in this window.
        let w = weak.clone();
        t.on_browser = Some(Box::new(move |url, window, cx| {
            w.update(cx, |this, cx| {
                if !this.browser.read(cx).open {
                    this.toggle_browser(window, cx);
                }
                this.browser
                    .update(cx, |browser, cx| browser.open_address(url, cx));
            })
            .ok();
        }));
        let w = weak.clone();
        t.on_reset = Some(Box::new(move |id, _, cx| {
            // Deferred: the thread is in its own update, and the notice may redraw it.
            let w = w.clone();
            cx.defer(move |cx| {
                w.update(cx, |this, cx| this.ask_reset(id, cx)).ok();
            });
        }));
        let w = weak.clone();
        let c = own.clone();
        t.on_selection = Some(std::rc::Rc::new(move |used, text, window, cx| {
            // A command a reply writes goes to this pane's own field, as an edit does.
            if used == crate::hooks::SelectionUse::Command {
                c.update(cx, |c, cx| c.put_command(&text, window, cx)).ok();
                return;
            }
            w.update(cx, |this, cx| this.use_selection(used, text, window, cx))
                .ok();
        }));
        let w = weak.clone();
        let th = own_thread.clone();
        t.on_regenerate = Some(Box::new(move |at, text, window, cx| {
            // The pane's own conversation: the question's thread.
            let Some(id) = th.upgrade().and_then(|t| t.read(cx).conversation()) else {
                return;
            };
            w.update(cx, |this, cx| {
                this.branch(&id, at, (Out::text(text), Vec::new()), false, window, cx)
            })
            .ok();
        }));
    });
    composer.update(cx, |c, _| {
        let w = weak.clone();
        c.on_settings = Some(Box::new(move |window, cx| {
            w.update(cx, |this, cx| this.show(super::Page::Settings, window, cx))
                .ok();
        }));
        let w = weak.clone();
        c.on_stash = Some(Box::new(move |news, _, cx| {
            w.update(cx, |this, cx| this.stash_news(news, cx)).ok();
        }));
        let w = weak.clone();
        c.on_hidden = Some(Box::new(move |connector, model, _, cx| {
            w.update(cx, |this, cx| {
                let line = crate::strings::model_hidden()
                    .replace("{model}", &crate::connect::model_label(&model));
                this.notify(&line, Some(Undoable::Hide { connector, model }), cx);
            })
            .ok();
        }));
        let w = weak.clone();
        c.on_file_removed = Some(Box::new(move |conversation, at, file, _, cx| {
            w.update(cx, |this, cx| {
                let line = crate::strings::file_removed().replace("{name}", &file.name);
                let undo = Undoable::File {
                    conversation,
                    at,
                    file,
                };
                this.notify(&line, Some(undo), cx);
            })
            .ok();
        }));
        let w = weak.clone();
        c.on_edit_left = Some(Box::new(move |left, cx| {
            // Escape may reach the composer through the workspace, being updated: the
            // notice comes once that is done. A weak handle per notice (counted).
            let w = w.clone();
            cx.defer(move |cx| {
                w.update(cx, |this, cx| {
                    let undo = Undoable::Edit(left);
                    this.notify(crate::strings::edit_left(), Some(undo), cx);
                })
                .ok();
            });
        }));
        let w = weak.clone();
        c.on_slash = Some(Box::new(move |cmd, words, window, cx| {
            // The composer asks while it is being updated: the command runs once it is done.
            let w = w.clone();
            window.defer(cx, move |window, cx| {
                w.update(cx, |this, cx| this.run_slash(cmd, words, window, cx))
                    .ok();
            });
        }));
        let th = own_thread.clone();
        c.on_goto = Some(Box::new(move |id, first, words, cx| {
            // The words typed, marked on the message in this pane's thread once it shows it.
            th.update(cx, |t, cx| t.flash(id, first, words, cx)).ok();
        }));
        let w = weak.clone();
        c.on_branch = Some(Box::new(move |id, first, out, also, window, cx| {
            // The composer asks while it is being updated: the branch, shown and focused,
            // comes once it is done, then one per other model picked.
            let w = w.clone();
            window.defer(cx, move |window, cx| {
                w.update(cx, |this, cx| {
                    this.branch(&id, first, (out, also), true, window, cx)
                })
                .ok();
            });
        }));
    });
}

impl Workspace {
    /// The thread of the pane that shows conversation `id`, else the active pane's (where it is
    /// about to show).
    pub(super) fn thread_for(&self, id: &str, cx: &App) -> Entity<ThreadView> {
        let model = self.model.read(cx);
        let p = self
            .panes
            .iter()
            .find(|p| model.pane_conv(p.key).map(String::as_str) == Some(id));
        // Shared: a counted handle on the view.
        p.map_or_else(|| self.thread.clone(), |p| p.thread.clone())
    }

    /// Whether the panes' keys act now: on the conversations, nothing open over them.
    pub(super) fn panes_keys_act(&self) -> bool {
        self.page == super::Page::Thread
            && self.palette.is_none()
            && self.create_choice.is_none()
            && self.side.is_none()
            && self.fresh.is_none()
            && self.import_pick.is_none()
    }

    /// The views follow the model's panes: those still open keep theirs, a new one gets its own,
    /// those closed go; `thread` and `composer` are the active pane's. A focus left in a pane
    /// closed, or in a pane no longer the active one, goes to the active pane's composer: the
    /// active pane is where one types.
    pub(super) fn follow_panes(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (keys, active) = {
            let m = self.model.read(cx);
            // Allocated: the panes' keys, four at most, once per change of the panes.
            let keys: Vec<u64> = m.panes.slots().iter().map(|s| s.key).collect();
            (keys, m.panes.active_key())
        };
        if keys.len() == self.panes.len()
            && keys.iter().zip(&self.panes).all(|(k, p)| *k == p.key)
            && self.composer_key == active
        {
            return;
        }
        let mut old = std::mem::take(&mut self.panes);
        let lost = old
            .iter()
            .any(|p| p.key != active && p.has_focus(window, cx));
        // The panes closed: what their composers hold goes aside with its conversation, and
        // where their threads were read is kept for wherever it shows next.
        for p in old.iter().filter(|p| !keys.contains(&p.key)) {
            p.composer.update(cx, |c, cx| c.set_aside(cx));
            p.thread.update(cx, |t, cx| t.let_go(cx));
        }
        // Allocated: four panes at most.
        let mut panes = Vec::with_capacity(keys.len());
        for key in keys {
            match old.iter().position(|p| p.key == key) {
                Some(k) => panes.push(old.swap_remove(k)),
                None => panes.push(make_pane(&self.model, key, window, cx)),
            }
        }
        self.panes = panes;
        if let Some(p) = self.panes.iter().find(|p| p.key == active) {
            // Shared: the window's handles on the active pane's views.
            self.thread = p.thread.clone();
            self.composer = p.composer.clone();
            // Another conversation is the one shown: the side question beside the one left
            // closes (kept in the engine).
            if self.composer_key != active {
                self.close_side(cx);
                self.close_fresh(cx);
            }
            self.composer_key = active;
        }
        if lost {
            self.composer.read(cx).focus(window, cx);
        }
        self.follow_tabs(cx);
        cx.notify();
    }

    /// Whether the panes show as tabs now (too small side by side): the model counts only the
    /// active one as looked at then. Called wherever the panes or the room they have change.
    pub(super) fn follow_tabs(&mut self, cx: &mut Context<Self>) {
        let tabs = self.panes.len() > 1 && self.panes_cramped(cx);
        if self.tabs != tabs {
            self.tabs = tabs;
            self.model.update(cx, |m, _| m.set_tabs(tabs));
        }
    }

    /// The focus reached pane `key` (a click, Tab): it is the active one.
    pub(super) fn pane_focused(&mut self, key: u64, window: &mut Window, cx: &mut Context<Self>) {
        if key == self.composer_key {
            return;
        }
        self.model.update(cx, |m, cx| m.activate_key(key, cx));
        self.follow_panes(window, cx);
    }

    /// A press in pane `key`, before it acts there: the pane is the active one, and the focus,
    /// if it was elsewhere, goes to its composer (a press on what takes the focus takes it
    /// after).
    pub(super) fn pane_pressed(&mut self, key: u64, window: &mut Window, cx: &mut Context<Self>) {
        // A press that makes this pane the active one remembers the one before: a press on this
        // pane's close button gives it back (`close_pane_key`).
        self.pressed_from = (key != self.composer_key).then_some(self.composer_key);
        if key == self.composer_key {
            return;
        }
        self.pane_focused(key, window, cx);
        let focused = self
            .panes
            .iter()
            .find(|p| p.key == key)
            .is_some_and(|p| p.has_focus(window, cx));
        if !focused {
            self.composer.read(cx).focus(window, cx);
        }
    }

    /// Alt+1 to 4 (Ctrl on macOS): pane `k`, from the conversations or another page, never from
    /// under what is open over them (the palette, a dialog).
    pub(super) fn pane_key(&mut self, k: usize, window: &mut Window, cx: &mut Context<Self>) {
        if self.palette.is_none()
            && self.create_choice.is_none()
            && self.side.is_none()
            && self.fresh.is_none()
            && self.import_pick.is_none()
        {
            self.focus_pane(k, window, cx);
        }
    }

    /// Alt+1 to 4 (Ctrl on macOS), a tab: pane `k` is where the user types.
    pub(super) fn focus_pane(&mut self, k: usize, window: &mut Window, cx: &mut Context<Self>) {
        if k >= self.panes.len() {
            return;
        }
        self.show_thread_page(window, cx);
        self.model.update(cx, |m, cx| m.activate_pane(k, cx));
        self.follow_panes(window, cx);
        self.composer.read(cx).focus(window, cx);
    }

    /// Back to the conversations from another page, nothing else touched.
    fn show_thread_page(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.page != super::Page::Thread {
            self.show(super::Page::Thread, window, cx);
        }
    }

    /// Conversation `id` opened beside those shown (dragged to `edge`): its pane is where the user
    /// types next. Already open: its pane is. A fifth takes the active pane's place.
    pub(super) fn open_beside(
        &mut self,
        id: &str,
        edge: Option<Edge>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.keep_rename(cx);
        // The side question was beside the conversation shown: it closes (kept in the engine).
        self.close_side(cx);
        self.close_fresh(cx);
        self.close_import();
        let from = self.model.read(cx).current.clone();
        self.history.visit(from.as_deref(), id);
        self.model.update(cx, |m, cx| m.open_beside(id, edge, cx));
        self.page = super::Page::Thread;
        self.follow_panes(window, cx);
        self.follow_pairing(cx);
        self.follow_looking(cx);
        self.composer.read(cx).focus(window, cx);
        cx.notify();
    }

    /// Conversation `id` dropped on pane `k`: shown there.
    pub(super) fn put_in_pane(
        &mut self,
        k: usize,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.keep_rename(cx);
        self.close_side(cx);
        self.close_fresh(cx);
        let from = self.model.read(cx).current.clone();
        self.history.visit(from.as_deref(), id);
        self.model.update(cx, |m, cx| m.put_in_pane(k, id, cx));
        self.follow_panes(window, cx);
        self.follow_looking(cx);
        self.composer.read(cx).focus(window, cx);
        cx.notify();
    }

    /// Pane `key` closes (its button, its tab): by its key, which stays while its place may move.
    pub(super) fn close_pane_key(&mut self, key: u64, window: &mut Window, cx: &mut Context<Self>) {
        // Pressed to close a pane that was not the active one: the one the user was in stays so.
        let back = self.pressed_from.take();
        if let Some(k) = self.model.read(cx).panes.index_of(key) {
            self.close_pane(k, window, cx);
        }
        if let Some(k) = back.and_then(|b| self.model.read(cx).panes.index_of(b)) {
            self.focus_pane(k, window, cx);
        }
    }

    /// Pane `k` closes (Ctrl+W, its button): never the last one; Undo brings it back.
    pub(super) fn close_pane(&mut self, k: usize, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(closed) = self.shut_pane(k, window, cx) {
            // Copied: the notice's Undo and Cmd/Ctrl+Shift+T each bring it back (a few ids).
            self.pane_closed(closed.clone());
            self.notify(s::pane_closed(), Some(Undoable::Pane(closed)), cx);
        }
    }

    /// Pane `k` closes, never the last one, and the views follow: what brings it back, for the
    /// caller to offer (a toggle that opens it again offers nothing).
    pub(super) fn shut_pane(
        &mut self,
        k: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<alpaa_engine::panes::Closed> {
        let was_active = k == self.model.read(cx).panes.active();
        let closed = self.model.update(cx, |m, cx| m.close_pane(k, cx))?;
        // The side question beside its conversation goes with it.
        if was_active {
            self.close_side(cx);
            self.close_fresh(cx);
        }
        self.follow_panes(window, cx);
        self.follow_looking(cx);
        self.composer.read(cx).focus(window, cx);
        Some(closed)
    }
}
