//! Settings > Scheduled tasks and wake-ups (`alpaa_engine::schedules`, `alpaa_engine::wake`): the
//! tasks' card, then every conversation's wake-ups in theirs (`wakes`). Each task a row, its name, when it
//! runs and its state in one line, its actions on hover and on the keyboard's focus (run now,
//! pause or resume, remove with Undo); opened in place, its fields (name, when, instruction, kept
//! as typed), where its runs work and on what (a folder, a model and its effort, a mode), whether
//! each run goes with the settled ones, and its last runs, each opening its conversation. With
//! none, one row says what they are and makes one. The rows as drawn are in `view`, the menus of
//! a task's choices in `menus`; here, the fields kept as typed and the engine's list followed.

mod menus;
mod view;
mod wakes;

use std::sync::Arc;

use alpaa_engine::schedules::{Edit, Schedule, said};
use alpaa_ui::{PointerMenu, TextArea, TextAreaEvent, TextSize};
use gpui::{AppContext, Context, Entity, Subscription, Task, Window};

use super::Settings;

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
        self.reveal_row();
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
        self.reveal_row();
        if let Some(row) = self.tasks.rows.iter().find(|r| r.known.id == id) {
            // After this update: a palette closing gives the focus back where it was first.
            // Shared: the field's handle, kept by the deferred call.
            let field = row.name.clone();
            window.defer(cx, move |window, cx| field.read(cx).focus(window));
        }
        cx.notify();
    }
}
