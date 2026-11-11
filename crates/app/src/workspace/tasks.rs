//! Scheduled tasks in the window (`alpaa_engine::schedules`): what the palette, `/schedule` and
//! the settings' rows ask of them. Removing one undoes from the notice; a run started now is said
//! in a line; a task made from the palette opens in place in the settings.

use alpaa_engine::schedules::{Edit, said};
use alpaa_engine::setting_list::Setting;
use gpui::{Context, Window};

use super::Workspace;
use super::undoable::Undoable;
use crate::palette::TaskDoes;

impl Workspace {
    /// The palette's gesture on the tasks.
    pub(super) fn task_gesture(
        &mut self,
        does: &TaskDoes,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match does {
            TaskDoes::New => self.new_task(window, cx),
            TaskDoes::Edit(id) => {
                self.show_setting(Setting::Schedules, window, cx);
                self.settings
                    .update(cx, |s, cx| s.open_task(id, window, cx));
            }
            TaskDoes::Run(id) => self.run_task(id, cx),
            TaskDoes::Pause(id, on) => {
                self.model
                    .read(cx)
                    .engine
                    .edit_schedule(id, Edit::Paused(*on));
            }
            TaskDoes::Remove(id) => self.remove_schedule(id, cx),
        }
    }

    /// A new task, set up from the conversation shown, opened in place in the settings.
    pub(super) fn new_task(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let model = self.model.read(cx);
        let made = model.engine.new_schedule(model.current.as_deref());
        self.show_setting(Setting::Schedules, window, cx);
        self.settings
            .update(cx, |s, cx| s.show_made_task(made, window, cx));
    }

    /// Runs task `id` now: said in a line with its conversation's title.
    pub(super) fn run_task(&mut self, id: &str, cx: &mut Context<Self>) {
        let run = self.model.read(cx).engine.run_schedule(id);
        if let Some(run) = run {
            self.started_task(&run.title, cx);
        }
    }

    /// A run of a task started now, titled `title`: said in a line.
    pub(super) fn started_task(&mut self, title: &str, cx: &mut Context<Self>) {
        // Allocated: the line, once per run started.
        let line = said::schedule_started().replace("{title}", title);
        self.notify(&line, None, cx);
    }

    /// Removes task `id` at once; the notice can put it back at its place.
    pub(super) fn remove_schedule(&mut self, id: &str, cx: &mut Context<Self>) {
        let removed = self.model.read(cx).engine.remove_schedule(id);
        if let Some((at, schedule)) = removed {
            let undo = Undoable::Schedule {
                at,
                schedule: Box::new(schedule),
            };
            self.notify(said::schedule_removed(), Some(undo), cx);
        }
    }

    /// `/schedule <when> <instruction>`: a task set up from the conversation shown. Alone, the
    /// settings open on the tasks; words that set nothing go back to the field, and why says so
    /// in a line.
    pub(super) fn slash_schedule(
        &mut self,
        words: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if words.trim().is_empty() {
            self.show_setting(Setting::Schedules, window, cx);
            return;
        }
        let model = self.model.read(cx);
        match model.engine.schedule_words(model.current.as_deref(), words) {
            Ok(s) => {
                // Allocated: the line, once per task set.
                let line = said::schedule_set()
                    .replace("{name}", &s.name)
                    .replace("{when}", &said::every(&s));
                self.notify(&line, None, cx);
            }
            Err(why) => {
                // Allocated: the command and its words, back in the field to be fixed.
                let back = format!("/{} {words}", alpaa_engine::slash::Cmd::Schedule.name());
                self.composer
                    .update(cx, |c, cx| c.type_text(back.trim_end(), window, cx));
                self.notify(&why, None, cx);
            }
        }
    }
}
