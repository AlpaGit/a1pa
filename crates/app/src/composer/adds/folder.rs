//! The folder the conversation works in, just above the field: a quiet chip (its icon, the first
//! folder's name, "+1" for the others, "No folder" without), and its menu: the conversation's
//! folders (one picked comes first), the recent ones of the other conversations, the system's
//! picker to choose or add one, and untying one (offered back); and what is in production (the
//! project's word, then the conversation's, `alpaa_engine::cutover`), said quietly beside the
//! chip while a hard cutover is on. The same path as the git panel's folder menu and "Work in a
//! folder" (`Model::pick_folders`). Too narrow a window has no room for the chip: the "+" menu
//! says the folder then, and the line under the composer the hard cutover's reminder.

use std::path::PathBuf;
use std::time::Instant;

use alpaa_engine::cutover::said as cut_said;
use alpaa_engine::plus::folders::{chip, name};
use alpaa_engine::plus::{folder_add, folder_choose, folder_recent, folder_remove, folder_title};
use alpaa_engine::skills::Cutover;
use alpaa_ui::{
    ActiveTheme, Button, IconName, MenuEntry, MenuItem, OneLine, StyledExt, TextSize, Tooltip,
    radius, size, space,
};
use gpui::{
    AnyElement, App, Context, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder,
};

use super::{Composer, REOPEN_AFTER, open_menu};
use crate::model::FolderPick;

/// The keys that open the folder's menu ("D" for directory), as the keymap binds them.
pub const FOLDER_KEYS: &str = "secondary-shift-d";

/// Whether the window is wide enough for the chip over the field.
pub(super) fn chip_shown(window: &Window) -> bool {
    window.viewport_size().width >= size::NARROW_WINDOW
}

impl Composer {
    /// The folders of its conversation as the chip names them: a working copy by its
    /// repository's name (`copies::outside`), the copy's own drawn name meaning nothing to the
    /// user; and whether it works in a copy. Allocated: a path or two, at each frame the chip
    /// shows (the names are made from them anyway).
    fn chip_folders(&self, cx: &App) -> (Vec<PathBuf>, bool) {
        let model = self.model.read(cx);
        let Some(id) = self.draft_of.as_deref() else {
            return (Vec::new(), false);
        };
        let copy = model
            .list
            .iter()
            .find(|m| m.id == id)
            .and_then(|m| m.in_copy());
        (
            alpaa_engine::copies::outside(model.folders_of(id), copy),
            copy.is_some(),
        )
    }

    /// The chip's words in one line: the folder's name, and "+1" for the others.
    pub(super) fn folder_words(&self, cx: &App) -> String {
        let (first, more) = chip(&self.chip_folders(cx).0);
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
        let (folders, copy) = self.chip_folders(cx);
        let (first, more) = chip(&folders);
        let open = self.adds.folder.is_some();
        let button = Button::new("folder-chip", first)
            .ghost()
            .small()
            // In a copy: its own branch, as the line under the composer says.
            .icon(if copy {
                IconName::GitBranch
            } else {
                IconName::FolderOpen
            })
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
        // A hard cutover on, said quietly beside the folder it is about.
        let said = match self.model.read(cx).cutover_in(self.draft_of.as_deref()) {
            Cutover::None => None,
            Cutover::Project => Some(cut_said::in_development()),
            Cutover::Feature => Some(cut_said::unreleased()),
        };
        let faint = cx.theme().text_faint;
        // What agents left waiting in its folders (their TEMP markers), counted quietly at the
        // row's end, where nothing comes after it to push; a click shows them in the git panel
        // (the palette reaches them from the keyboard).
        let left = self
            .model
            .read(cx)
            .unfinished_count(self.draft_of.as_deref());
        let left = (left > 0).then(|| {
            use alpaa_engine::unfinished::said as left_said;
            let muted = cx.theme().text_muted;
            div()
                .id("folder-unfinished")
                .flex_none()
                .ml_auto()
                .px(space::S2)
                .py(space::S1)
                .rounded(radius::SM)
                .cursor_pointer()
                .text_scale(TextSize::Sm)
                .text_color(faint)
                .hover(move |d| d.text_color(muted))
                .tooltip(Tooltip::text(left_said::count_tip()))
                .on_click(|_, window, cx| {
                    window.dispatch_action(Box::new(crate::actions::ShowUnfinished), cx)
                })
                .child(left_said::fill(left_said::count(), left, ""))
        });
        Some(
            div()
                .w_full()
                .max_w(size::READING_WIDTH)
                .flex()
                .items_center()
                .gap(space::S1)
                .relative()
                // The icon over the field's text: the card's padding less the button's own.
                .px(space::S1)
                .pb(space::S1)
                .children(menu)
                .child(button)
                // Cut at its end rather than pushed out of a narrow pane.
                .when_some(said, |d, said| {
                    d.child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_scale(TextSize::Sm)
                            .text_color(faint)
                            .child(OneLine::new(said)),
                    )
                })
                .children(left)
                .into_any_element(),
        )
    }

    /// Too narrow a window for the chip: the hard cutover's reminder in full, for the line under
    /// the composer, while one is on (the chip says its short word beside it otherwise).
    pub(in crate::composer) fn cutover_reminder(
        &self,
        window: &Window,
        cx: &App,
    ) -> Option<&'static str> {
        if chip_shown(window) {
            return None;
        }
        alpaa_engine::cutover::reminder(self.model.read(cx).cutover_in(self.draft_of.as_deref()))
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
        // A copy's folders by their repository's name and place: its drawn name says nothing.
        let shown = self.chip_folders(cx).0;
        let seen = |f: &PathBuf| -> PathBuf {
            // Copied: the row's words are made from it.
            linked
                .iter()
                .position(|l| l == f)
                .and_then(|k| shown.get(k))
                .unwrap_or(f)
                .clone()
        };
        // A row that sets the conversation in `folder`: its own comes first, another takes the
        // first one's place.
        let choose = |folder: PathBuf, checked: bool| -> MenuEntry {
            // Weak: a row's handler must not keep the composer alive.
            let weak = weak.clone();
            let looks = seen(&folder);
            MenuItem::new(name(&looks))
                .icon(IconName::FolderOpen)
                .detail(parent_of(&looks))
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
            // A copy of the repository for this conversation alone: offered, never ticked in
            // advance, and only before anything is said in it (`copies`).
            if self.model.read(cx).copy_offered(self.draft_of.as_deref()) {
                // Weak: a row's handler must not keep the composer alive.
                let weak = weak.clone();
                out.push(
                    MenuItem::new(alpaa_engine::copies::said::work_in_copy())
                        .icon(IconName::GitBranch)
                        .detail(alpaa_engine::copies::said::work_in_copy_about())
                        .on_select(move |_, cx| {
                            weak.update(cx, |c, cx| {
                                c.act(cx, |m, cx| m.work_in_copy(Default::default(), cx))
                            })
                            .ok();
                        })
                        .into(),
                );
            }
            out.push(MenuEntry::Separator);
            for f in &linked {
                // Weak: a row's handler must not keep the composer alive.
                let weak = weak.clone();
                // Allocated: the row's words, made when the menu opens.
                let words = folder_remove().replace("{name}", &name(&seen(f)));
                // Copied: the row keeps the path it acts on.
                let f = f.clone();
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
        // What is in production: each project's word, then the conversation's, which counts
        // only in a project in production (in development, all of it is a hard cutover).
        let p = self.model.read(cx).production_of(self.draft_of.as_deref());
        if !p.projects.is_empty() {
            out.push(MenuEntry::Separator);
        }
        for (key, is_dev) in &p.projects {
            // The project by its name: it may be the repository above the folder the chip names.
            // Owned: the heading's words, made when the menu opens.
            out.push(MenuEntry::Header(
                self.model.read(cx).projects.name(key).into(),
            ));
            for (words, dev) in [
                (cut_said::in_production(), false),
                (cut_said::in_development(), true),
            ] {
                // Weak: a row's handler must not keep the composer alive.
                let weak = weak.clone();
                // Copied: each row keeps the project it acts on.
                let key = key.clone();
                out.push(
                    MenuItem::new(words)
                        .checked(*is_dev == dev)
                        .on_select(move |_, cx| {
                            weak.update(cx, |c, cx| {
                                // Copied: the row may run again while its menu lives.
                                let key = key.clone();
                                c.act(cx, |m, cx| m.set_project_dev(key, dev, cx));
                            })
                            .ok();
                        })
                        .into(),
                );
            }
        }
        // Copied: the row keeps the conversation it acts on (none without a project).
        let id = self.draft_of.clone().filter(|_| !p.projects.is_empty());
        if let Some(id) = id.filter(|_| p.cut != Cutover::Project) {
            // Weak: a row's handler must not keep the composer alive.
            let weak = weak.clone();
            let on = p.own;
            out.push(MenuEntry::Header(cut_said::this_conversation().into()));
            // A mark that comes from the conversation that launched it shows, not turned here.
            let row = MenuItem::new(cut_said::unreleased()).checked(on || p.inherited);
            let row = match p.inherited {
                true => row.detail(cut_said::inherited()).disabled(true),
                false => row.on_select(move |_, cx| {
                    weak.update(cx, |c, cx| {
                        // Copied: the row may run again while its menu lives.
                        let id = id.clone();
                        c.act(cx, |m, cx| m.set_unreleased(&id, !on, cx));
                    })
                    .ok();
                }),
            };
            out.push(row.into());
        }
        // Its instructions optimized, where they are (`optimize`); without a coding agent, the
        // gesture says how to get one.
        let model = self.model.read(cx);
        let shown = model.current.as_deref() == self.draft_of.as_deref();
        // Cloned: the rules' line below holds the composer too (a weak handle).
        let weak_rules = weak.clone();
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
        // The rules its folders keep in one tool only, that their shared file does not say yet:
        // every one added at once (`tool_rules`).
        if let Some(rules) = model
            .instructions()
            .filter(|_| shown)
            .map(|i| &i.rules)
            .filter(|r| !r.is_empty())
        {
            use alpaa_engine::tool_rules::said;
            // Copied: the line keeps the rules it adds.
            let rules = rules.clone();
            let label = match rules.as_slice() {
                [one] => said::add_one(one),
                _ => said::add_all(rules.len()),
            };
            out.push(
                MenuItem::new(label)
                    .icon(IconName::FileText)
                    .on_select(move |_, cx| {
                        // Copied: the menu may live past one choice.
                        let rules = rules.clone();
                        weak_rules
                            .update(cx, |c, cx| c.act(cx, |m, cx| m.add_tool_rules(rules, cx)))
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
