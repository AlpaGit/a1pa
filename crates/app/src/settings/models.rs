//! The models hidden from the picker (`alpaa_engine::picks`): each one with its connector, and
//! the button that shows it again; the section is there only while one is hidden. And the model
//! that writes commit messages: automatic (a middle model), or one the user picks.

use alpaa_core::Pick;
use alpaa_engine::picks::{ordered, split_key};
use alpaa_ui::{
    ActiveTheme, Button, ButtonVariant, OneLine, StyledExt, TextSize, radius, size, space,
};
use gpui::{Context, Div, ParentElement, SharedString, Styled, div};

use super::Settings;
use crate::connect::model_label;
use crate::strings as s;

impl Settings {
    /// The model of commit messages: automatic first, then each connector's models.
    pub(super) fn render_commit_model(&self, cx: &mut Context<Self>) -> Option<Div> {
        let chosen = self.model.read(cx).engine.config().commit_model;
        self.render_model_choice(
            [
                s::commit_model(),
                s::commit_model_body(),
                s::commit_model_auto(),
            ],
            "commit-model",
            chosen,
            |c, pick| c.commit_model = pick,
            cx,
        )
    }

    /// The model that reviews goals: automatic first (a middle model), then each connector's.
    pub(super) fn render_goal_judge(&self, cx: &mut Context<Self>) -> Option<Div> {
        let chosen = self.model.read(cx).engine.config().goal_judge;
        self.render_model_choice(
            [s::goal_judge(), s::goal_judge_body(), s::goal_judge_auto()],
            "goal-judge",
            chosen,
            |c, pick| c.goal_judge = pick,
            cx,
        )
    }

    /// The model that reviews a turn's work: automatic first (the conversation's own), then each
    /// connector's.
    pub(super) fn render_review_model(&self, cx: &mut Context<Self>) -> Option<Div> {
        let chosen = self.model.read(cx).engine.config().review_model;
        self.render_model_choice(
            [
                s::review_model(),
                s::review_model_body(),
                s::review_model_auto(),
            ],
            "review-model",
            chosen,
            |c, pick| c.review_model = pick,
            cx,
        )
    }

    /// A section that picks one model for a side task: its title, what it says and its
    /// automatic choice (`words`), the ids' head (`key`), the choice now, and how to keep one.
    fn render_model_choice(
        &self,
        words: [&'static str; 3],
        key: &'static str,
        chosen: Option<Pick>,
        set: fn(&mut alpaa_engine::config::Config, Option<Pick>),
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let theme = cx.theme().clone();
        let model = self.model.read(cx);
        if model.connectors.is_empty() {
            return None;
        }
        let cfg = model.engine.config();
        let [title, body, auto] = words;
        let choice = |id: SharedString, label: String, pick: Option<Pick>| {
            let on = chosen == pick;
            Button::new(id, label)
                .variant(if on {
                    ButtonVariant::Secondary
                } else {
                    ButtonVariant::Ghost
                })
                .small()
                .on_click(cx.listener(move |this, _, _, cx| {
                    let engine = this.model.read(cx).engine.clone();
                    // Cloned: each click hands the config its own pick.
                    let pick = pick.clone();
                    engine.set_config(move |c| set(c, pick));
                    cx.notify();
                }))
        };
        let mut section = Self::section(title, cx)
            .child(
                super::wrapping(body)
                    .text_scale(TextSize::Md)
                    .text_color(theme.text_muted),
            )
            .child(div().flex().child(choice(
                // Allocated: the button's id, once per drawing.
                SharedString::from(format!("{key}-auto")),
                auto.to_string(),
                None,
            )));
        for c in &model.connectors {
            let id = c.config.id.clone();
            // Every model its account told it offers, as the picker lists them.
            let o = alpaa_engine::connect::Offering::of(c);
            let models = o.models();
            let row = ordered(&id, &models, &cfg).into_iter().map(|m| {
                let pick = Pick {
                    connector: id.clone(),
                    model: m.to_string(),
                    effort: None,
                    speed: None,
                };
                choice(
                    SharedString::from(format!("{key}-{id}/{m}")),
                    o.label(m, s::demo()),
                    Some(pick),
                )
            });
            section = section.child(
                div()
                    .flex()
                    .flex_col()
                    .gap(space::S1)
                    .child(
                        div()
                            .text_scale(TextSize::Xs)
                            .text_color(theme.text_faint)
                            .child(c.config.name.clone()),
                    )
                    .child(div().flex().flex_wrap().gap(space::S2).children(row)),
            );
        }
        Some(section)
    }

    pub(super) fn render_hidden(&self, cx: &mut Context<Self>) -> Option<Div> {
        let theme = cx.theme().clone();
        let model = self.model.read(cx);
        let hidden = model.engine.config().hidden_models;
        if hidden.is_empty() {
            return None;
        }
        let name_of = |id: &str| {
            model
                .connectors
                .iter()
                .find(|c| c.config.id == id)
                .map(|c| c.config.name.clone())
                .unwrap_or_else(|| id.to_string())
        };
        let rows: Vec<(String, String, String)> = hidden
            .iter()
            .filter_map(|k| split_key(k))
            .map(|(c, m)| (c.to_string(), m.to_string(), name_of(c)))
            .collect();
        let mut section = Self::section(s::hidden_models(), cx).child(
            super::wrapping(s::hidden_models_body())
                .text_scale(TextSize::Md)
                .text_color(theme.text_muted),
        );
        for (connector, m, account) in rows {
            let id = SharedString::from(format!("show-model-{connector}/{m}"));
            section =
                section.child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(space::S3)
                        .min_h(size::CONTROL_MD)
                        .px(space::S4)
                        .py(space::S2)
                        .rounded(radius::MD)
                        .bg(theme.bg_surface)
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .min_w_0()
                                .child(
                                    div()
                                        .text_scale(TextSize::Md)
                                        .text_color(theme.text)
                                        .child(OneLine::new(model_label(&m))),
                                )
                                .child(
                                    div()
                                        .text_scale(TextSize::Xs)
                                        .text_color(theme.text_faint)
                                        .child(OneLine::new(account)),
                                ),
                        )
                        .child(Button::new(id, s::show_model()).ghost().small().on_click(
                            cx.listener(move |this, _, _, cx| {
                                let engine = this.model.read(cx).engine.clone();
                                engine.hide_model(&connector, &m, false);
                                cx.notify();
                            }),
                        )),
                );
        }
        Some(section)
    }
}
