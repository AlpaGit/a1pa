//! A project's menu and what it does (AGENTS.md §3: keyboard first): a right click on its row
//! opens it where the pointer is, Shift+F10 and the Menu key on the list's cursor under the row.
//! It holds a new conversation in the project (Cmd/Ctrl+N on the list's cursor too), pinning it
//! among the projects (unpinned, the notice can pin it again), renaming it in place (F2 too; a
//! name emptied gives back its folder's), tying it to an account (its new conversations take
//! it, the automatic switch prefers it; docs/CONNECTORS.md §4) or untying it, and opening its
//! folder.

use std::path::PathBuf;

use alpaa_engine::projects::ProjectState;
use alpaa_ui::{
    IconName, MenuEntry, MenuItem, PointerMenu, TextArea, TextAreaEvent, TextSize, size,
};
use gpui::{AppContext, Context, Pixels, Point, Window};

use super::Workspace;
use super::notice::Undoable;
use super::row_menu::RowMenu;
use super::sidebar::SideRow;
use crate::strings as s;

/// The cursor's key of project `key`'s row (`SideRow::stop`).
pub(super) fn project_stop(key: &std::path::Path) -> String {
    format!("project:{}", key.display())
}

impl Workspace {
    /// Sets what is said of project `key`: shown at once, even under the pointer that holds the
    /// list (a gesture asked for it), then the engine's word on it, the same, follows.
    pub(super) fn set_project_state(
        &mut self,
        key: PathBuf,
        state: ProjectState,
        cx: &mut Context<Self>,
    ) {
        let engine = std::sync::Arc::clone(&self.model.read(cx).engine);
        self.model.update(cx, |m, _| {
            // Copied: the model's copy and the engine's each keep theirs (a few bytes).
            match state == ProjectState::default() {
                true => m.projects.states.remove(&key),
                false => m.projects.states.insert(key.clone(), state.clone()),
            };
        });
        engine.set_project(&key, state);
        self.relist_now(cx);
    }

    /// Pins project `key` among the projects (now), or unpins it, with Undo.
    pub(super) fn toggle_project_pin(&mut self, key: PathBuf, cx: &mut Context<Self>) {
        let was = self.model.read(cx).projects.state(&key);
        let pinned = match was.pinned {
            Some(_) => None,
            None => Some(chrono::Utc::now().timestamp_millis()),
        };
        let state = ProjectState {
            pinned,
            // Copied: the notice keeps the state before.
            ..was.clone()
        };
        if pinned.is_none() {
            // Copied: the notice keeps the project it pins again.
            let undo = Undoable::Project {
                key: key.clone(),
                state: was,
            };
            self.notify(s::project_unpinned(), Some(undo), cx);
        }
        self.set_project_state(key, state, cx);
    }

    /// Ties project `key` to a connector or unties it, as `state` says, and says so in a line.
    pub(super) fn tie_project(
        &mut self,
        key: PathBuf,
        state: ProjectState,
        cx: &mut Context<Self>,
    ) {
        let (said, name) = {
            let m = self.model.read(cx);
            let was = m.projects.state(&key);
            let id = state.account.as_ref().or(was.account.as_ref());
            // Copied once: the settings, read for the connector's name.
            let cfg = m.engine.config();
            // Owned: the line names the connector after the borrow of the settings (by its id
            // where it is no longer set up).
            let name = id.map_or_else(String::new, |id| {
                cfg.connector(id)
                    .map_or_else(|| id.clone(), |c| c.name.clone())
            });
            let said = match state.account {
                Some(_) => s::project_tied(),
                None => s::project_untied(),
            };
            (said.replace("{project}", &m.projects.name(&key)), name)
        };
        self.notify(&said.replace("{name}", &name), None, cx);
        self.set_project_state(key, state, cx);
    }

    /// The connector project `key`'s menu offers to tie it to, its name, and whether it is the
    /// one tied (to untie it): else the one its latest conversation runs on, if the switch
    /// weighs such a one.
    fn project_account(
        &self,
        key: &std::path::Path,
        cx: &Context<Self>,
    ) -> Option<(String, String, bool)> {
        let m = self.model.read(cx);
        // Copied once: the settings, read for the connector.
        let cfg = m.engine.config();
        // Owned: the menu's item keeps the connector and its name (its id where it is gone).
        let named = |id: String, tied: bool| {
            let name = cfg
                .connector(&id)
                .map_or_else(|| id.clone(), |c| c.name.clone());
            (id, name, tied)
        };
        if let Some(id) = m.projects.state(key).account {
            return Some(named(id, true));
        }
        let latest = m
            .list
            .iter()
            .filter(|c| c.trashed.is_none())
            .filter(|c| c.folders.first().is_some_and(|f| m.projects.of(f) == key))
            .max_by_key(|c| c.updated)?;
        let id = latest.pick.as_ref()?.connector.as_str();
        let weighed = alpaa_engine::switch_list(&cfg).contains(&id);
        weighed.then(|| named(id.to_string(), false))
    }

    /// Opens the menu of project `key`'s row: at `at` (a right click there), else under the row.
    pub(super) fn open_project_menu(
        &mut self,
        key: PathBuf,
        at: Option<Point<Pixels>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // A menu opens: a row's card goes.
        self.side_card = None;
        if let Some(open) = self.row_menu.take() {
            open.menu.close(window, cx);
        }
        let pinned = self.model.read(cx).projects.state(&key).pinned.is_some();
        let tie = self.project_account(&key, cx);
        let weak = cx.entity().downgrade();
        // Each item's handler owns the project it acts on and a handle back to the workspace
        // (a short path and a weak handle each, once per opening).
        let (k0, k1, k2, k3) = (key.clone(), key.clone(), key.clone(), key.clone());
        let (w0, w1, w2) = (weak.clone(), weak.clone(), weak);
        let pending_req = self
            .model
            .read(cx)
            .requests
            .get(&key)
            .map_or(0, alpaa_engine::requests::ProjectRequests::pending_count);
        let req_label = if pending_req > 0 {
            format!("{} ({pending_req})", s::requests_title())
        } else {
            s::requests_title().to_string()
        };
        let (k_req, w_req) = (key.clone(), cx.entity().downgrade());
        // The menu owns its items. Short labels: the row says which project, and the keys need
        // their room.
        let mut entries: Vec<MenuEntry> = vec![
            MenuItem::new(s::new_conversation())
                .icon(IconName::Plus)
                .shortcut("secondary-n")
                .on_select(move |window, cx| {
                    w0.update(cx, |this, cx| this.new_in_project(k0.clone(), window, cx))
                        .ok();
                })
                .into(),
            MenuItem::new(req_label)
                .icon(IconName::Mail)
                .on_select(move |window, cx| {
                    let key = k_req.clone();
                    w_req
                        .update(cx, |_, cx| {
                            cx.defer_in(window, move |this, window, cx| {
                                this.show_requests(key, window, cx)
                            })
                        })
                        .ok();
                })
                .into(),
            MenuItem::new(if pinned { s::unpin() } else { s::pin() })
                .icon(if pinned {
                    IconName::PinOff
                } else {
                    IconName::Pin
                })
                .shortcut("secondary-shift-p")
                .on_select(move |_, cx| {
                    w1.update(cx, |this, cx| this.toggle_project_pin(k1.clone(), cx))
                        .ok();
                })
                .into(),
            MenuItem::new(s::rename())
                .icon(IconName::Pencil)
                .shortcut("f2")
                .on_select(move |window, cx| {
                    let key = k2.clone();
                    // The field takes the focus once this menu, which gives it back, is gone.
                    w2.update(cx, |_, cx| {
                        cx.defer_in(window, move |this, window, cx| {
                            this.start_project_rename(key, window, cx)
                        })
                    })
                    .ok();
                })
                .into(),
            MenuItem::new(s::project_open_folder())
                .icon(IconName::FolderOpen)
                .on_select(move |_, cx| cx.open_with_system(&k3))
                .into(),
        ];
        // Its icon: one picked by the user, or the pick taken away (with Undo).
        let picked = self.model.read(cx).projects.state(&key).icon.is_some();
        // Owned by the items' handlers: the project and a handle back to the workspace.
        let (k5, w5) = (key.clone(), cx.entity().downgrade());
        entries.push(
            MenuItem::new(s::pick_icon())
                .icon(IconName::FolderOpen)
                .on_select(move |_, cx| {
                    // Copied: the item may be chosen again (a short path).
                    w5.update(cx, |this, cx| this.pick_project_icon(k5.clone(), cx))
                        .ok();
                })
                .into(),
        );
        if picked {
            let (k6, w6) = (key.clone(), cx.entity().downgrade());
            entries.push(
                MenuItem::new(s::drop_icon())
                    .icon(IconName::X)
                    .on_select(move |_, cx| {
                        // Copied: as above.
                        w6.update(cx, |this, cx| this.drop_project_icon(k6.clone(), cx))
                            .ok();
                    })
                    .into(),
            );
        }
        // Its folder in each editor installed, the one it last used first; the choice is kept.
        for editor in self.model.read(cx).editors_for(Some(&key), true) {
            // Owned by the item's handler: the project and a handle back to the model.
            let (k, model) = (key.clone(), self.model.downgrade());
            entries.push(
                MenuItem::new(s::open_in().replace("{name}", editor.name))
                    .icon(IconName::ExternalLink)
                    .on_select(move |_, cx| {
                        model
                            .update(cx, |m, cx| {
                                // Cloned: the folder opened and the project that keeps the choice.
                                m.open_in_editor(editor, k.clone(), None, Some(k.clone()), cx)
                            })
                            .ok();
                    })
                    .into(),
            );
        }
        if let Some((id, name, tied)) = tie {
            let label = match tied {
                true => s::project_untie_here(),
                false => s::project_tie_here(),
            };
            let state = ProjectState {
                account: (!tied).then_some(id),
                // Copied: the rest of what is said of the project, as it is.
                ..self.model.read(cx).projects.state(&key)
            };
            // Owned by the item's handler: the project and a handle back to the workspace.
            let (k4, w4) = (key.clone(), cx.entity().downgrade());
            entries.insert(
                3,
                MenuItem::new(label.replace("{name}", &name))
                    .icon(IconName::Link)
                    .on_select(move |_, cx| {
                        // Cloned: each choice hands its own copy (a few words).
                        let state = state.clone();
                        w4.update(cx, |this, cx| this.tie_project(k4.clone(), state, cx))
                            .ok();
                    })
                    .into(),
            );
        }
        let menu = PointerMenu::open(
            entries,
            at,
            window,
            cx,
            |this: &mut Workspace, window, cx| this.close_row_menu(window, cx),
        )
        // Wider than most menus: a new conversation with its keys, a connector's name.
        .width(size::PICKER_WIDTH, cx);
        self.row_menu = Some(RowMenu {
            root: project_stop(&key),
            menu,
        });
        cx.notify();
    }

    /// The project the list's cursor is on, or the one the conversation under it is in.
    pub(super) fn cursor_project(&self, cx: &gpui::App) -> Option<PathBuf> {
        let at = self.side_cursor_root(cx)?;
        let ix = self
            .side_rows
            .iter()
            .position(|r| r.stop().as_ref() == Some(&at))?;
        // The row itself, or the nearest above it that heads something: its project, if any.
        self.side_rows[..=ix]
            .iter()
            .rev()
            .find(|r| matches!(r, SideRow::Project { .. } | SideRow::Section { .. }))
            .and_then(|r| match r {
                // Copied: the row is the list's.
                SideRow::Project { key, .. } => Some(key.clone()),
                _ => None,
            })
            .filter(|_| {
                matches!(
                    self.side_rows[ix],
                    SideRow::Project { .. } | SideRow::Conversation(_)
                )
            })
    }

    /// The project whose own row the list's cursor is on.
    pub(super) fn cursor_project_row(&self, cx: &gpui::App) -> Option<PathBuf> {
        let at = self.side_cursor_root(cx)?;
        self.side_rows.iter().find_map(|r| match r {
            // Copied: the row is the list's.
            SideRow::Project { key, .. } if r.stop().as_ref() == Some(&at) => Some(key.clone()),
            _ => None,
        })
    }

    /// Cmd/Ctrl+N on the list: a new conversation in the cursor's project, else as anywhere.
    pub(super) fn side_new(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.cursor_project(cx) {
            Some(key) => self.new_in_project(key, window, cx),
            None => self.new_conversation(window, cx),
        }
    }

    /// F2 on a project's row, or its menu: its name becomes a field, in place.
    pub(super) fn start_project_rename(
        &mut self,
        key: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let name = self.model.read(cx).projects.name(&key);
        let field = cx.new(|cx| {
            TextArea::new(window, cx)
                .placeholder_fn(s::project_name_placeholder)
                .max_lines(1)
                .submit_on_enter(true)
                .text_size(TextSize::Md)
        });
        field.update(cx, |f, cx| {
            // A name never given starts as its folder's, ready to be typed over.
            f.set_text(name, cx);
            f.select_text(cx);
        });
        field.read(cx).focus(window);
        let subs = vec![cx.subscribe_in(
            &field,
            window,
            |this: &mut Workspace, _, ev: &TextAreaEvent, window, cx| match ev {
                TextAreaEvent::Submit => this.end_project_rename(true, Some(window), cx),
                TextAreaEvent::Cancel => this.end_project_rename(false, Some(window), cx),
                // The focus went where the user put it: the name is kept, the focus stays there.
                TextAreaEvent::Blurred => this.end_project_rename(true, None, cx),
                _ => {}
            },
        )];
        self.project_rename = Some((key, field, subs));
        cx.notify();
    }

    /// The name typed is kept (`keep`; empty: its folder's again), or dropped; Enter and Escape
    /// give the focus back to the list (`window`), on the project.
    fn end_project_rename(
        &mut self,
        keep: bool,
        window: Option<&mut Window>,
        cx: &mut Context<Self>,
    ) {
        let Some((key, field, _)) = self.project_rename.take() else {
            return;
        };
        if keep {
            let typed = field.read(cx).text().trim().to_string();
            let folder = key.file_name().map(|n| n.to_string_lossy());
            // The folder's own name, typed back: no name of its own.
            let name =
                (!typed.is_empty() && folder.as_deref() != Some(typed.as_str())).then_some(typed);
            let mut state = self.model.read(cx).projects.state(&key);
            if state.name != name {
                state.name = name;
                // Copied: the cursor keeps the key below.
                self.set_project_state(key.clone(), state, cx);
            }
        }
        if let Some(window) = window {
            self.side_cursor = Some(project_stop(&key));
            window.focus(&self.side_focus);
        }
        cx.notify();
    }
}
