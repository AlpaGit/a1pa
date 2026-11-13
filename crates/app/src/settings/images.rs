//! The "Image model" setting (`alpaa_engine::image_gen::ordered`): who makes the images an agent
//! asks for, a row of the background tasks' card. Shown while a connector makes them: one is
//! named on the row's right, where the other rows have their control; two or more come in the
//! order a1pa asks them, under the row, each moved up or down in one click, the row's choice
//! saying the state: "Automatic" (the default: the conversation's own connector first, then the
//! connectors' order) and "My order" (the list as it stands, whatever the conversation). Each
//! connector is named with its provider ("OpenAI (API key)": `providers::titled`).

use alpaa_engine::config::Config;
use alpaa_engine::image_gen::{self, said};
use alpaa_engine::providers::titled;
use alpaa_engine::setting_list::Setting;
use alpaa_ui::{
    ActiveTheme, ButtonSize, IconButton, IconName, OneLine, Segmented, StyledExt, TextSize, radius,
    size, space,
};
use gpui::{AnyElement, Context, Div, IntoElement, ParentElement, SharedString, Styled, div};

use super::{Settings, rows};
use crate::strings as s;

impl Settings {
    /// The row of the image model, and the list of its makers under it when there are several:
    /// nothing while no connector makes images.
    pub(super) fn render_image_model(
        &self,
        cfg: &Config,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        // Owned: each row's id and name outlive the settings read.
        let makers: Vec<(String, SharedString)> = image_gen::ordered(cfg)
            .iter()
            .map(|c| (c.id.clone(), SharedString::from(titled(c).into_owned())))
            .collect();
        if let [(_, name)] = makers.as_slice() {
            // The one connector, named where the other rows have their control: a value, as
            // there is nothing to choose.
            let value = div()
                .text_scale(TextSize::Sm)
                .text_color(cx.theme().text_muted)
                // A shared string: a count, not a copy. Whole: a connector's name is short, and
                // a line cut by its room is laid out at no width beside a title.
                .child(name.clone());
            let row = rows::row(
                said::image_model(),
                Some(said::image_model_only()),
                value,
                cx,
            );
            // Allocated: the card's one row for it, once per drawing.
            return vec![self.tagged(Setting::ImageModel, row).into_any_element()];
        }
        if makers.is_empty() {
            return Vec::new();
        }
        let auto = !image_gen::chosen(cfg);
        // "My order" from automatic: the order as it stands, written as the user's.
        // Owned: the choice keeps the order it writes.
        let mine: Vec<String> = if auto {
            makers.iter().map(|(id, _)| id.clone()).collect()
        } else {
            cfg.image_order.clone()
        };
        let choice = Segmented::new(
            "image-model",
            // Allocated: the segment's two words, once per drawing.
            vec![
                said::image_model_auto().into(),
                alpaa_engine::rotation::said::switch_my_order().into(),
            ],
            usize::from(!auto),
        )
        .on_pick(cx.listener(move |this, k: &usize, _, cx| {
            // Cloned: each choice hands the settings its own order (empty: automatic).
            let order = if *k == 0 { Vec::new() } else { mine.clone() };
            this.model.read(cx).engine.set_image_order(order);
            cx.notify();
        }));
        // Copied: the two colors the list needs (`Hsla` is `Copy`).
        let (bg, text) = (cx.theme().bg_app, cx.theme().text);
        let last = makers.len() - 1;
        let mut list = div().flex().flex_col().gap(space::S1);
        for (at, (id, name)) in makers.into_iter().enumerate() {
            list = list.child(
                div()
                    .flex()
                    .items_center()
                    .gap(space::S3)
                    .min_h(size::CONTROL_MD)
                    .pl(space::S3)
                    .pr(space::S1)
                    .rounded(radius::SM)
                    // On the card's surface, the list on the page's background.
                    .bg(bg)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_scale(TextSize::Md)
                            .text_color(text)
                            .child(OneLine::new(name)),
                    )
                    .child(self.image_moves(&id, at, last, cx)),
            );
        }
        let row = rows::row(
            said::image_model(),
            Some(said::image_model_body()),
            choice,
            cx,
        );
        // Allocated: the row and its list, once per drawing.
        vec![
            self.tagged(Setting::ImageModel, row).into_any_element(),
            rows::under(list).into_any_element(),
        ]
    }

    /// Up and down in the order: one place each click (never past the ends, where the button is
    /// off); the first move sets the order from the automatic one.
    fn image_moves(&self, id: &str, at: usize, last: usize, cx: &mut Context<Self>) -> Div {
        let step = |by: isize, icon: IconName, label: &'static str, off: bool| {
            // Owned: the handler names the connector it moves.
            let connector = id.to_string();
            IconButton::new(
                // Allocated: the button's id, once per drawing.
                SharedString::from(format!("image-move-{by}-{id}")),
                icon,
                label,
            )
            .size(ButtonSize::Sm)
            .disabled(off)
            .on_click(cx.listener(move |this, _, _, cx| {
                let engine = &this.model.read(cx).engine;
                engine.set_image_order(image_gen::moved(&engine.config(), &connector, by));
                cx.notify();
            }))
        };
        div()
            .flex()
            .flex_none()
            .gap(space::S1)
            .child(step(-1, IconName::ArrowUp, s::switch_move_up(), at == 0))
            .child(step(
                1,
                IconName::ArrowDown,
                s::switch_move_down(),
                at == last,
            ))
    }
}
