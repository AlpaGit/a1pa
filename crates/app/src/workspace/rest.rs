//! A conversation put out of the way from the list: snoozed until a time (it keeps working, and
//! comes back early when it waits for the user), or settled (its work is done). Each says so in
//! the notice, with Undo; writing in it brings it back (`alpaa_engine::pins`).

use alpaa_engine::sections::said::snooze_label;
use alpaa_engine::sections::{Snooze, snooze_until};
use alpaa_ui::{IconName, MenuEntry, MenuItem, PointerMenu};
use gpui::{Context, Pixels, Point, Window};

use super::Workspace;
use super::notice::Undoable;
use super::row_menu::RowMenu;
use crate::strings as s;

impl Workspace {
    /// Snoozes conversation `id` until `until` (None: wakes it), with Undo.
    pub(super) fn snooze(&mut self, id: String, until: Option<i64>, cx: &mut Context<Self>) {
        self.rest(id, Some(until), None, cx);
    }

    /// Settles conversation `id`, or brings it back, with Undo.
    pub(super) fn settle(&mut self, id: String, settled: bool, cx: &mut Context<Self>) {
        self.rest(id, None, Some(settled), cx);
    }

    pub(super) fn rest(
        &mut self,
        id: String,
        snoozed: Option<Option<i64>>,
        settled: Option<bool>,
        cx: &mut Context<Self>,
    ) {
        let model = self.model.read(cx);
        let Some(meta) = model.list.iter().find(|m| m.id == id) else {
            return;
        };
        let was = Undoable::Rest {
            // Copied: the notice keeps the conversation it puts back.
            id: id.clone(),
            snoozed: meta.snoozed,
            settled: meta.settled,
        };
        // Shared: the engine's handle, for the calls below.
        let engine = std::sync::Arc::clone(&model.engine);
        let line = match (snoozed, settled) {
            (Some(Some(_)), _) => s::snoozed_line(),
            (Some(None), _) => s::woken_line(),
            (_, Some(true)) => s::settled_line(),
            _ => s::unsettled_line(),
        };
        if let Some(until) = snoozed {
            engine.set_snoozed(&id, until);
        }
        if let Some(settled) = settled {
            engine.set_settled(&id, settled);
        }
        self.notify(line, Some(was), cx);
    }

    /// The presets of a snooze, in a menu where the row's was (at `at`, else under the row).
    pub(super) fn open_snooze_menu(
        &mut self,
        root: String,
        id: String,
        at: Option<Point<Pixels>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // The row's menu goes first, the focus back where it was: this one gives it back there.
        if let Some(open) = self.row_menu.take() {
            open.menu.close(window, cx);
        }
        let weak = cx.entity().downgrade();
        let now = chrono::Local::now();
        // The menu owns its items, each the id it snoozes and a handle back (a few per opening).
        let entries: Vec<MenuEntry> = Snooze::ALL
            .into_iter()
            .map(|preset| {
                let (w, id) = (weak.clone(), id.clone());
                let until = snooze_until(preset, &now);
                MenuItem::new(snooze_label(preset))
                    .icon(IconName::Bell)
                    .on_select(move |_, cx| {
                        w.update(cx, |this, cx| this.snooze(id.clone(), Some(until), cx))
                            .ok();
                    })
                    .into()
            })
            .collect();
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
}
