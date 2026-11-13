//! The menus of a scheduled task's choices (its usual times, its folder, model, effort and
//! mode), each opened under its button and set at once; the system's folder picker.

use std::path::PathBuf;

use alpaa_core::{Mode, Pick};
use alpaa_engine::schedules::{Edit, said};
use alpaa_ui::{IconName, MenuEntry, MenuItem, PointerMenu, size};
use gpui::{Context, PathPromptOptions, Window};

use super::Choice;
use crate::settings::Settings;
use crate::strings as s;

impl Settings {
    /// Opens the menu of task `id`'s choice `c` under its button; a choice made is set at once.
    pub(super) fn open_task_menu(
        &mut self,
        id: &str,
        c: Choice,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some((was, which, menu)) = self.tasks.menu.take() {
            menu.close(window, cx);
            if was == id && which == c {
                cx.notify();
                return;
            }
        }
        let Some(t) = self
            .model
            .read(cx)
            .schedules
            .iter()
            .find(|t| t.id == id)
            .cloned()
        else {
            return;
        };
        let weak = cx.entity().downgrade();
        // Each item's handler owns the task and the page it sets.
        let set = |edit: Edit| {
            // Cloned: each item's handler owns the id and the page.
            let (task, weak) = (t.id.clone(), weak.clone());
            move |_: &mut Window, cx: &mut gpui::App| {
                weak.update(cx, |this, cx| {
                    // Cloned: the edit goes to the engine, the item stays.
                    this.model
                        .read(cx)
                        .engine
                        .edit_schedule(&task, edit.clone());
                })
                .ok();
            }
        };
        let model = self.model.read(cx);
        // The menu owns its items.
        let mut entries: Vec<MenuEntry> = Vec::new();
        match c {
            Choice::When => {
                for words in said::usual_times() {
                    // Cloned: each item's handler owns the task and the page.
                    let (task, weak) = (t.id.clone(), weak.clone());
                    entries.push(
                        MenuItem::new(words)
                            .checked(t.when == words)
                            .on_select(move |_, cx| {
                                weak.update(cx, |this, cx| this.set_task_when(&task, words, cx))
                                    .ok();
                            })
                            .into(),
                    );
                }
            }
            Choice::Folder => {
                // Owned: the item's handler names its task.
                let (task, weak) = (t.id.clone(), weak.clone());
                entries.push(
                    MenuItem::new(said::schedule_folder_pick())
                        .icon(IconName::FolderOpen)
                        .on_select(move |_, cx| {
                            // Cloned: the picker's task names the task it sets.
                            let (task, weak) = (task.clone(), weak.clone());
                            weak.update(cx, |this, cx| this.pick_task_folder(task, cx))
                                .ok();
                        })
                        .into(),
                );
                if !t.folders.is_empty() {
                    entries.push(
                        MenuItem::new(said::schedule_folder_clear())
                            .icon(IconName::FolderMinus)
                            .on_select(set(Edit::Folders(Vec::new())))
                            .into(),
                    );
                }
                // The folders of the latest conversations, a few, each once.
                let mut seen: Vec<&PathBuf> = Vec::new();
                for f in model
                    .list
                    .iter()
                    .filter(|m| m.trashed.is_none())
                    .filter_map(|m| m.folders.first())
                {
                    if seen.len() == 5 {
                        break;
                    }
                    if seen.contains(&f) {
                        continue;
                    }
                    seen.push(f);
                    let name = f
                        .file_name()
                        .map_or_else(|| f.to_string_lossy(), |n| n.to_string_lossy());
                    entries.push(
                        MenuItem::new(name.into_owned())
                            .detail(f.to_string_lossy().into_owned())
                            .checked(t.folders.first() == Some(f))
                            // Cloned: the item's edit owns its folder.
                            .on_select(set(Edit::Folders(vec![f.clone()])))
                            .into(),
                    );
                }
            }
            Choice::Model => {
                let cfg = model.engine.config();
                for (_, p) in alpaa_engine::presets::usable(&cfg) {
                    let pick = Pick {
                        // Owned: the item's edit keeps the preset's values.
                        connector: p.connector.clone(),
                        model: p.model.clone(),
                        effort: p.effort.clone(),
                        speed: p.speed.clone(),
                    };
                    // Cloned: the item's handlers own the task and the page.
                    let (task, weak, mode) = (t.id.clone(), weak.clone(), p.mode);
                    entries.push(
                        MenuItem::new(p.name.clone())
                            .detail(alpaa_engine::presets::summary(
                                p,
                                &model.connectors,
                                s::mode_label,
                            ))
                            .icon(IconName::ListPlus)
                            .on_select(move |_, cx| {
                                weak.update(cx, |this, cx| {
                                    let engine = &this.model.read(cx).engine;
                                    // Cloned: the edit goes to the engine, the item stays.
                                    engine.edit_schedule(&task, Edit::Pick(Some(pick.clone())));
                                    if mode.is_some() {
                                        engine.edit_schedule(&task, Edit::Mode(mode));
                                    }
                                })
                                .ok();
                            })
                            .into(),
                    );
                }
                entries.push(
                    MenuItem::new(said::schedule_model_default())
                        .checked(t.pick.is_none())
                        .on_select(set(Edit::Pick(None)))
                        .into(),
                );
                for v in &model.connectors {
                    let o = alpaa_engine::connect::Offering::of(v);
                    let models = o.models();
                    if models.is_empty() {
                        continue;
                    }
                    // Cloned: the header's own copy of the connector's name.
                    // Owned: the header's words, the connector with its provider.
                    let header = alpaa_engine::providers::titled(&v.config).into_owned();
                    entries.push(MenuEntry::Header(header.into()));
                    for m in models {
                        let here = t
                            .pick
                            .as_ref()
                            .is_some_and(|p| p.connector == v.config.id && p.model == m);
                        let pick = Pick {
                            // Owned: the item's edit keeps its connector and model.
                            connector: v.config.id.clone(),
                            model: m.to_string(),
                            effort: None,
                            speed: None,
                        };
                        entries.push(
                            MenuItem::new(o.label(m, alpaa_engine::demo::word()))
                                .checked(here)
                                .on_select(set(Edit::Pick(Some(pick))))
                                .into(),
                        );
                    }
                }
            }
            Choice::Effort => {
                let Some(p) = t.pick.as_ref() else {
                    return;
                };
                let Some(v) = model.connectors.iter().find(|c| c.config.id == p.connector) else {
                    return;
                };
                let o = alpaa_engine::connect::Offering::of(v);
                let now = o.effort_in_force(&p.model, p.effort.as_deref());
                for e in o.efforts(&p.model) {
                    let pick = Pick {
                        // Owned: the item's edit keeps its effort.
                        effort: Some(e.to_string()),
                        // Cloned: the rest of the task's pick, kept as it is.
                        ..p.clone()
                    };
                    entries.push(
                        MenuItem::new(alpaa_engine::effort::level_name(e))
                            .checked(now == Some(e))
                            .on_select(set(Edit::Pick(Some(pick))))
                            .into(),
                    );
                }
            }
            Choice::Mode => {
                entries.push(
                    MenuItem::new(said::schedule_mode_default())
                        .checked(t.mode.is_none())
                        .on_select(set(Edit::Mode(None)))
                        .into(),
                );
                for m in Mode::ALL {
                    entries.push(
                        MenuItem::new(s::mode_label(m))
                            .checked(t.mode == Some(m))
                            .on_select(set(Edit::Mode(Some(m))))
                            .into(),
                    );
                }
            }
        }
        let menu = PointerMenu::open(
            entries,
            None,
            window,
            cx,
            |this: &mut Settings, window, cx| {
                if let Some((_, _, menu)) = this.tasks.menu.take() {
                    menu.close(window, cx);
                }
                cx.notify();
            },
        )
        .width(size::PICKER_WIDTH, cx);
        // Owned: the page keeps whose menu is open.
        self.tasks.menu = Some((id.to_string(), c, menu));
        cx.notify();
    }

    /// Task `id` takes the usual time `words`: its field says them, and they are kept.
    fn set_task_when(&mut self, id: &str, words: &'static str, cx: &mut Context<Self>) {
        if let Some(row) = self.tasks.rows.iter().find(|r| r.known.id == id) {
            row.when.update(cx, |f, cx| f.set_text(words, cx));
        }
        self.keep_tasks_with_when(cx);
    }

    /// The system's folder picker, then the folder chosen for task `id`.
    fn pick_task_folder(&mut self, id: String, cx: &mut Context<Self>) {
        let picked = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: None,
        });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = picked.await else {
                return;
            };
            let Some(first) = paths.into_iter().next() else {
                return;
            };
            this.update(cx, |this, cx| {
                this.model
                    .read(cx)
                    .engine
                    .edit_schedule(&id, Edit::Folders(vec![first]));
            })
            .ok();
        })
        .detach();
    }
}
