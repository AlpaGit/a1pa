//! The scheduled tasks as the page draws them: one card, a row per task (its name, when it runs
//! and its state, its actions on hover and on the keyboard's focus), the button that makes one
//! at its foot; with none, one row says what they are and makes the first. A task opened in
//! place shows its three fields, then a row per choice (folder, model, effort, mode) with its
//! menu on the right, its switch for the settled runs, and its last runs.

use alpaa_engine::schedules::{self, Edit, said};
use alpaa_engine::subchats::track::State;
use alpaa_ui::{
    ActiveTheme, Button, ButtonVariant, IconButton, IconName, OneLine, StyledExt, TextSize, space,
};
use gpui::{
    AnyElement, Context, Div, Entity, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, div, prelude::FluentBuilder,
};

use super::{Choice, RUNS_SHOWN, Row};
use crate::settings::{Settings, SettingsEvent, rows};
use crate::strings as s;

impl Settings {
    /// The section's card: each task's row (opened in place for its details), then the button
    /// that makes one; with none, one row that says what they are, with that button.
    pub(in crate::settings) fn render_tasks(&self, cx: &mut Context<Self>) -> Div {
        let new = |variant: ButtonVariant, cx: &mut Context<Self>| {
            Button::new("schedule-new", said::schedule_new())
                .variant(variant)
                .small()
                .icon(IconName::Plus)
                .on_click(cx.listener(|this, _, window, cx| {
                    let model = this.model.read(cx);
                    let made = model.engine.new_schedule(model.current.as_deref());
                    this.show_made_task(made, window, cx);
                }))
        };
        if self.tasks.rows.is_empty() {
            let button = new(ButtonVariant::Secondary, cx);
            let row = rows::row(
                s::schedules_none(),
                Some(said::schedules_empty()),
                button,
                cx,
            );
            // Allocated: the card's one row, once per frame.
            return rows::card(
                Some(said::schedules_tasks()),
                vec![row.into_any_element()],
                cx,
            );
        }
        // Allocated: a row per task and the button's, once per frame.
        let mut parts: Vec<AnyElement> = Vec::with_capacity(self.tasks.rows.len() + 1);
        for row in &self.tasks.rows {
            parts.push(self.task_row(row, cx).into_any_element());
        }
        // The button's icon in line with the rows' words (its own inset, `S3`, after `S1`), as far
        // from the card's foot as a row's words are.
        parts.push(
            div()
                .px(space::S1)
                .pb(space::S3)
                .flex()
                .child(new(ButtonVariant::Ghost, cx))
                .into_any_element(),
        );
        rows::card(Some(said::schedules_tasks()), parts, cx)
    }

    /// A task's row: its name and line, its actions; opened, its details under them, measured
    /// for the page to bring it into view.
    fn task_row(&self, row: &Row, cx: &mut Context<Self>) -> Div {
        let text = cx.theme().text;
        let t = &row.known;
        let open = self.tasks.open.as_deref() == Some(t.id.as_str());
        let model = self.model.read(cx);
        let owner = schedules::owner_of(t, &model.list, s::untitled());
        let line = said::line(t, owner);
        let can_run = !t.text.trim().is_empty() && owner != said::Owner::Gone;
        // An agent's task: the conversation that scheduled it opens from its row, while it is
        // there. Owned: its handler names it.
        let by = match owner {
            said::Owner::Chat(_) => t.by.clone(),
            _ => None,
        };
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
        let run = IconButton::new(id_of("run"), IconName::Play, said::schedule_run_now())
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
            }));
        let (pause_icon, pause_label) = match paused {
            true => (IconName::Play, said::schedule_resume()),
            false => (IconName::Pause, said::schedule_pause()),
        };
        let pause = IconButton::new(id_of("pause"), pause_icon, pause_label)
            .reveal_on_hover(group.clone())
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.keep_tasks_with_when(cx);
                let engine = &this.model.read(cx).engine;
                engine.edit_schedule(&pause_id, Edit::Paused(!paused));
            }));
        let remove = IconButton::new(id_of("remove"), IconName::Trash, said::schedule_remove())
            .reveal_on_hover(group.clone())
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.keep_tasks_with_when(cx);
                // Cloned: each click hands the event its own id.
                cx.emit(SettingsEvent::RemoveSchedule(remove_id.clone()));
            }));
        let owner_button = by.map(|by| {
            IconButton::new(
                id_of("owner"),
                IconName::MessageSquare,
                said::schedule_open_owner(),
            )
            .reveal_on_hover(group.clone())
            .on_click(cx.listener(move |_, _, _, cx| {
                cx.stop_propagation();
                // Cloned: each click hands the event its own id.
                cx.emit(SettingsEvent::Open(by.clone()));
            }))
        });
        let (chevron, chevron_label) = match open {
            true => (IconName::ChevronUp, said::schedule_close()),
            false => (IconName::ChevronDown, said::schedule_open()),
        };
        // Opens and closes it from the keyboard too (Tab, then Enter).
        let toggle = IconButton::new(id_of("open"), chevron, chevron_label).on_click(cx.listener(
            move |this, _, _, cx| {
                cx.stop_propagation();
                this.toggle_task(&chevron_id, cx);
            },
        ));
        let head = div()
            .id(id_of("head"))
            .w_full()
            .px(space::S4)
            .py(space::S3)
            .flex()
            .flex_col()
            .gap(space::S1)
            .cursor_pointer()
            .on_click(cx.listener(move |this, _, _, cx| this.toggle_task(&open_id, cx)))
            .child(
                div()
                    .w_full()
                    .min_h(alpaa_ui::size::CONTROL_SM)
                    .flex()
                    .items_center()
                    .gap(space::S1)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .text_scale(TextSize::Md)
                            .text_color(text)
                            // Cloned: the row's own copy of the name.
                            .child(OneLine::new(t.name.clone())),
                    )
                    .children(owner_button)
                    .child(run)
                    .child(pause)
                    .child(remove)
                    .child(toggle),
            )
            .child(rows::hint_line(line.into(), cx));
        let task = div()
            .id(group.clone())
            .group(group)
            .flex()
            .flex_col()
            .child(head);
        if !open {
            return div().child(task);
        }
        let task = task.child(self.task_details(row, cx));
        // Measured once the palette's setting is done with (its row is measured meanwhile:
        // `tagged`, where Tab goes on from).
        match self.reveal_target.is_none() {
            true => rows::measured(div().child(task), &self.open_bounds),
            false => div().child(task),
        }
    }

    /// An opened task's details: its three fields, a row per choice, whether its runs are put
    /// away, and its last runs.
    fn task_details(&self, row: &Row, cx: &mut Context<Self>) -> Div {
        // Copied: the colors the details need (`Hsla` is `Copy`).
        let (muted, faint) = (cx.theme().text_muted, cx.theme().text_faint);
        let t = &row.known;
        // A field is a shared handle (a count), drawn where it is placed.
        let field = |f: &Entity<alpaa_ui::TextArea>, cx: &Context<Self>| rows::field(f.clone(), cx);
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
        let (model_word, effort) = match (t.pick.as_ref(), view) {
            (Some(p), Some(v)) => {
                let o = alpaa_engine::connect::Offering::of(v);
                let offered = !o.efforts(&p.model).is_empty();
                let level = o
                    .effort_in_force(&p.model, p.effort.as_deref())
                    .map(alpaa_engine::effort::level_name);
                (
                    o.label(&p.model, alpaa_engine::demo::word()),
                    level.filter(|_| offered),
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
        let mut fields = div()
            .px(space::S4)
            .pb(space::S2)
            .flex()
            .flex_col()
            .gap(space::S2)
            .child(field(&row.name, cx))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(space::S2)
                    .child(field(&row.when, cx).flex_1().min_w_0())
                    .child(self.task_choice(
                        t,
                        Choice::When,
                        said::schedule_when_presets().into(),
                        cx,
                    )),
            );
        if let Some(why) = &row.refused {
            fields = fields.child(
                // Copied: the line owns its words, once per drawing.
                super::super::wrapping(SharedString::from(why.clone()))
                    .text_scale(TextSize::Sm)
                    .text_color(muted),
            );
        }
        fields = fields.child(field(&row.text, cx));
        let choice_row = |title: &'static str, c: Choice, value: String, cx: &mut Context<Self>| {
            let control = self.task_choice(t, c, value.into(), cx);
            rows::row(title, None, control, cx)
        };
        let mut details = div()
            .flex()
            .flex_col()
            .child(fields)
            .child(choice_row(s::schedule_folder(), Choice::Folder, folder, cx))
            .child(choice_row(
                s::schedule_model(),
                Choice::Model,
                model_word,
                cx,
            ));
        if let Some(level) = effort {
            details = details.child(choice_row(s::schedule_effort(), Choice::Effort, level, cx));
        }
        if !t.folders.is_empty() {
            let mode = s::mode_label(alpaa_core::Mode::Full);
            details = details.child(choice_row(
                s::schedule_mode(),
                Choice::Mode,
                mode.to_string(),
                cx,
            ));
        }
        // Owned: the switch's handler names its task.
        let (settle_id, settle) = (t.id.clone(), t.settle);
        let settle_switch = alpaa_ui::Switch::new(
            // Allocated: the switch's id, once per drawing.
            SharedString::from(format!("task-settle-{}", t.id)),
            settle,
        )
        .on_toggle(cx.listener(move |this, _: &bool, _, cx| {
            let engine = &this.model.read(cx).engine;
            engine.edit_schedule(&settle_id, Edit::Settle(!settle));
        }));
        details = details.child(rows::row(said::schedule_settle(), None, settle_switch, cx));
        let mut list = div()
            .px(space::S4)
            .pt(space::S1)
            .pb(space::S3)
            .flex()
            .flex_col()
            .gap(space::S1)
            .child(
                div()
                    .text_scale(TextSize::Sm)
                    .text_color(muted)
                    .child(said::schedule_runs()),
            );
        if runs.is_empty() {
            list = list.child(
                div()
                    .text_scale(TextSize::Sm)
                    .text_color(faint)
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
                    .text_color(faint)
                    // Allocated: the line's words, once per drawing.
                    .child(said::schedule_older_runs().replace("{n}", &older.to_string())),
            );
        }
        details.child(list)
    }

    /// The button of task `t`'s choice `c`, saying `value`, its menu under it while open.
    fn task_choice(
        &self,
        t: &alpaa_engine::schedules::Schedule,
        c: Choice,
        value: SharedString,
        cx: &mut Context<Self>,
    ) -> Div {
        let open = self
            .tasks
            .menu
            .as_ref()
            .filter(|(id, w, _)| *id == t.id && *w == c);
        // Owned: the handler names the task whose menu it opens.
        let id = t.id.clone();
        let tag = match c {
            Choice::When => "when",
            Choice::Folder => "folder",
            Choice::Model => "model",
            Choice::Effort => "effort",
            Choice::Mode => "mode",
        };
        // The usual times beside their field, quiet with their clock; the other choices as the
        // rows' dropdowns are.
        let button = Button::new(
            // Allocated: the button's id, once per drawing.
            SharedString::from(format!("task-{tag}-{}", t.id)),
            value,
        )
        .small()
        .menu(open.is_some())
        .on_click(cx.listener(move |this, _, window, cx| this.open_task_menu(&id, c, window, cx)));
        let button = match c {
            Choice::When => button.variant(ButtonVariant::Ghost).icon(IconName::Clock),
            _ => button.variant(ButtonVariant::Secondary),
        };
        div()
            .flex()
            .flex_col()
            .flex_none()
            .items_end()
            .child(button)
            .when_some(open, |d, (_, _, menu)| d.child(menu.render()))
    }
}
