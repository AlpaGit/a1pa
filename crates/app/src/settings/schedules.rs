//! Settings > Scheduled tasks (`alpaa_engine::schedules`): each task a row, its name, when it
//! runs and its state in one line, its actions on hover and on the keyboard's focus (run now,
//! pause or resume, remove with Undo); opened in place, its fields (name, when, instruction, kept
//! as typed), where its runs work and on what (a folder, a model and its effort, a mode), whether
//! each run goes with the settled ones, and its last runs, each opening its conversation. With
//! none, one sentence says what they are and one button makes one.

use std::path::PathBuf;
use std::sync::Arc;

use alpaa_core::{Mode, Pick};
use alpaa_engine::schedules::{self, Edit, Schedule, said};
use alpaa_engine::subchats::track::State;
use alpaa_ui::{
    ActiveTheme, Button, ButtonVariant, IconButton, IconName, MenuEntry, MenuItem, OneLine,
    PointerMenu, StyledExt, TextArea, TextAreaEvent, TextSize, radius, size, space,
};
use gpui::{
    AppContext, Context, Div, Entity, InteractiveElement, ParentElement, PathPromptOptions,
    SharedString, StatefulInteractiveElement, Styled, Subscription, Task, Window, div,
    prelude::FluentBuilder,
};

use super::{Settings, SettingsEvent};
use crate::strings as s;

/// How long typing rests before a task's fields are kept, as for the instructions.
const REST: std::time::Duration = std::time::Duration::from_millis(600);

/// The runs a task's row lists, the newest first; the others are in the list.
const RUNS_SHOWN: usize = 5;

/// One task being shown: its three fields, and the task as they were last made from.
struct Row {
    /// The task as the fields last took it from the engine: a field still saying it takes a
    /// change made elsewhere (the terminal), one being typed in keeps its words.
    known: Schedule,
    name: Entity<TextArea>,
    when: Entity<TextArea>,
    text: Entity<TextArea>,
    /// Why the words of its time are not taken, until they are.
    refused: Option<String>,
    _subs: [Subscription; 4],
}

/// Which of a task's choices a menu is open for.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Choice {
    /// The usual times, which fill the time's field.
    When,
    Folder,
    Model,
    Effort,
    Mode,
}

/// The tasks' rows, one per task, the one opened in place, and a choice's menu.
#[derive(Default)]
pub(super) struct TaskRows {
    rows: Vec<Row>,
    open: Option<String>,
    menu: Option<(String, Choice, PointerMenu)>,
    save: Option<Task<()>>,
}

impl Settings {
    /// Follows the engine's tasks: a row kept for each one still there (what is typed in it
    /// stays), one made for each new one, in the tasks' order; a field the user did not change
    /// takes a change made elsewhere. Run when the page is made and when the model tells a
    /// change, never while drawing.
    pub(super) fn sync_tasks(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // Copied: the list, read once (a few tasks).
        let list = self.model.read(cx).schedules.clone();
        let mut old = std::mem::take(&mut self.tasks.rows);
        for t in &list {
            match old.iter().position(|r| r.known.id == t.id) {
                Some(at) => {
                    let mut row = old.remove(at);
                    let follow =
                        |field: &Entity<TextArea>, was: &str, now: &str, cx: &mut Context<Self>| {
                            if was != now && field.read(cx).text() == was {
                                // Owned: the field keeps its text.
                                let now = now.to_string();
                                field.update(cx, |f, cx| f.set_text(now, cx));
                            }
                        };
                    follow(&row.name, &row.known.name, &t.name, cx);
                    follow(&row.when, &row.known.when, &t.when, cx);
                    follow(&row.text, &row.known.text, &t.text, cx);
                    // Cloned: the row keeps the task as its fields took it.
                    row.known = t.clone();
                    self.tasks.rows.push(row);
                }
                None => self.push_task(t, window, cx),
            }
        }
        if self
            .tasks
            .open
            .as_ref()
            .is_some_and(|id| !list.iter().any(|t| t.id == *id))
        {
            self.tasks.open = None;
        }
        cx.notify();
    }

    fn push_task(&mut self, t: &Schedule, window: &mut Window, cx: &mut Context<Self>) {
        let field = |text: &str,
                     hint: fn() -> &'static str,
                     lines: (usize, usize),
                     window: &mut Window,
                     cx: &mut Context<Self>| {
            // Owned: the field keeps its text.
            let text = text.to_string();
            cx.new(|cx| {
                let mut f = TextArea::new(window, cx)
                    .placeholder_fn(hint)
                    .min_lines(lines.0)
                    .max_lines(lines.1)
                    .submit_on_enter(lines.1 == 1)
                    .text_size(TextSize::Md);
                f.set_text(text, cx);
                f
            })
        };
        let name = field(&t.name, said::schedule_name_hint, (1, 1), window, cx);
        let when = field(&t.when, said::schedule_when_hint, (1, 1), window, cx);
        let text = field(&t.text, said::schedule_text_hint, (3, 8), window, cx);
        let keep = |this: &mut Settings,
                    _: Entity<TextArea>,
                    ev: &TextAreaEvent,
                    cx: &mut Context<Settings>| {
            if matches!(ev, TextAreaEvent::Changed | TextAreaEvent::Submit) {
                this.keep_tasks(cx);
            }
        };
        // Left with no name: the kept one again.
        let name_left = |this: &mut Settings,
                         field: Entity<TextArea>,
                         ev: &TextAreaEvent,
                         cx: &mut Context<Settings>| {
            if matches!(ev, TextAreaEvent::Blurred) {
                this.keep_tasks_now(cx);
                let kept = this
                    .tasks
                    .rows
                    .iter()
                    .find(|r| r.name == field)
                    // Copied: the name kept, put back past the rows' borrow.
                    .map(|r| r.known.name.clone());
                if let Some(kept) = kept.filter(|_| field.read(cx).text().trim().is_empty()) {
                    field.update(cx, |f, cx| f.set_text(kept, cx));
                }
            }
        };
        let when_left = |this: &mut Settings,
                         _: Entity<TextArea>,
                         ev: &TextAreaEvent,
                         cx: &mut Context<Settings>| {
            if matches!(ev, TextAreaEvent::Blurred | TextAreaEvent::Submit) {
                this.keep_tasks_with_when(cx);
            }
        };
        let subs = [
            cx.subscribe(&name, keep),
            cx.subscribe(&when, when_left),
            cx.subscribe(&text, keep),
            cx.subscribe(&name, name_left),
        ];
        self.tasks.rows.push(Row {
            // Cloned: the row keeps the task as its fields took it.
            known: t.clone(),
            name,
            when,
            text,
            refused: None,
            _subs: subs,
        });
    }

    /// Keeps the rows' fields once typing rests.
    fn keep_tasks(&mut self, cx: &mut Context<Self>) {
        self.tasks.save = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(REST).await;
            let _ = this.update(cx, |this, cx| this.keep_tasks_now(cx));
        }));
    }

    /// Keeps the rows' fields now, the times too: a time that does not read is said under its
    /// field, and the task keeps the one it had.
    fn keep_tasks_with_when(&mut self, cx: &mut Context<Self>) {
        self.keep_tasks_now(cx);
        // Shared: the engine, called past the rows' borrow.
        let engine = Arc::clone(&self.model.read(cx).engine);
        for row in &mut self.tasks.rows {
            // Read as the engine keeps them: one space between words.
            // Allocated: the words joined again, a few, once per field left.
            let when = row
                .when
                .read(cx)
                .text()
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ");
            row.refused = match when == row.known.when {
                true => None,
                false => engine.edit_schedule(&row.known.id, Edit::When(when)),
            };
        }
        cx.notify();
    }

    /// Keeps the rows' names and instructions now (a time is kept when its field is left).
    fn keep_tasks_now(&mut self, cx: &mut Context<Self>) {
        self.tasks.save = None;
        // Shared: the engine, called past the rows' borrow.
        let engine = Arc::clone(&self.model.read(cx).engine);
        for row in &mut self.tasks.rows {
            let id = row.known.id.as_str();
            let name = row.name.read(cx).text().trim();
            if !name.is_empty() && name != row.known.name {
                // Owned: the edit carries it to the engine.
                engine.edit_schedule(id, Edit::Name(name.to_string()));
            }
            let text = row.text.read(cx).text();
            if text != row.known.text {
                // Owned: as above.
                engine.edit_schedule(id, Edit::Text(text.to_string()));
            }
        }
        cx.notify();
    }

    /// Opens task `id` in place, or closes it (what was typed in it kept first).
    fn toggle_task(&mut self, id: &str, cx: &mut Context<Self>) {
        self.keep_tasks_with_when(cx);
        self.tasks.open = match self.tasks.open.as_deref() == Some(id) {
            true => None,
            // Owned: the page keeps which task is open.
            false => Some(id.to_string()),
        };
        self.revealing_row = super::ROW_FRAMES;
        cx.notify();
    }

    /// Task `made`, just made: its row made now (the engine's list comes after), opened in
    /// place, its name's field focused.
    pub fn show_made_task(&mut self, made: Schedule, window: &mut Window, cx: &mut Context<Self>) {
        // Owned: the opening keeps the id, the model the task.
        let id = made.id.clone();
        self.model.update(cx, |m, _| {
            if !m.schedules.iter().any(|t| t.id == made.id) {
                m.schedules.push(made);
            }
        });
        self.sync_tasks(window, cx);
        self.open_task(&id, window, cx);
    }

    /// Opens task `id` in place, and brings it into view (a task just made from the palette).
    pub fn open_task(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        // Owned: the page keeps which task is open.
        self.tasks.open = Some(id.to_string());
        self.revealing_row = super::ROW_FRAMES;
        if let Some(row) = self.tasks.rows.iter().find(|r| r.known.id == id) {
            // After this update: a palette closing gives the focus back where it was first.
            // Shared: the field's handle, kept by the deferred call.
            let field = row.name.clone();
            window.defer(cx, move |window, cx| field.read(cx).focus(window));
        }
        cx.notify();
    }

    /// The section: each task's row (opened in place for its details), then the button that
    /// makes one; with none, one sentence before it.
    pub(super) fn render_tasks(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        // Cloned: the theme's colors, read past `cx`.
        let theme = cx.theme().clone();
        let mut section = Self::untitled();
        if self.tasks.rows.is_empty() {
            section = section.child(
                super::wrapping(said::schedules_empty())
                    .text_scale(TextSize::Md)
                    .text_color(theme.text_muted),
            );
        }
        for row in &self.tasks.rows {
            section = section.child(self.task_row(row, window, cx));
        }
        section.child(
            div().flex().child(
                Button::new("schedule-new", said::schedule_new())
                    .ghost()
                    .small()
                    .icon(IconName::Plus)
                    .on_click(cx.listener(|this, _, window, cx| {
                        let model = this.model.read(cx);
                        let made = model.engine.new_schedule(model.current.as_deref());
                        this.show_made_task(made, window, cx);
                    })),
            ),
        )
    }

    /// A task's row: its name and line, its actions; opened, its details under them.
    fn task_row(&self, row: &Row, window: &Window, cx: &mut Context<Self>) -> gpui::Stateful<Div> {
        // Cloned: the theme's colors, read past `cx`.
        let theme = cx.theme().clone();
        let t = &row.known;
        let open = self.tasks.open.as_deref() == Some(t.id.as_str());
        let model = self.model.read(cx);
        let owner = schedules::owner_of(t, &model.list, s::untitled());
        let line = said::line(t, owner);
        let can_run = !t.text.trim().is_empty() && owner != said::Owner::Gone;
        // Allocated: the ids of its group and its controls, once per drawing.
        let group = SharedString::from(format!("task-{}", t.id));
        let id_of = |what: &str| SharedString::from(format!("task-{what}-{}", t.id));
        // Owned: each handler names the task it acts on.
        let (run_id, pause_id, remove_id, open_id, chevron_id) = (
            t.id.clone(),
            t.id.clone(),
            t.id.clone(),
            t.id.clone(),
            t.id.clone(),
        );
        let paused = t.paused;
        let head = div()
            .id(id_of("head"))
            .flex()
            .items_center()
            .gap(space::S2)
            .cursor_pointer()
            .on_click(cx.listener(move |this, _, _, cx| this.toggle_task(&open_id, cx)))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(space::S1)
                    .child(
                        div()
                            .flex()
                            .min_w_0()
                            .text_scale(TextSize::Md)
                            .text_color(theme.text)
                            // Cloned: the row's own copy of the name.
                            .child(OneLine::new(t.name.clone())),
                    )
                    .child(
                        div()
                            .flex()
                            .min_w_0()
                            .text_scale(TextSize::Sm)
                            .text_color(theme.text_muted)
                            .child(OneLine::new(line)),
                    ),
            )
            .child(
                IconButton::new(id_of("run"), IconName::Play, said::schedule_run_now())
                    .reveal_on_hover(group.clone())
                    .disabled(!can_run)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        // The row's own click (opening it) is not this one's.
                        cx.stop_propagation();
                        // What was typed a moment ago runs, not what was kept before it.
                        this.keep_tasks_with_when(cx);
                        let run = this.model.read(cx).engine.run_schedule(&run_id);
                        if let Some(run) = run {
                            cx.emit(SettingsEvent::Started(run.title));
                        }
                    })),
            )
            .child(
                IconButton::new(
                    id_of("pause"),
                    if paused {
                        IconName::Play
                    } else {
                        IconName::Pause
                    },
                    if paused {
                        said::schedule_resume()
                    } else {
                        said::schedule_pause()
                    },
                )
                .reveal_on_hover(group.clone())
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.keep_tasks_with_when(cx);
                    let engine = &this.model.read(cx).engine;
                    engine.edit_schedule(&pause_id, Edit::Paused(!paused));
                })),
            )
            .child(
                IconButton::new(id_of("remove"), IconName::Trash, said::schedule_remove())
                    .reveal_on_hover(group.clone())
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.keep_tasks_with_when(cx);
                        // Cloned: each click hands the event its own id.
                        cx.emit(SettingsEvent::RemoveSchedule(remove_id.clone()));
                    })),
            )
            .child(
                // Opens and closes it from the keyboard too (Tab, then Enter).
                IconButton::new(
                    id_of("open"),
                    if open {
                        IconName::ChevronUp
                    } else {
                        IconName::ChevronDown
                    },
                    if open {
                        said::schedule_close()
                    } else {
                        said::schedule_open()
                    },
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.toggle_task(&chevron_id, cx);
                })),
            );
        let mut card = div()
            .id(group.clone())
            .group(group)
            .flex()
            .flex_col()
            .gap(space::S3)
            .px(space::S4)
            .py(space::S3)
            .rounded(radius::MD)
            .bg(theme.bg_surface)
            .child(head);
        if open {
            card = card.child(self.task_details(row, window, cx));
        }
        card
    }

    /// An opened task's details: its fields, its choices, whether its runs are put away, and
    /// its last runs.
    fn task_details(&self, row: &Row, _window: &Window, cx: &mut Context<Self>) -> Div {
        // Cloned: the theme's colors, read past `cx`.
        let theme = cx.theme().clone();
        let t = &row.known;
        let boxed = |field: &Entity<TextArea>| {
            div()
                .flex()
                .px(space::S3)
                .py(space::S2)
                .rounded(radius::SM)
                .bg(theme.bg_app)
                // A field is a shared handle, drawn where it is placed.
                .child(field.clone())
        };
        let model = self.model.read(cx);
        let folder = match t.folders.first() {
            Some(f) => f.file_name().map_or_else(
                || f.to_string_lossy().into_owned(),
                |n| n.to_string_lossy().into_owned(),
            ),
            None => said::schedule_folder_none().to_string(),
        };
        let view = t
            .pick
            .as_ref()
            .and_then(|p| model.connectors.iter().find(|c| c.config.id == p.connector));
        let (model_word, efforts) = match (t.pick.as_ref(), view) {
            (Some(p), Some(v)) => {
                let o = alpaa_engine::connect::Offering::of(v);
                // Copied: the efforts offered, a few words, past the offering's borrow.
                let efforts: Vec<String> =
                    o.efforts(&p.model).iter().map(|e| e.to_string()).collect();
                let level = o
                    .effort_in_force(&p.model, p.effort.as_deref())
                    .map(alpaa_engine::effort::level_name);
                (
                    o.label(&p.model, alpaa_engine::demo::word()),
                    level.filter(|_| !efforts.is_empty()),
                )
            }
            _ => (said::schedule_model_default().to_string(), None),
        };
        // The runs' ids and labels, the newest first, made while the model is read.
        let all_runs = schedules::runs_of(&model.list, &t.id);
        let older = all_runs.len().saturating_sub(RUNS_SHOWN);
        let runs: Vec<(String, String)> = all_runs
            .iter()
            .take(RUNS_SHOWN)
            .map(|m| {
                // What it does now, by the one rule of the tracks and the list.
                let label = match crate::composer::state_of(model, m) {
                    // Cloned: the button's own copy of the title.
                    State::AtRest => m.title.clone(),
                    // Allocated: the button's label, once per drawing.
                    state => format!("{}, {}", m.title, state.words()),
                };
                // Copied: the click names the conversation it opens.
                (m.id.clone(), label)
            })
            .collect();
        let menu_open = |c: Choice| {
            self.tasks
                .menu
                .as_ref()
                .is_some_and(|(id, w, _)| *id == t.id && *w == c)
        };
        let choice = |c: Choice, label: String, icon: IconName, cx: &mut Context<Self>| {
            // Owned: the handler names the task whose menu it opens.
            let id = t.id.clone();
            let tag = match c {
                Choice::When => "when",
                Choice::Folder => "folder",
                Choice::Model => "model",
                Choice::Effort => "effort",
                Choice::Mode => "mode",
            };
            let button = Button::new(
                // Allocated: the button's id, once per drawing.
                SharedString::from(format!("task-{tag}-{}", t.id)),
                label,
            )
            .small()
            .variant(ButtonVariant::Ghost)
            .icon(icon)
            .menu(menu_open(c))
            .on_click(
                cx.listener(move |this, _, window, cx| this.open_task_menu(&id, c, window, cx)),
            );
            div().flex().flex_col().flex_none().child(button).when_some(
                self.tasks
                    .menu
                    .as_ref()
                    .filter(|(id, w, _)| *id == t.id && *w == c),
                |d, (_, _, menu)| d.child(menu.render()),
            )
        };
        let mut choices = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(space::S2)
            .child(choice(
                Choice::When,
                said::schedule_when_presets().to_string(),
                IconName::Clock,
                cx,
            ))
            .child(choice(Choice::Folder, folder, IconName::FolderOpen, cx))
            .child(choice(Choice::Model, model_word, IconName::Sparkles, cx));
        if let Some(level) = efforts {
            choices = choices.child(choice(Choice::Effort, level, IconName::Gauge, cx));
        }
        if !t.folders.is_empty() {
            let mode = t.mode.map_or(said::schedule_mode_default(), s::mode_label);
            choices = choices.child(choice(
                Choice::Mode,
                mode.to_string(),
                IconName::Terminal,
                cx,
            ));
        }
        // Owned: the toggle's handler names its task.
        let (settle_id, settle) = (t.id.clone(), t.settle);
        let settle_row = div()
            .flex()
            .items_center()
            .gap(space::S3)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_scale(TextSize::Md)
                    .text_color(theme.text_muted)
                    .child(said::schedule_settle()),
            )
            .child(
                Button::new(
                    // Allocated: the button's id, once per drawing.
                    SharedString::from(format!("task-settle-{}", t.id)),
                    if settle {
                        said::schedule_settle_on()
                    } else {
                        said::schedule_settle_off()
                    },
                )
                .variant(if settle {
                    ButtonVariant::Primary
                } else {
                    ButtonVariant::Secondary
                })
                .small()
                .on_click(cx.listener(move |this, _, _, cx| {
                    let engine = &this.model.read(cx).engine;
                    engine.edit_schedule(&settle_id, Edit::Settle(!settle));
                })),
            );
        let mut list = div().flex().flex_col().gap(space::S1).child(
            div()
                .text_scale(TextSize::Sm)
                .text_color(theme.text_muted)
                .child(said::schedule_runs()),
        );
        if runs.is_empty() {
            list = list.child(
                div()
                    .text_scale(TextSize::Sm)
                    .text_color(theme.text_faint)
                    .child(said::schedule_no_runs()),
            );
        }
        for (conv, label) in runs {
            list = list.child(
                div().flex().child(
                    Button::new(
                        // Allocated: the button's id, once per drawing.
                        SharedString::from(format!("task-run-{conv}")),
                        label,
                    )
                    .ghost()
                    .small()
                    .icon(IconName::MessageSquare)
                    .on_click(cx.listener(move |_, _, _, cx| {
                        // Cloned: each click hands the event its own id.
                        cx.emit(SettingsEvent::Open(conv.clone()));
                    })),
                ),
            );
        }
        if older > 0 {
            list = list.child(
                div()
                    .text_scale(TextSize::Sm)
                    .text_color(theme.text_faint)
                    .child(said::schedule_older_runs().replace("{n}", &older.to_string())),
            );
        }
        let mut details = div()
            .flex()
            .flex_col()
            .gap(space::S2)
            .child(boxed(&row.name))
            .child(boxed(&row.when));
        if let Some(why) = &row.refused {
            details = details.child(
                super::wrapping(SharedString::from(why.clone()))
                    .text_scale(TextSize::Sm)
                    .text_color(theme.text_muted),
            );
        }
        details
            .child(boxed(&row.text))
            .child(choices)
            .child(settle_row)
            .child(list)
    }

    /// Opens the menu of task `id`'s choice `c` under its button; a choice made is set at once.
    fn open_task_menu(&mut self, id: &str, c: Choice, window: &mut Window, cx: &mut Context<Self>) {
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
                    entries.push(MenuEntry::Header(v.config.name.clone().into()));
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
