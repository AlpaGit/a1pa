//! The folder the conversation works in, just above the field: a quiet chip (its icon, the first
//! folder's name, "+1" for the others, "No folder" without), and its menu: the conversation's
//! folders (one picked comes first), the recent ones of the other conversations, the system's
//! picker to choose or add one, and untying one (offered back). The same path as the git
//! panel's folder menu and "Work in a folder" (`Model::pick_folders`). Too narrow a window has
//! no room for the chip: the "+" menu says the folder then.

use std::path::PathBuf;
use std::time::Instant;

use alpaa_engine::plus::folders::{chip, name};
use alpaa_engine::plus::{folder_add, folder_choose, folder_recent, folder_remove, folder_title};
use alpaa_ui::{Button, IconName, MenuEntry, MenuItem, size, space};
use gpui::{AnyElement, App, Context, IntoElement, ParentElement, Styled, Window, div};

use super::{Composer, REOPEN_AFTER, open_menu};
use crate::model::FolderPick;

/// The keys that open the folder's menu ("D" for directory), as the keymap binds them.
pub const FOLDER_KEYS: &str = "secondary-shift-d";

/// Whether the window is wide enough for the chip over the field.
pub(super) fn chip_shown(window: &Window) -> bool {
    window.viewport_size().width >= size::NARROW_WINDOW
}

impl Composer {
    /// The folders of its conversation, borrowed for the chip (drawn at each frame).
    fn chip_folders<'a>(&self, cx: &'a App) -> &'a [std::path::PathBuf] {
        let model = self.model.read(cx);
        self.draft_of
            .as_deref()
            .map_or(&[], |id| model.folders_of(id))
    }

    /// The chip's words in one line: the folder's name, and "+1" for the others.
    pub(super) fn folder_words(&self, cx: &App) -> String {
        let (first, more) = chip(self.chip_folders(cx));
        match more {
            // Allocated: one short line, where it is drawn.
            Some(more) => format!("{first} {more}"),
            None => first,
        }
    }

    /// The chip over the field, when the window has room for it.
    pub(crate) fn render_folder_chip(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if !chip_shown(window) {
            return None;
        }
        let (first, more) = chip(self.chip_folders(cx));
        let open = self.adds.folder.is_some();
        let button = Button::new("folder-chip", first)
            .ghost()
            .small()
            .icon(IconName::FolderOpen)
            .detail(more)
            .menu(open)
            .on_click(cx.listener(|this, _, window, cx| this.toggle_folder_menu(window, cx)));
        // Open, the menu says it all: the tooltip would cover it.
        let button = match open {
            true => button,
            false => button.tooltip(folder_title()).shortcut(FOLDER_KEYS),
        };
        // Its menu floats above it, over the thread, never over the field (not one made for
        // another conversation). Shared, not copied: the menu entity's handle.
        let menu = self
            .adds
            .folder
            .as_ref()
            .filter(|o| o.conv.as_deref() == self.draft_of.as_deref())
            .map(|o| super::above(o.menu.clone(), gpui::px(0.)));
        Some(
            div()
                .w_full()
                .max_w(size::READING_WIDTH)
                .flex()
                .relative()
                // The icon over the field's text: the card's padding less the button's own.
                .px(space::S1)
                .pb(space::S1)
                .children(menu)
                .child(button)
                .into_any_element(),
        )
    }

    /// The chip, its keys, and "Work in a folder": the menu opens, or closes.
    pub fn toggle_folder_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self
            .adds
            .folder_closed
            .take()
            .is_some_and(|t| t.elapsed() < REOPEN_AFTER)
        {
            return;
        }
        if self.adds.folder.is_some() {
            self.close_folder_menu(window, cx);
            return;
        }
        self.open_folder_menu(window, cx);
    }

    pub(super) fn open_folder_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let restore = self.close_others_for(window, cx);
        let entries = self.folder_entries(cx);
        // Copied: the menu outlives the model's borrow.
        let conv = self.draft_of.clone();
        self.adds.folder = Some(open_menu(
            entries,
            conv,
            restore,
            Self::close_folder_menu,
            window,
            cx,
        ));
        cx.notify();
    }

    pub(super) fn close_folder_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(open) = self.adds.folder.take() {
            self.adds.folder_closed = Some(Instant::now());
            self.give_focus_back(open, window, cx);
            cx.notify();
        }
    }

    fn folder_entries(&self, cx: &mut Context<Self>) -> Vec<MenuEntry> {
        let weak = cx.weak_entity();
        let model = self.model.read(cx);
        // Copied: the rows keep the paths they act on, past the model's borrow (a few paths,
        // when the menu opens).
        let linked = model.folders_in(self.draft_of.as_deref());
        let recent = alpaa_engine::plus::folders::recent(&model.list, &linked, &model.worked_in);
        // A row that sets the conversation in `folder`: its own comes first, another takes the
        // first one's place.
        let choose = |folder: PathBuf, checked: bool| -> MenuEntry {
            // Weak: a row's handler must not keep the composer alive.
            let weak = weak.clone();
            MenuItem::new(name(&folder))
                .icon(IconName::FolderOpen)
                .detail(parent_of(&folder))
                .checked(checked)
                .on_select(move |_, cx| {
                    weak.update(cx, |c, cx| {
                        // Copied: the row may run again while its menu lives.
                        let f = folder.clone();
                        c.act(cx, |m, cx| m.choose_folder(f, cx));
                    })
                    .ok();
                })
                .into()
        };
        // Allocated: the menu's rows, made when it opens.
        let mut out: Vec<MenuEntry> = Vec::new();
        for (k, f) in linked.iter().enumerate() {
            // Copied: the row keeps the path it acts on.
            out.push(choose(f.clone(), k == 0));
        }
        if !recent.is_empty() {
            if !out.is_empty() {
                out.push(MenuEntry::Separator);
            }
            out.push(MenuEntry::Header(folder_recent().into()));
            for f in recent {
                out.push(choose(f, false));
            }
        }
        if !out.is_empty() {
            out.push(MenuEntry::Separator);
        }
        let pick = |how: FolderPick, words: &'static str| -> MenuEntry {
            // Weak: a row's handler must not keep the composer alive.
            let weak = weak.clone();
            MenuItem::new(words)
                .on_select(move |_, cx| {
                    weak.update(cx, |c, cx| c.act(cx, |m, cx| m.pick_folders(how, cx)))
                        .ok();
                })
                .into()
        };
        out.push(pick(FolderPick::Choose, folder_choose()));
        if !linked.is_empty() {
            out.push(pick(FolderPick::Add, folder_add()));
            out.push(MenuEntry::Separator);
            for f in linked {
                // Weak: a row's handler must not keep the composer alive.
                let weak = weak.clone();
                // Allocated: the row's words, made when the menu opens.
                let words = folder_remove().replace("{name}", &name(&f));
                out.push(
                    MenuItem::new(words)
                        .icon(IconName::FolderMinus)
                        .on_select(move |_, cx| {
                            weak.update(cx, |c, cx| {
                                // Copied: the row may run again while its menu lives.
                                let f = f.clone();
                                c.act(cx, |m, cx| m.unlink_folder(f, cx));
                            })
                            .ok();
                        })
                        .into(),
                );
            }
        }
        // Its instructions optimized, where they are (`optimize`); without a coding agent, the
        // gesture says how to get one.
        let model = self.model.read(cx);
        let shown = model.current.as_deref() == self.draft_of.as_deref();
        if let Some(i) = model.instructions().filter(|i| shown && !i.kept)
            && let Some(largest) = i.files.iter().max_by_key(|f| f.bytes)
        {
            use alpaa_engine::optimize::said;
            out.push(MenuEntry::Separator);
            out.push(
                MenuItem::new(said::optimize())
                    .icon(IconName::FileText)
                    .detail(said::weight_short(largest))
                    .on_select(move |_, cx| {
                        weak.update(cx, |c, cx| c.act(cx, |m, cx| m.optimize(None, cx)))
                            .ok();
                    })
                    .into(),
            );
        }
        out
    }
}

/// Where a folder is, as a row's detail: its parent's path.
fn parent_of(folder: &std::path::Path) -> String {
    // Owned: a short path, drawn with the row.
    folder
        .parent()
        .map(|p| p.display().to_string())
        .unwrap_or_default()
}
