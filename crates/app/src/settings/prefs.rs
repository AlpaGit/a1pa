//! The appearance and the language: the theme (dark, light, the system's), the text size (every
//! size follows it) and the interface's language (the system's, French, English), each applied
//! at once.

use alpaa_engine::config::ThemeChoice;
use alpaa_engine::lang::LanguageChoice;
use alpaa_engine::sections::Grouping;
use alpaa_engine::setting_list::Change;
use alpaa_ui::theme::{TEXT_SCALES, text_scale};
use alpaa_ui::{ActiveTheme, Button, ButtonVariant, StyledExt, TextSize, ThemeMode, space};
use gpui::{App, Context, Div, Entity, ParentElement, Styled, div};

use super::Settings;
use crate::model::Model;
use crate::strings as s;

/// Sets the text size (in percent of the default), kept in the settings.
pub fn set_text_scale(percent: u32, model: &Entity<Model>, cx: &mut App) {
    alpaa_ui::theme::set_text_scale(percent, cx);
    let percent = text_scale();
    model.read(cx).engine.set_config(|c| {
        c.text_scale = (percent != alpaa_engine::config::DEFAULT_TEXT_SCALE).then_some(percent)
    });
}

impl Settings {
    /// How a thread shows its turns: whole, or finished turns folded (`alpaa_engine::fold`).
    pub(super) fn render_thread_view(&self, cx: &mut Context<Self>) -> Div {
        use alpaa_engine::fold::{self, ThreadView};
        let now = self.model.read(cx).engine.thread_view();
        let muted = cx.theme().text_muted;
        Self::section(fold::thread_setting(), cx)
            .child(
                div()
                    .text_scale(TextSize::Md)
                    .text_color(muted)
                    .child(fold::thread_help()),
            )
            .child(
                div().flex().gap(space::S2).children(
                    [
                        (ThreadView::Full, fold::thread_full()),
                        (ThreadView::Turns, fold::thread_turns()),
                    ]
                    .into_iter()
                    .enumerate()
                    .map(|(k, (v, label))| {
                        Button::new(("thread-view", k), label)
                            .variant(if now == v {
                                ButtonVariant::Secondary
                            } else {
                                ButtonVariant::Ghost
                            })
                            .small()
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.model
                                    .read(cx)
                                    .engine
                                    .apply_setting(Change::ThreadView(v));
                                cx.notify();
                            }))
                    }),
                ),
            )
    }

    pub(super) fn render_appearance(&self, cx: &mut Context<Self>) -> [Div; 6] {
        let config = self.model.read(cx).engine.config();
        let theme_choice = config.theme;
        let language_choice = config.language;
        let builtin = [
            (ThemeChoice::Dark, s::theme_dark(), ThemeMode::Dark),
            (ThemeChoice::Light, s::theme_light(), ThemeMode::Light),
            (ThemeChoice::System, s::theme_system(), ThemeMode::System),
        ]
        .into_iter()
        .enumerate()
        .map(|(k, (choice, label, mode))| {
            // A share of the model, for the click.
            let model = self.model.clone();
            Button::new(("theme", k), label)
                .variant(if theme_choice == choice {
                    ButtonVariant::Secondary
                } else {
                    ButtonVariant::Ghost
                })
                .small()
                .on_click(move |_, _, cx| crate::set_theme(mode, &model, cx))
        });
        let own = Button::new(("theme", 3usize), s::theme_custom())
            .variant(if theme_choice == ThemeChoice::Custom {
                ButtonVariant::Secondary
            } else {
                ButtonVariant::Ghost
            })
            .small()
            .on_click(cx.listener(|this, _, _, cx| this.choose_own_theme(cx)));
        let appearance = Self::section(s::theme(), cx)
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(space::S2)
                    .children(builtin)
                    .child(own),
            )
            .children(self.render_own_theme(cx));
        let scale_now = text_scale();
        let text_size =
            Self::section(s::text_size(), cx).child(div().flex().gap(space::S2).children(
                TEXT_SCALES.into_iter().map(|percent| {
                    let model = self.model.clone();
                    Button::new(("text-scale", percent as usize), s::percent(percent))
                        .variant(if scale_now == percent {
                            ButtonVariant::Secondary
                        } else {
                            ButtonVariant::Ghost
                        })
                        .small()
                        .on_click(move |_, _, cx| set_text_scale(percent, &model, cx))
                }),
            ));
        let days_now = config.put_away_days();
        let muted = cx.theme().text_muted;
        let inactive = Self::section(s::inactive_setting(), cx)
            .child(
                div()
                    .text_scale(TextSize::Md)
                    .text_color(muted)
                    .child(s::inactive_body()),
            )
            .child(div().flex().flex_wrap().gap(space::S2).children(
                [3u32, 7, 30, 0].into_iter().map(|days| {
                    let label = match days {
                        0 => s::inactive_never().to_string(),
                        n => s::inactive_after().replace("{n}", &n.to_string()),
                    };
                    Button::new(("put-away", days as usize), label)
                        .variant(if days_now == days {
                            ButtonVariant::Secondary
                        } else {
                            ButtonVariant::Ghost
                        })
                        .small()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            let engine = this.model.read(cx).engine.clone();
                            engine.set_config(|c| {
                                c.put_away_days = (days
                                    != alpaa_engine::config::DEFAULT_PUT_AWAY_DAYS)
                                    .then_some(days)
                            });
                            // The list is made again with the new line.
                            this.model
                                .update(cx, |_, cx| cx.emit(crate::model::Change::List));
                            cx.notify();
                        }))
                }),
            ));
        let grouping_now = config.list_grouping();
        let grouping = Self::section(s::list_grouping(), cx)
            .child(
                div()
                    .text_scale(TextSize::Md)
                    .text_color(muted)
                    .child(s::list_grouping_body()),
            )
            .child(
                div().flex().gap(space::S2).children(
                    [
                        (Grouping::Projects, s::list_by_project()),
                        (Grouping::Flat, s::list_flat()),
                    ]
                    .into_iter()
                    .enumerate()
                    .map(|(k, (g, label))| {
                        Button::new(("list-grouping", k), label)
                            .variant(if grouping_now == g {
                                ButtonVariant::Secondary
                            } else {
                                ButtonVariant::Ghost
                            })
                            .small()
                            .on_click(cx.listener(move |this, _, _, cx| {
                                let engine = this.model.read(cx).engine.clone();
                                engine.apply_setting(Change::ListGrouping(g));
                                // The list is made again in its new layout.
                                this.model
                                    .update(cx, |_, cx| cx.emit(crate::model::Change::List));
                                cx.notify();
                            }))
                    }),
                ),
            );
        let language = Self::section(s::language(), cx).child(
            div().flex().gap(space::S2).children(
                [
                    (LanguageChoice::System, s::language_system()),
                    (LanguageChoice::French, s::language_french()),
                    (LanguageChoice::English, s::language_english()),
                ]
                .into_iter()
                .enumerate()
                .map(|(k, (choice, label))| {
                    let model = self.model.clone();
                    Button::new(("language", k), label)
                        .variant(if language_choice == choice {
                            ButtonVariant::Secondary
                        } else {
                            ButtonVariant::Ghost
                        })
                        .small()
                        .on_click(move |_, _, cx| crate::set_language(choice, &model, cx))
                }),
            ),
        );
        // Each a section of the page: in a column of their own, nested in the page's, their
        // paragraphs left an empty gap under the last one.
        [
            appearance,
            self.render_signature(cx),
            text_size,
            language,
            grouping,
            inactive,
        ]
    }
}
