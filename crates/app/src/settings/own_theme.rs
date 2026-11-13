//! A theme of one's own: two colors, the background and the accent, from which the engine makes
//! every token so that it reads (`alpaa_engine::palette::own`, the terminal's too). Its two
//! fields show under the theme's choices once it is chosen; six digits apply as they are typed,
//! three wait for Enter or for the field to be left, as the signature's own color does. A
//! background that had to move for its text to read says so under them, with what it became.

use std::sync::Arc;

use alpaa_engine::config::{Config, ThemeChoice};
use alpaa_engine::palette::FIRST;
use alpaa_engine::palette::signature::parse_hex;
use alpaa_ui::{
    ActiveTheme, StyledExt, TextArea, TextAreaEvent, TextSize, ThemeMode, radius, size, space,
};
use gpui::{
    AppContext, Context, Div, Entity, ParentElement, Styled, Subscription, Window, div,
    prelude::FluentBuilder,
};

use super::Settings;
use crate::model::Model;
use crate::strings as s;

/// The background's field and the accent's.
pub(super) struct ThemeFields {
    pub background: Entity<TextArea>,
    pub accent: Entity<TextArea>,
}

impl ThemeFields {
    pub(super) fn new(
        model: &Entity<Model>,
        window: &mut Window,
        cx: &mut Context<Settings>,
    ) -> (ThemeFields, Vec<Subscription>) {
        let field = |cx: &mut Context<Settings>, window: &mut Window| {
            cx.new(|cx| {
                TextArea::new(window, cx)
                    .placeholder(alpaa_engine::palette::signature::names::own_placeholder())
                    .text_size(TextSize::Sm)
                    .max_lines(1)
                    .submit_on_enter(true)
            })
        };
        let fields = ThemeFields {
            background: field(cx, window),
            accent: field(cx, window),
        };
        fields.show(model, cx);
        // Each field applies the theme once both hold a color.
        let typed = |cx: &mut Context<Settings>, field: &Entity<TextArea>| {
            cx.subscribe(
                field,
                |this: &mut Settings, field, ev: &TextAreaEvent, cx| {
                    let text = field.read(cx).text();
                    let whole = text.trim().trim_start_matches('#').len() == 6;
                    let apply = match ev {
                        TextAreaEvent::Changed => whole,
                        TextAreaEvent::Submit | TextAreaEvent::Blurred => true,
                        _ => false,
                    };
                    if apply {
                        this.apply_own_theme(cx);
                    }
                    // Left with what is not a color: the colors in use come back.
                    if matches!(ev, TextAreaEvent::Blurred) {
                        this.own_theme.show(&this.model, cx);
                    }
                },
            )
        };
        // Kept by the settings page: its two subscriptions.
        let subs = vec![typed(cx, &fields.background), typed(cx, &fields.accent)];
        (fields, subs)
    }

    /// The colors in the settings into the fields, as written.
    pub(super) fn show(&self, model: &Entity<Model>, cx: &mut gpui::App) {
        let (background, accent) = model
            .read(cx)
            .engine
            .config()
            .custom_theme()
            .unwrap_or(FIRST);
        for (field, rgb) in [(&self.background, background), (&self.accent, accent)] {
            // Written as the settings file holds it: a few characters, once per showing.
            let want = format!("#{rgb:06x}");
            if field.read(cx).text() != want {
                field.update(cx, |f, cx| f.set_text(want, cx));
            }
        }
    }
}

impl Settings {
    /// The two fields read: the theme made from them, if both are colors.
    fn apply_own_theme(&mut self, cx: &mut Context<Self>) {
        let read = |field: &Entity<TextArea>, cx: &Context<Self>| parse_hex(field.read(cx).text());
        let (Some(background), Some(accent)) = (
            read(&self.own_theme.background, cx),
            read(&self.own_theme.accent, cx),
        ) else {
            return;
        };
        crate::set_theme(ThemeMode::Custom(background, accent), &self.model, cx);
        cx.notify();
    }

    /// Chosen among the themes: the colors last given, or the first ones.
    pub(super) fn choose_own_theme(&mut self, cx: &mut Context<Self>) {
        let (background, accent) = self
            .model
            .read(cx)
            .engine
            .config()
            .custom_theme()
            .unwrap_or(FIRST);
        crate::set_theme(ThemeMode::Custom(background, accent), &self.model, cx);
        self.own_theme.show(&self.model, cx);
        cx.notify();
    }

    /// The two fields, under the theme's choices, while a theme of one's own is chosen.
    pub(super) fn render_own_theme(&self, config: &Config, cx: &mut Context<Self>) -> Option<Div> {
        if config.theme != ThemeChoice::Custom {
            return None;
        }
        // A share of the theme for the closure below, which `cx` cannot lend to.
        let theme = Arc::clone(cx.theme());
        let field = |label: &'static str, swatch: gpui::Hsla, input: &Entity<TextArea>| {
            div()
                .flex()
                .items_center()
                .gap(space::S2)
                .child(
                    div()
                        .text_scale(TextSize::Sm)
                        .text_color(theme.text_muted)
                        .child(label),
                )
                .child(
                    div()
                        .w(size::COLOR_FIELD)
                        .h(size::CONTROL_SM)
                        .flex()
                        .items_center()
                        .gap(space::S2)
                        .px(space::S2)
                        .rounded(radius::SM)
                        // On the card's surface, the field on the page's background.
                        .bg(theme.bg_app)
                        .child(
                            div()
                                .size(size::DOT)
                                .flex_none()
                                .rounded(radius::FULL)
                                .bg(swatch),
                        )
                        // A share of the field's entity, drawn here.
                        .child(div().flex_1().min_w_0().child(input.clone())),
                )
        };
        let fields = div()
            .flex()
            .flex_wrap()
            .gap(space::S4)
            .child(field(
                s::theme_background(),
                theme.bg_app,
                &self.own_theme.background,
            ))
            .child(field(
                s::theme_accent(),
                theme.accent,
                &self.own_theme.accent,
            ));
        // The palette drawn, as the engine made it (kept from when it was made): its page.
        let moved = theme.made_from.and_then(|(background, accent)| {
            let own = alpaa_engine::palette::own(background, accent);
            own.moved.then_some(own.palette.bg_app.0 >> 8)
        });
        Some(
            div()
                .flex()
                .flex_col()
                .gap(space::S2)
                .child(fields)
                .when_some(moved, |d, drawn| {
                    d.child(
                        div()
                            .text_scale(TextSize::Sm)
                            .text_color(theme.text_faint)
                            // Built for the line: the color, as the field writes it.
                            .child(s::theme_moved().replace("{color}", &format!("#{drawn:06x}"))),
                    )
                }),
        )
    }
}
