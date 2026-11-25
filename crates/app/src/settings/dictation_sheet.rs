//! The sheet of dictation's models (`dictation`): the models that speak the language chosen (the
//! recommended first, each with its size and its errors in that language, fetched, used or taken
//! away here), and those here that do not; the first ones, or all of them. Above the page, the
//! keys its own: Escape closes it, the focus back where it was.

use alpaa_ui::Autoscroll;
use alpaa_ui::scrollbar::Scrollbars;
use std::sync::Arc;

use alpaa_engine::config::Config;
use alpaa_engine::dictation::{ModelState, catalog};
use alpaa_ui::focus::{FocusNext, FocusPrevious};
use alpaa_ui::{
    ActiveTheme, Button, ButtonVariant, IconButton, IconName, OneLine, StyledExt, TextSize, radius,
    size, space,
};
use gpui::{
    Context, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder,
};

use super::Settings;
use crate::actions::Dismiss;
use crate::strings as s;

/// The models shown before "All models".
const FIRST: usize = 6;

impl Settings {
    /// Opens the sheet of the models, the focus on it; where the focus was comes back with its
    /// close.
    pub(super) fn open_dictation_sheet(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.dictation.back = window.focused(cx);
        self.dictation.sheet = true;
        // Opened again, the sheet starts at its top.
        self.dictation_scroll.set_offset(gpui::Point::default());
        window.focus(&self.dictation.sheet_focus);
        cx.notify();
    }

    /// The next stop (`forward`) or the one before, in the sheet: past its last, its first.
    fn tab_in_sheet(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        // The window's stops in order, the page's among them: at most this many steps reach the
        // sheet's again (its close button is always one, so the loop ends in the sheet).
        const STEPS: usize = 256;
        for _ in 0..STEPS {
            match forward {
                true => window.focus_next(),
                false => window.focus_prev(),
            }
            if self.dictation.sheet_focus.contains_focused(window, cx) {
                return;
            }
        }
    }

    fn close_dictation_sheet(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.dictation.sheet = false;
        if let Some(back) = self.dictation.back.take() {
            window.focus(&back);
        }
        cx.notify();
    }

    /// The sheet, above the page while it is open: its title, its close, the models.
    pub(super) fn render_dictation_sheet(
        &self,
        config: &Config,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        if !self.dictation.sheet {
            return None;
        }
        // Shared: the theme (a count), read while `cx` is lent to the listeners.
        let theme = Arc::clone(cx.theme());
        let room = window.viewport_size().height - size::PALETTE_TOP - space::S8;
        // Owned: the language's tag, once per frame while the sheet shows, lent below.
        let lang = config.dictation.language();
        // The model dictation uses now, as its line says it.
        let in_use = self
            .model
            .read(cx)
            .dictating
            .read(cx)
            .model()
            .map(|m| m.id.as_str());
        // The models that speak it, and those here that do not (so they can be taken away):
        // the one in use, those here, then the one offered for the language and the
        // recommended first.
        // A handle on the dictation (a count), read by the closure below.
        let dictating = self.model.read(cx).dictating.clone();
        let here = |m: &catalog::Model| matches!(dictating.read(cx).state(m), ModelState::Here);
        // Allocated: the sheet's rows, a dozen at most, once per frame while it shows.
        let mut models = catalog::for_language(Some(&lang));
        models.extend(
            catalog::all()
                .iter()
                .filter(|m| !m.speaks(&lang) && here(m)),
        );
        models.sort_by_key(|m| (in_use != Some(m.id.as_str()), !here(m)));
        let total = models.len();
        let shown = if self.dictation.all {
            total
        } else {
            FIRST.min(total)
        };
        let mut rows = div().flex().flex_col().gap(space::S1);
        for m in models.into_iter().take(shown) {
            let state = dictating.read(cx).state(m);
            rows = rows.child(self.model_row(m, &lang, state, in_use == Some(m.id.as_str()), cx));
        }
        if total > FIRST {
            // Owned: the button's words, once per frame (one of them made with a count).
            let label = if self.dictation.all {
                s::dictation_fewer_models().to_string()
            } else {
                s::dictation_all_models().replace("{n}", &total.to_string())
            };
            rows = rows.child(
                div().child(Button::new("dictation-all", label).link().small().on_click(
                    cx.listener(|this, _, _, cx| {
                        this.dictation.all = !this.dictation.all;
                        cx.notify();
                    }),
                )),
            );
        }
        Some(
            div()
                .absolute()
                .inset_0()
                .flex()
                .items_start()
                .justify_center()
                .pt(size::PALETTE_TOP)
                .px(space::S4)
                .child(
                    div()
                        .id("dictation-sheet")
                        .key_context("DictationSheet")
                        .track_focus(&self.dictation.sheet_focus)
                        .on_action(cx.listener(|this, _: &Dismiss, window, cx| {
                            this.close_dictation_sheet(window, cx)
                        }))
                        // Tab and Shift+Tab go round the sheet's own stops, never to the page
                        // under it.
                        .on_action(cx.listener(|this, _: &FocusNext, window, cx| {
                            this.tab_in_sheet(true, window, cx)
                        }))
                        .on_action(cx.listener(|this, _: &FocusPrevious, window, cx| {
                            this.tab_in_sheet(false, window, cx)
                        }))
                        .w(size::PALETTE_WIDTH)
                        .max_w_full()
                        .max_h(size::PALETTE_HEIGHT.min(room))
                        .flex()
                        .flex_col()
                        .rounded(radius::LG)
                        .bg(theme.bg_raised)
                        .shadow(theme.floating_shadow())
                        .occlude()
                        .on_mouse_down_out(
                            cx.listener(|this, _, window, cx| {
                                this.close_dictation_sheet(window, cx)
                            }),
                        )
                        .child(
                            div()
                                .pl(space::S4)
                                .pr(space::S2)
                                .pt(space::S2)
                                .flex()
                                .items_center()
                                .gap(space::S2)
                                .child(
                                    div()
                                        .flex_1()
                                        .text_scale(TextSize::Md)
                                        .text_color(theme.text)
                                        .child(s::dictation_models_title()),
                                )
                                .child(
                                    IconButton::new(
                                        "dictation-sheet-close",
                                        IconName::X,
                                        s::close_sheet(),
                                    )
                                    .shortcut("escape")
                                    .on_click(cx.listener(
                                        |this, _, window, cx| {
                                            this.close_dictation_sheet(window, cx)
                                        },
                                    )),
                                ),
                        )
                        .child(
                            div()
                                .id("dictation-sheet-models")
                                .overflow_y_scroll()
                                .track_scroll(&self.dictation_scroll)
                                .autoscroll(&self.dictation_scroll)
                                .scrollbar("dictation-bar", &self.dictation_scroll)
                                .min_h_0()
                                .px(space::S2)
                                .pt(space::S2)
                                .pb(space::S3)
                                .child(rows),
                        ),
                ),
        )
    }

    /// A model's row: its name, what it is (size, errors in the language, recommended), and the
    /// one action its state calls for.
    fn model_row(
        &self,
        m: &'static catalog::Model,
        lang: &str,
        state: ModelState,
        used: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        // Shared: the theme (a count), read while `cx` is lent to the listeners.
        let theme = Arc::clone(cx.theme());
        // Allocated: the row's line, made for the frame (a handful of rows).
        let mut facts = vec![s::bytes(m.size)];
        // One decimal, its mark the interface's.
        let decimal = |v: f64| {
            // Allocated: a number's words, per row per frame.
            let n = format!("{v:.1}");
            match alpaa_engine::lang::current() {
                alpaa_engine::lang::Lang::Fr => n.replace('.', ","),
                alpaa_engine::lang::Lang::En => n,
            }
        };
        if let Some(e) = m.error_in(lang) {
            facts.push(s::dictation_errors().replace("{n}", &decimal(e)));
        }
        // How long it writes 30 s of speech: a model that takes its time says so.
        if let Some(secs) = m.secs {
            facts.push(s::dictation_speed().replace("{n}", &decimal(secs)));
        }
        if m.rec {
            // Owned: the line's parts are made words, joined below.
            facts.push(s::dictation_recommended().to_string());
        }
        // Allocated: the row's facts as one line, once per frame.
        let facts = facts.join(", ");
        let id = m.id.as_str();
        // Allocated: the row's ids, per frame (a handful of rows).
        let key = |what: &str| SharedString::from(format!("dictation-{what}-{id}"));
        let actions = match state {
            ModelState::Absent => div().flex().child(
                Button::new(key("fetch"), s::dictation_fetch())
                    .small()
                    .variant(ButtonVariant::Secondary)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        // A handle (a count): the dictation is updated past the model's borrow.
                        let d = this.model.read(cx).dictating.clone();
                        d.update(cx, |d, cx| d.fetch(id, cx));
                    })),
            ),
            ModelState::Fetching { got, of } => {
                let pct = (got.saturating_mul(100) / of.max(1)).min(100);
                div()
                    .flex()
                    .items_center()
                    .gap(space::S2)
                    .child(
                        div()
                            .text_scale(TextSize::Sm)
                            .text_color(theme.text_muted)
                            // Allocated: the share's words, per frame while it comes.
                            .child(s::dictation_percent().replace("{pct}", &pct.to_string())),
                    )
                    .child(
                        Button::new(key("stop"), s::dictation_stop_fetch())
                            .small()
                            .ghost()
                            .on_click(cx.listener(move |this, _, _, cx| {
                                // A handle (a count): the dictation is updated past the model's borrow.
                                let d = this.model.read(cx).dictating.clone();
                                d.update(cx, |d, _| d.stop_fetch(id));
                            })),
                    )
            }
            ModelState::Here => div()
                .flex()
                .items_center()
                .gap(space::S2)
                .map(|d| match used {
                    true => d.child(
                        div()
                            .text_scale(TextSize::Sm)
                            .text_color(theme.text_muted)
                            .child(s::dictation_in_use()),
                    ),
                    false => d.child(
                        Button::new(key("use"), s::dictation_use())
                            .small()
                            .variant(ButtonVariant::Secondary)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                // Owned: the settings keep the model's id.
                                this.set_dictation(|d| d.model = Some(id.to_string()), cx)
                            })),
                    ),
                })
                .child(
                    Button::new(key("remove"), s::dictation_remove())
                        .small()
                        .ghost()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            // A handle (a count): the dictation is updated past the model's borrow.
                            let d = this.model.read(cx).dictating.clone();
                            d.update(cx, |d, cx| d.remove(id, cx));
                        })),
                ),
        };
        div()
            .id(key("row"))
            .flex()
            .items_center()
            .justify_between()
            .gap(space::S3)
            .px(space::S3)
            .py(space::S2)
            .rounded(radius::MD)
            .when(used, |d| d.bg(theme.bg_active))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .min_w_0()
                    .flex_1()
                    // Each on one line, cut to the room there is: a text that wraps in a column
                    // in a row is laid out a word per line (`OneLine`).
                    .child(
                        div()
                            .flex()
                            .text_scale(TextSize::Md)
                            .text_color(theme.text)
                            .child(OneLine::new(m.name.as_str())),
                    )
                    .child(
                        div()
                            .flex()
                            .text_scale(TextSize::Sm)
                            .text_color(theme.text_muted)
                            .child(OneLine::new(facts)),
                    ),
            )
            // A flex box that does not shrink: its buttons keep their words at any width.
            .child(div().flex().flex_none().child(actions))
    }
}
