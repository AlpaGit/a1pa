//! The models of the background tasks, one row each in their card: the model that writes commit
//! messages, the one that reviews goals and the one that reviews a turn's work, each automatic
//! or one the user picks in a dropdown grouped by connector; and who makes images (`images`).
//! Then the models hidden from the picker (`alpaa_engine::picks`): each one with its connector,
//! and the button that shows it again; the card is there only while one is hidden.

use alpaa_core::Pick;
use alpaa_engine::config::Config;
use alpaa_engine::picks::{ordered, split_key};
use alpaa_engine::setting_list::Setting;
use alpaa_ui::{Button, Dropdown, MenuEntry, MenuItem, size};
use gpui::{AnyElement, Context, Div, IntoElement, ParentElement, SharedString};

use super::{Settings, rows};
use crate::connect::model_label;
use crate::strings as s;

/// A background task's model: its words (title, hint, automatic choice), the dropdown's id, the
/// choice now, and how the settings keep one.
struct Task {
    /// The setting it is, for the palette that brings its row into view.
    setting: Setting,
    words: [&'static str; 3],
    id: &'static str,
    chosen: Option<Pick>,
    set: fn(&mut alpaa_engine::config::Config, Option<Pick>),
}

impl Settings {
    /// The background tasks' card: commit messages, goals, reviews, images. None without a
    /// connector (no model to pick, nothing that runs).
    pub(super) fn render_background_models(
        &self,
        cfg: &Config,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        if self.model.read(cx).connectors.is_empty() {
            return None;
        }
        // Cloned, each task's choice: its menu's closure keeps it past the frame's copy of the
        // settings (a pick, a few words; the settings whole are no longer copied for it).
        let tasks = [
            Task {
                setting: Setting::CommitModel,
                words: [
                    s::commit_model(),
                    s::commit_model_body(),
                    s::commit_model_auto(),
                ],
                id: "commit-model",
                chosen: cfg.commit_model.clone(),
                set: |c, pick| c.commit_model = pick,
            },
            Task {
                setting: Setting::GoalJudge,
                words: [s::goal_judge(), s::goal_judge_body(), s::goal_judge_auto()],
                id: "goal-judge",
                chosen: cfg.goal_judge.clone(),
                set: |c, pick| c.goal_judge = pick,
            },
            Task {
                setting: Setting::ReviewModel,
                words: [
                    s::review_model(),
                    s::review_model_body(),
                    s::review_model_auto(),
                ],
                id: "review-model",
                chosen: cfg.review_model.clone(),
                set: |c, pick| c.review_model = pick,
            },
        ];
        // Allocated: the card's rows, a handful per frame.
        let mut parts: Vec<AnyElement> = tasks
            .into_iter()
            .map(|t| self.background_row(t, cx).into_any_element())
            .collect();
        parts.extend(self.render_image_model(cfg, cx));
        Some(rows::card(Some(s::background_models()), parts, cx))
    }

    /// A background task's row: its words, and the dropdown of its model.
    fn background_row(&self, task: Task, cx: &mut Context<Self>) -> Div {
        let model = self.model.read(cx);
        let [title, hint, auto] = task.words;
        // The model and the account that runs it; a connector gone since: automatic, as the
        // task then runs.
        let value: SharedString = match &task.chosen {
            None => auto.into(),
            Some(pick) => match model
                .connectors
                .iter()
                .find(|c| c.config.id == pick.connector)
            {
                // Allocated: the value's words, once per drawing.
                Some(c) => format!(
                    "{}, {}",
                    alpaa_engine::connect::Offering::of(c).label(&pick.model, s::demo()),
                    alpaa_engine::providers::titled(&c.config)
                )
                .into(),
                None => auto.into(),
            },
        };
        let weak = cx.entity().downgrade();
        // Moved out: the menu's closure owns the choice and the setter.
        let (chosen, set) = (task.chosen, task.set);
        let dropdown = Dropdown::new(task.id, value)
            // At most half the row: its title keeps the rest, the value is cut first.
            .max_width(rows::column() / 2.)
            .menu_width(size::PICKER_WIDTH)
            .menu_height(size::PALETTE_HEIGHT)
            .entries(move |_, cx| {
                let Some(this) = weak.upgrade() else {
                    return Vec::new();
                };
                let model = this.read(cx).model.read(cx);
                let cfg = model.engine.config();
                // Allocated: the menu's entries, once each time it opens.
                let mut entries = Vec::new();
                let item = |label: SharedString, pick: Option<Pick>| {
                    // A weak handle per item (a count): each item's handler owns one.
                    let weak = weak.clone();
                    let on = chosen == pick;
                    MenuEntry::Item(MenuItem::new(label).checked(on).on_select(move |_, cx| {
                        // Cloned: each choice hands the settings its own pick.
                        let pick = pick.clone();
                        let _ = weak.update(cx, |this, cx| {
                            this.model.read(cx).engine.set_config(move |c| set(c, pick));
                            cx.notify();
                        });
                    }))
                };
                entries.push(item(auto.into(), None));
                for c in &model.connectors {
                    // Every model its account told it offers, as the picker lists them.
                    let o = alpaa_engine::connect::Offering::of(c);
                    let models = o.models();
                    let names = ordered(&c.config.id, &models, &cfg);
                    if names.is_empty() {
                        continue;
                    }
                    // Owned: the header's words, once each time the menu opens.
                    let header = alpaa_engine::providers::titled(&c.config).into_owned();
                    entries.push(MenuEntry::Header(header.into()));
                    for m in names {
                        // Owned: each item keeps the pick it sets.
                        let pick = Pick {
                            connector: c.config.id.clone(),
                            model: m.to_string(),
                            effort: None,
                            speed: None,
                        };
                        entries.push(item(o.label(m, s::demo()).into(), Some(pick)));
                    }
                }
                entries
            });
        self.tagged(task.setting, rows::row(title, Some(hint), dropdown, cx))
    }

    pub(super) fn render_hidden(&self, cfg: &Config, cx: &mut Context<Self>) -> Option<Div> {
        let model = self.model.read(cx);
        let hidden = &cfg.hidden_models;
        // The connector named with its provider, as everywhere on the page; a model of a connector
        // removed since hides nothing, and shows no row.
        let name_of = |id: &str| {
            model
                .connectors
                .iter()
                .find(|c| c.config.id == id)
                .map(|c| alpaa_engine::providers::titled(&c.config).into_owned())
        };
        // Owned: each row's connector, model and account outlive the settings read.
        let found: Vec<(String, String, String)> = hidden
            .iter()
            .filter_map(|k| split_key(k))
            .filter_map(|(c, m)| Some((c.to_string(), m.to_string(), name_of(c)?)))
            .collect();
        if found.is_empty() {
            return None;
        }
        let mut parts = Vec::with_capacity(found.len());
        for (connector, m, account) in found {
            // Allocated: the button's id and the row's words, once per drawing.
            let id = SharedString::from(format!("show-model-{connector}/{m}"));
            let label = model_label(&m);
            let show = Button::new(id, s::show_model())
                .ghost()
                .small()
                .on_click(cx.listener(move |this, _, _, cx| {
                    // A share of the engine (a count), past the model's borrow.
                    let engine = std::sync::Arc::clone(&this.model.read(cx).engine);
                    engine.hide_model(&connector, &m, false);
                    cx.notify();
                }));
            parts.push(
                rows::row_owned(label.into(), Some(account.into()), show, cx).into_any_element(),
            );
        }
        let note = rows::note(s::hidden_models_body(), cx);
        Some(rows::card(Some(s::hidden_models()), parts, cx).child(note))
    }
}
