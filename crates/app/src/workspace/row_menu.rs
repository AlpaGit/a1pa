//! A conversation's menu (AGENTS.md §3: keyboard first): a right click on its row opens it where
//! the pointer is, Shift+F10 and the Menu key on the list's cursor under the row; it holds what
//! the row's buttons do, with their keys.

use alpaa_ui::{IconName, MenuEntry, MenuItem, PointerMenu};
use gpui::{Context, Pixels, Point, Window};

use super::Workspace;
use super::sidebar::SideRow;
use crate::strings as s;

/// The menu open on a row: the family it is for, and the menu.
pub(super) struct RowMenu {
    pub root: String,
    pub menu: PointerMenu,
}

impl Workspace {
    /// Opens the menu of the row of family `root`: at `at` (a right click there), else under the
    /// row.
    pub(super) fn open_row_menu(
        &mut self,
        root: String,
        at: Option<Point<Pixels>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // A menu opens: a row's card goes.
        self.side_card = None;
        if let Some(open) = self.row_menu.take() {
            open.menu.close(window, cx);
        }
        let model = self.model.read(cx);
        let now = chrono::Utc::now().timestamp_millis();
        let days = model.engine.config().put_away_days();
        // Where it shows says what its menu offers: wake one snoozed, bring back one settled (by
        // hand, or for its inactivity).
        let risen = super::side_rows::risen(model);
        let Some((id, snoozed, settled, marked)) = self.side_rows.iter().find_map(|r| match r {
            SideRow::Conversation(f) if f.root == root => {
                let f_ref = f.borrowed();
                let placed = super::side_rows::place_of(&f_ref, model, &risen);
                let target = model.family_member(f);
                Some((
                    // Copied: the menu's handlers own the id they act on.
                    target.clone(),
                    alpaa_engine::sections::snoozed(&placed, now),
                    alpaa_engine::sections::settled(&placed, days, now),
                    // Matches the active branch the row displays and opens.
                    model.seen.of(target).is_some(),
                ))
            }
            _ => None,
        }) else {
            return;
        };
        let weak = cx.entity().downgrade();
        // Each item's handler owns the id it acts on and a handle back to the workspace (a few
        // short strings and weak handles, once per opening).
        let (rename_id, trash_id, snooze_id, settle_id, beside_id) =
            (id.clone(), id.clone(), id.clone(), id.clone(), id);
        let (w0, w1, w2, w3, w4, w5) = (
            weak.clone(),
            weak.clone(),
            weak.clone(),
            weak.clone(),
            weak.clone(),
            weak,
        );
        let snooze_root = root.clone();
        // Marked unread: offered while its row shows no mark already.
        // Copied: the item's handler owns the id it marks.
        let unread_id = (!marked).then(|| rename_id.clone());
        let w6 = cx.entity().downgrade();
        let pinned = self.pinned_at(&root, cx).is_some();
        let pin_root = root.clone();
        // The menu owns its items.
        let entries: Vec<MenuEntry> = vec![
            // Beside the conversations shown (the panes side by side).
            MenuItem::new(s::open_beside())
                .icon(IconName::Columns)
                .shortcut("secondary-enter")
                .on_select(move |window, cx| {
                    w5.update(cx, |this, cx| {
                        this.open_beside(&beside_id, None, window, cx)
                    })
                    .ok();
                })
                .into(),
            // Short labels: the row says which conversation, and the keys need their room.
            MenuItem::new(if pinned { s::unpin() } else { s::pin() })
                .icon(if pinned {
                    IconName::PinOff
                } else {
                    IconName::Pin
                })
                .shortcut("secondary-shift-p")
                .on_select(move |_, cx| {
                    w0.update(cx, |this, cx| this.toggle_pin(pin_root.clone(), cx))
                        .ok();
                })
                .into(),
            MenuItem::new(if snoozed { s::wake() } else { s::snooze() })
                .icon(IconName::Bell)
                .on_select(move |window, cx| {
                    w3.update(cx, |this, cx| {
                        if snoozed {
                            this.snooze(snooze_id.clone(), None, cx);
                        } else {
                            // Its presets in a menu of their own, where this one was, once this
                            // one is closed (it runs this item: it cannot be read until then).
                            let (root, id) = (snooze_root.clone(), snooze_id.clone());
                            cx.defer_in(window, move |this, window, cx| {
                                this.open_snooze_menu(root, id, at, window, cx)
                            });
                        }
                    })
                    .ok();
                })
                .into(),
            MenuItem::new(if settled { s::unsettle() } else { s::settle() })
                .icon(IconName::Archive)
                .on_select(move |_, cx| {
                    w4.update(cx, |this, cx| this.settle(settle_id.clone(), !settled, cx))
                        .ok();
                })
                .into(),
        ];
        let mut entries = entries;
        if let Some(unread_id) = unread_id {
            entries.push(
                MenuItem::new(alpaa_engine::sections::said::mark_unread())
                    .icon(IconName::Mail)
                    .on_select(move |_, cx| {
                        w6.update(cx, |this, cx| {
                            this.model.update(cx, |m, cx| m.mark_unread(&unread_id, cx))
                        })
                        .ok();
                    })
                    .into(),
            );
        }
        // Orchestrator assignment when the conversation belongs to a project.
        let orch_info = {
            let m = self.model.read(cx);
            m.meta(&rename_id)
                .and_then(|meta| meta.folders.first())
                .map(|folder| {
                    let key = m.projects.of(folder);
                    m.projects.state(key).orchestrator.as_deref() == Some(rename_id.as_str())
                })
        };
        if let Some(is_orch) = orch_info {
            let (orch_id, w_orch) = (rename_id.clone(), cx.entity().downgrade());
            entries.push(
                MenuItem::new(if is_orch {
                    s::requests_unset_orchestrator()
                } else {
                    s::requests_set_orchestrator()
                })
                .icon(IconName::Users)
                .on_select(move |_, cx| {
                    w_orch
                        .update(cx, |this, cx| this.toggle_orchestrator(orch_id.clone(), cx))
                        .ok();
                })
                .into(),
            );
        }
        // Copied: the item's handler owns the id it starts fresh from, and its own handle.
        let (fresh_id, w7) = (rename_id.clone(), cx.entity().downgrade());
        // A fresh start from a conversation that holds something (as far as this window knows)
        // and is no room.
        let model = self.model.read(cx);
        let count = model.threads.get(&fresh_id).and_then(|t| t.count);
        let fresh = model
            .meta(&fresh_id)
            .is_some_and(|m| alpaa_engine::fresh::offered(m, count));
        if fresh {
            entries.push(
                MenuItem::new(alpaa_engine::fresh::said::fresh_action())
                    .icon(IconName::MessageSquarePlus)
                    .on_select(move |window, cx| {
                        w7.update(cx, |_, cx| {
                            // Once the menu is closed (it runs this item): the conversation shown,
                            // then its brief's dialog, which takes the focus.
                            let id = fresh_id.clone();
                            cx.defer_in(window, move |this, window, cx| {
                                this.select(&id, window, cx);
                                this.open_fresh(window, cx);
                            });
                        })
                        .ok();
                    })
                    .into(),
            );
        }
        // Copied: the item's handler owns the id it forks.
        let fork_id = rename_id.clone();
        let fork = self
            .model
            .read(cx)
            .meta(&fork_id)
            .is_some_and(|m| alpaa_engine::fork::offered(m, count));
        if fork {
            // Shared: the item's handler holds the model's handle.
            let model = self.model.clone();
            entries.push(
                MenuItem::new(alpaa_engine::fork::said::fork_action())
                    .icon(IconName::GitBranch)
                    .on_select(move |_, cx| {
                        model.update(cx, |m, cx| m.fork(&fork_id, None, cx));
                    })
                    .into(),
            );
        }
        // Copied: the item's handler owns the id it exports, and its own handle.
        let (export_id, w8) = (rename_id.clone(), cx.entity().downgrade());
        entries.push(
            MenuItem::new(alpaa_engine::export::said::export_action())
                .icon(IconName::Download)
                .on_select(move |window, cx| {
                    w8.update(cx, |_, cx| {
                        // Once the menu is closed: the conversation shown, then its dialog,
                        // which takes the focus.
                        let id = export_id.clone();
                        cx.defer_in(window, move |this, window, cx| {
                            this.select(&id, window, cx);
                            // Opened for this conversation, whatever was open (never toggled shut).
                            this.close_export();
                            this.open_export(window, cx);
                        });
                    })
                    .ok();
                })
                .into(),
        );
        entries.extend([
            MenuItem::new(s::rename())
                .icon(IconName::Pencil)
                .shortcut("f2")
                .on_select(move |window, cx| {
                    w1.update(cx, |this, cx| {
                        this.side_rename(rename_id.clone(), window, cx)
                    })
                    .ok();
                })
                .into(),
            MenuItem::new(s::delete())
                .icon(IconName::Trash)
                .shortcut("delete")
                .on_select(move |_, cx| {
                    w2.update(cx, |this, cx| this.trash_conversation(trash_id.clone(), cx))
                        .ok();
                })
                .into(),
        ]);
        let menu = PointerMenu::open(
            entries,
            at,
            window,
            cx,
            |this: &mut Workspace, window, cx| this.close_row_menu(window, cx),
        );
        self.row_menu = Some(RowMenu { root, menu });
        cx.notify();
    }

    /// The menu closes; the focus goes back where it was, unless what ran took it elsewhere (a
    /// rename's field).
    pub(super) fn close_row_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(open) = self.row_menu.take() {
            open.menu.close(window, cx);
        }
        cx.notify();
    }

    /// Shift+F10 or the Menu key on the list: the cursor's row menu, a conversation's or a
    /// project's.
    pub(super) fn cursor_row_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(at) = self.side_cursor_root(cx) else {
            return;
        };
        if let Some(key) = self.cursor_project_row(cx) {
            self.side_cursor = Some(at);
            self.open_project_menu(key, None, window, cx);
        } else if super::side_section::is_root(&at) {
            self.side_cursor = Some(at.clone());
            self.open_row_menu(at, None, window, cx);
        }
    }
}
