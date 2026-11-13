//! The panel's menus: the project's lists (another shown, a new one, one imported), the list's
//! other actions (how many items at once, its executor's and reviewer's presets, its rules, its
//! export as Markdown, its title, the trash), and an item's menu (at the pointer, or under its
//! row from the keyboard).

use alpaa_engine::worklists::{Edit, State, said};
use alpaa_ui::{IconName, MenuEntry, MenuItem, PointerMenu};
use gpui::{AppContext, Context, PathPromptOptions, Pixels, Point, Window};

use super::{Field, MenuKind, WorklistEvent, WorklistPanel};

impl WorklistPanel {
    /// The project's lists, the one shown marked, then a new one and an import.
    pub(super) fn list_entries(&self, cx: &mut Context<Self>) -> Vec<MenuEntry> {
        let weak = cx.weak_entity();
        let shown = self.list(cx).map(|l| l.id.as_str());
        // The menu owns its items: each list's id and title copied once per opening.
        let mut out: Vec<MenuEntry> = self
            .lists(cx)
            .iter()
            .map(|l| {
                let (weak, id) = (weak.clone(), l.id.clone());
                MenuItem::new(l.title.clone())
                    .icon(if shown == Some(l.id.as_str()) {
                        IconName::Check
                    } else {
                        IconName::ListPlus
                    })
                    .on_select(move |_, cx| {
                        // Copied: the menu may run its item again.
                        let id = id.clone();
                        weak.update(cx, |this, cx| this.show_list(id, cx)).ok();
                    })
                    .into()
            })
            .collect();
        // The project's lists in the trash: brought back from here, with Undo.
        let trashed: Vec<(String, String)> = {
            let folders = self.folders(cx);
            let m = self.model.read(cx);
            // Copied: each item keeps the list it brings back.
            alpaa_engine::worklists::trashed_for(&m.worklists, &folders, &m.projects)
                .into_iter()
                .map(|l| (l.id.clone(), l.title.clone()))
                .collect()
        };
        for (id, title) in trashed {
            let weak = weak.clone();
            out.push(
                MenuItem::new(said::restore_list().replace("{title}", &title))
                    .icon(IconName::Undo)
                    .on_select(move |_, cx| {
                        // Copied: the menu may run its item again.
                        let id = id.clone();
                        weak.update(cx, |this, cx| this.restore(id, cx)).ok();
                    })
                    .into(),
            );
        }
        let new = weak.clone();
        out.push(
            MenuItem::new(said::new_list())
                .icon(IconName::Plus)
                .on_select(move |window, cx| {
                    new.update(cx, |this, cx| this.new_list(window, cx)).ok();
                })
                .into(),
        );
        out.push(
            MenuItem::new(said::import())
                .icon(IconName::Download)
                .on_select(move |_, cx| {
                    weak.update(cx, |this, cx| this.import(cx)).ok();
                })
                .into(),
        );
        out
    }

    /// The list's other actions, short: how many at once and its presets each open their choice
    /// in its place (`open_choice`), the rest act at once.
    pub(super) fn more_entries(&self, cx: &mut Context<Self>) -> Vec<MenuEntry> {
        let weak = cx.weak_entity();
        let Some(list) = self.list(cx) else {
            return Vec::new();
        };
        // Allocated: the items, once per opening.
        let mut out: Vec<MenuEntry> = Vec::new();
        let choice = |kind: MenuKind, label: String, icon: IconName| -> MenuEntry {
            // Copied: each item keeps its own handle on the panel.
            let weak = weak.clone();
            MenuItem::new(label)
                .icon(icon)
                .on_select(move |window, cx| {
                    weak.update(cx, |this, cx| this.open_choice(kind, window, cx))
                        .ok();
                })
                .into()
        };
        // Allocated: each entry's label, once per opening.
        out.push(choice(
            MenuKind::Parallel,
            said::parallel().replace("{n}", &list.parallel.to_string()),
            IconName::Users,
        ));
        // The presets only when the user has some: else the conversation's choice is the only one.
        if !self.model.read(cx).engine.config().presets.is_empty() {
            for (reviewer, head, now) in [
                (false, said::executor(), &list.executor),
                (true, said::reviewer(), &list.reviewer),
            ] {
                let name = now.as_deref().unwrap_or(match reviewer {
                    true => said::reviewer_default(),
                    false => said::profile_default(),
                });
                let label = said::profile_line()
                    .replace("{head}", head)
                    .replace("{name}", name);
                out.push(choice(MenuKind::Profiles(reviewer), label, IconName::User));
            }
        }
        out.push(MenuEntry::Separator);
        // Copied: the conversation shown, out of the model's borrow.
        let current = self.model.read(cx).current.clone();
        Self::more_actions(weak, list, current.as_deref(), &mut out);
        out
    }

    /// How many items run at once, the one in effect checked.
    pub(super) fn parallel_entries(&self, cx: &mut Context<Self>) -> Vec<MenuEntry> {
        let weak = cx.weak_entity();
        let Some(list) = self.list(cx) else {
            return Vec::new();
        };
        let parallel = list.parallel;
        // Allocated: the items, once per opening.
        let mut out: Vec<MenuEntry> = Vec::new();
        for n in 1..=alpaa_engine::worklists::PARALLEL_MOST {
            // Shared: each item's handler reaches the panel; its label allocated once per opening.
            let weak = weak.clone();
            out.push(
                MenuItem::new(said::parallel().replace("{n}", &n.to_string()))
                    .icon(if n == parallel {
                        IconName::Check
                    } else {
                        IconName::Users
                    })
                    .on_select(move |_, cx| {
                        weak.update(cx, |this, cx| {
                            let back = vec![Edit::Parallel(parallel)];
                            this.change(
                                Edit::Parallel(n),
                                &said::parallel().replace("{n}", &n.to_string()),
                                back,
                                cx,
                            );
                        })
                        .ok();
                    })
                    .into(),
            );
        }
        out
    }

    /// The executor's preset (`reviewer` false) or the reviewer's: the user's own, or the
    /// conversation's choice, the one in effect checked.
    pub(super) fn profile_entries(&self, reviewer: bool, cx: &mut Context<Self>) -> Vec<MenuEntry> {
        let weak = cx.weak_entity();
        let Some(list) = self.list(cx) else {
            return Vec::new();
        };
        // Allocated: the items, once per opening.
        let mut out: Vec<MenuEntry> = Vec::new();
        // Copied: the presets' names, out of the settings' borrow.
        let presets: Vec<String> = self
            .model
            .read(cx)
            .engine
            .config()
            .presets
            .iter()
            .map(|p| p.name.clone())
            .collect();
        let head = if reviewer {
            said::reviewer()
        } else {
            said::executor()
        };
        out.push(MenuEntry::Header(head.into()));
        {
            let now = if reviewer {
                &list.reviewer
            } else {
                &list.executor
            };
            for name in std::iter::once(None).chain(presets.iter().map(Some)) {
                // Copied: each item keeps the choice it makes.
                let (weak, chosen) = (weak.clone(), name.cloned());
                // Allocated: the item's label, once per opening (its head is the menu's).
                let none = match reviewer {
                    true => said::reviewer_default(),
                    false => said::profile_default(),
                };
                let label = name.map_or(none, String::as_str).to_string();
                // Copied: the item writes the other choice back as it is, and its undo both.
                let (executor, reviewer_now) = (list.executor.clone(), list.reviewer.clone());
                out.push(
                    MenuItem::new(label)
                        .icon(if *now == chosen {
                            IconName::Check
                        } else {
                            IconName::User
                        })
                        .on_select(move |_, cx| {
                            // Copied: the menu may run its item again.
                            let (e, r) = match reviewer {
                                true => (executor.clone(), chosen.clone()),
                                false => (chosen.clone(), reviewer_now.clone()),
                            };
                            let back = vec![Edit::Profiles {
                                executor: executor.clone(),
                                reviewer: reviewer_now.clone(),
                            }];
                            weak.update(cx, |this, cx| {
                                this.change(
                                    Edit::Profiles {
                                        executor: e,
                                        reviewer: r,
                                    },
                                    said::profiles_changed(),
                                    back,
                                    cx,
                                )
                            })
                            .ok();
                        })
                        .into(),
                );
            }
        }
        out
    }

    /// The list's actions that act at once: its coordinator opened, its rules, its title, its
    /// export, the trash.
    fn more_actions(
        weak: gpui::WeakEntity<Self>,
        list: &alpaa_engine::worklists::List,
        current: Option<&str>,
        out: &mut Vec<MenuEntry>,
    ) {
        // The conversation that coordinates it, one click away (not when it is the one shown:
        // there is nowhere to go). Copied: the item keeps the id it opens.
        if let Some(c) = list
            .coordinator
            .clone()
            .filter(|c| Some(c.as_str()) != current)
        {
            let open = weak.clone();
            out.push(
                MenuItem::new(said::open_coordinator())
                    .icon(IconName::MessageSquare)
                    .on_select(move |_, cx| {
                        // Copied: the menu may run its item again.
                        let c = c.clone();
                        open.update(cx, |_, cx| cx.emit(WorklistEvent::Open(c)))
                            .ok();
                    })
                    .into(),
            );
        }
        let rules = weak.clone();
        out.push(
            MenuItem::new(said::rules())
                .icon(IconName::FileText)
                .on_select(move |window, cx| {
                    rules
                        .update(cx, |this, cx| this.edit_field(Field::Rules, window, cx))
                        .ok();
                })
                .into(),
        );
        let rename = weak.clone();
        out.push(
            MenuItem::new(said::rename())
                .icon(IconName::Pencil)
                .on_select(move |window, cx| {
                    rename
                        .update(cx, |this, cx| this.edit_field(Field::Title, window, cx))
                        .ok();
                })
                .into(),
        );
        let export = weak.clone();
        out.push(
            MenuItem::new(said::export())
                .icon(IconName::FileText)
                .on_select(move |_, cx| {
                    export.update(cx, |this, cx| this.export(cx)).ok();
                })
                .into(),
        );
        out.push(MenuEntry::Separator);
        out.push(
            MenuItem::new(said::trash())
                .icon(IconName::Trash)
                .on_select(move |_, cx| {
                    weak.update(cx, |this, cx| {
                        this.change(
                            Edit::Trash(true),
                            said::trashed(),
                            vec![Edit::Trash(false)],
                            cx,
                        );
                        this.shown = None;
                    })
                    .ok();
                })
                .into(),
        );
    }

    /// Item `n`'s menu: where the pointer is (`at`, a right click), else under its row.
    pub(super) fn open_item_menu(
        &mut self,
        n: u32,
        at: Option<Point<Pixels>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(item) = self.item(n, cx) else {
            return;
        };
        self.cursor = Some(n);
        if let Some(open) = self.item_menu.take() {
            open.close(window, cx);
        }
        let weak = cx.weak_entity();
        // Allocated: the menu's items, once per opening; each owns what it acts on.
        let mut entries: Vec<MenuEntry> = Vec::new();
        if let Some(h) = item.holder.clone() {
            let weak = weak.clone();
            entries.push(
                MenuItem::new(said::open_holder())
                    .icon(IconName::MessageSquare)
                    .on_select(move |_, cx| {
                        // Copied: the menu may run its item again.
                        let h = h.clone();
                        weak.update(cx, |_, cx| cx.emit(WorklistEvent::Open(h)))
                            .ok();
                    })
                    .into(),
            );
        }
        let mut item_entry = |label: &'static str,
                              icon: IconName,
                              act: fn(
            &mut WorklistPanel,
            u32,
            &mut Window,
            &mut Context<WorklistPanel>,
        )| {
            let weak = weak.clone();
            entries.push(
                MenuItem::new(label)
                    .icon(icon)
                    .on_select(move |window, cx| {
                        weak.update(cx, |this, cx| act(this, n, window, cx)).ok();
                    })
                    .into(),
            );
        };
        item_entry(said::edit(), IconName::Pencil, |this, n, window, cx| {
            this.edit_item(n, window, cx)
        });
        item_entry(said::move_up(), IconName::ArrowUp, |this, n, _, cx| {
            this.move_item(n, true, cx)
        });
        item_entry(said::move_down(), IconName::ArrowDown, |this, n, _, cx| {
            this.move_item(n, false, cx)
        });
        if item.holder.is_some() && matches!(item.state, State::Doing | State::Todo) {
            item_entry(said::release(), IconName::LogOut, |this, n, _, cx| {
                this.release(n, cx)
            });
        }
        if item.state != State::Done {
            item_entry(said::mark_done(), IconName::Check, |this, n, _, cx| {
                this.set_state(n, State::Done, said::changed(), cx)
            });
        }
        // Its review stopped before it ended: asked again, while its holder is there to read.
        let holder_alive = item.holder.as_deref().is_some_and(|h| {
            self.model
                .read(cx)
                .meta(h)
                .is_some_and(|m| m.trashed.is_none())
        });
        if item.state == State::Done
            && item.review == alpaa_engine::worklists::Phase::Stopped
            && holder_alive
        {
            item_entry(said::review_again(), IconName::Eye, |this, n, _, cx| {
                this.review_again(n, cx)
            });
        }
        if item.state != State::Verified {
            item_entry(
                said::mark_verified(),
                IconName::SquareCheck,
                |this, n, _, cx| this.set_state(n, State::Verified, said::changed(), cx),
            );
        }
        if item.state != State::Todo {
            item_entry(said::mark_todo(), IconName::Square, |this, n, _, cx| {
                this.set_state(n, State::Todo, said::changed(), cx)
            });
        }
        if item.state != State::Dropped {
            item_entry(said::drop(), IconName::Minus, |this, n, _, cx| {
                this.set_state(n, State::Dropped, said::dropped(), cx)
            });
        }
        self.item_menu = Some(PointerMenu::open(
            entries,
            at,
            window,
            cx,
            |this, window, cx| {
                if let Some(menu) = this.item_menu.take() {
                    menu.close(window, cx);
                }
                cx.notify();
            },
        ));
        cx.notify();
    }

    /// Item `n` taken back from the conversation that holds it: to do again (Undo gives it back
    /// to that conversation).
    fn release(&mut self, n: u32, cx: &mut Context<Self>) {
        let Some(was) = self.item(n, cx) else {
            return;
        };
        let Some(by) = was.holder else {
            return;
        };
        // Back to its conversation, in the state it had.
        let back = vec![
            Edit::Hold {
                item: n,
                by,
                from: was.from,
            },
            Edit::State {
                item: n,
                state: was.state,
            },
        ];
        self.change(Edit::Release { item: n }, said::released(), back, cx);
    }

    /// The list shown as Markdown, in a file the user names (in its project's folder first).
    pub(crate) fn export(&mut self, cx: &mut Context<Self>) {
        let Some(list) = self.list(cx) else {
            return;
        };
        let Some(text) = self.model.read(cx).engine.worklist_export(&list.id) else {
            return;
        };
        // Owned: the dialog and the write outlive the model's borrow. Without a project, the
        // system's dialog opens where it opens.
        let dir = list.project.clone().unwrap_or_default();
        let name = alpaa_engine::worklists::markdown::file_name(list);
        let picked = cx.prompt_for_new_path(&dir, Some(&name));
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(path))) = picked.await else {
                return;
            };
            // Off the window's thread: a file of a few kilobytes, maybe on a slow disk.
            let to = path.clone();
            let written = cx
                .background_spawn(async move { std::fs::write(&to, text) })
                .await;
            let text = match written {
                Ok(()) => said::exported().replace("{file}", &path.display().to_string()),
                Err(e) => said::export_failed().replace("{why}", &e.to_string()),
            };
            this.update(cx, |_, cx| {
                cx.emit(WorklistEvent::Notice { text, undo: None })
            })
            .ok();
        })
        .detach();
    }

    /// A list read from a Markdown file the user picks, in the project of the conversation shown.
    pub(crate) fn import(&mut self, cx: &mut Context<Self>) {
        let picked = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: None,
        });
        let project = {
            let folders = self.folders(cx);
            alpaa_engine::worklists::project_of(&folders, &self.model.read(cx).projects)
        };
        // Shared: the engine reads the file's list after the dialog.
        let engine = std::sync::Arc::clone(&self.model.read(cx).engine);
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = picked.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            // Off the window's thread: the file is read where it is.
            let read = cx
                .background_spawn(async move { std::fs::read_to_string(&path) })
                .await;
            let made = match read {
                // Off the window's thread: the text read, the list's file written.
                Ok(text) => {
                    cx.background_spawn(async move { engine.worklist_import(project, text) })
                        .await
                }
                Err(e) => Err(said::import_failed().replace("{why}", &e.to_string())),
            };
            this.update(cx, |this, cx| match made {
                Ok(id) => {
                    // Copied: the notice's Undo puts it in the trash.
                    this.show_list(id.clone(), cx);
                    cx.emit(WorklistEvent::Notice {
                        text: said::imported().to_string(),
                        undo: Some((id, vec![Edit::Trash(true)])),
                    });
                }
                Err(text) => cx.emit(WorklistEvent::Notice { text, undo: None }),
            })
            .ok();
        })
        .detach();
    }

    /// List `id` back from the trash, shown, with Undo back to the trash.
    fn restore(&mut self, id: String, cx: &mut Context<Self>) {
        let engine = std::sync::Arc::clone(&self.model.read(cx).engine);
        cx.spawn(async move |this, cx| {
            // Copied: the engine takes the id, the panel shows it.
            let to = id.clone();
            let back = cx
                .background_spawn(async move { engine.worklist_edit(&to, Edit::Trash(false)) })
                .await;
            if !back {
                return;
            }
            this.update(cx, |this, cx| {
                // Copied: the panel shows it, the notice's Undo trashes it again.
                this.show_list(id.clone(), cx);
                cx.emit(WorklistEvent::Notice {
                    text: said::restored().to_string(),
                    undo: Some((id, vec![Edit::Trash(true)])),
                });
            })
            .ok();
        })
        .detach();
    }
}
