//! Dictation's section (`alpaa_engine::dictation`): the language spoken, the models that speak
//! it (the recommended first, each with its size and its errors in that language, fetched,
//! used or taken away here), how long the model stays loaded, and the user's own words.

use std::time::Duration;

use alpaa_engine::dictation::{KEEPS, ModelState, catalog};
use alpaa_ui::{
    ActiveTheme, Button, ButtonVariant, OneLine, StyledExt, TextArea, TextAreaEvent, TextSize,
    radius, space,
};
use gpui::{
    AppContext, Context, Div, Entity, InteractiveElement, IntoElement, ParentElement, SharedString,
    Styled, Subscription, Task, Window, div, prelude::FluentBuilder,
};

use super::Settings;
use crate::model::Model;
use crate::strings as s;

/// The models shown before "All models".
const FIRST: usize = 6;

/// The languages offered beside the interface's, by their own names.
const LANGUAGES: [(&str, &str); 8] = [
    ("fr", "Français"),
    ("en", "English"),
    ("de", "Deutsch"),
    ("es", "Español"),
    ("it", "Italiano"),
    ("pt", "Português"),
    ("nl", "Nederlands"),
    ("ja", "日本語"),
];

/// The section's own state: the words' field, its save a moment after the last key, and every
/// model shown, or the first ones.
pub(super) struct DictationFields {
    words: Entity<TextArea>,
    save: Option<Task<()>>,
    all: bool,
}

impl DictationFields {
    pub(super) fn new(
        model: &Entity<Model>,
        window: &mut Window,
        cx: &mut Context<Settings>,
    ) -> (DictationFields, Vec<Subscription>) {
        let words = cx.new(|cx| {
            TextArea::new(window, cx)
                .placeholder_fn(s::dictation_words_placeholder)
                .min_lines(2)
                .max_lines(8)
                .submit_on_enter(false)
        });
        let current = model.read(cx).engine.config().dictation.words.join("\n");
        words.update(cx, |w, cx| w.set_text(current, cx));
        let dictating = model.read(cx).dictating.clone();
        let subs = vec![
            cx.subscribe(&words, |this: &mut Settings, _, ev: &TextAreaEvent, cx| {
                if matches!(ev, TextAreaEvent::Changed) {
                    this.save_words(cx);
                }
            }),
            // A model's download moves: its row follows.
            cx.observe(&dictating, |_, _, cx| cx.notify()),
        ];
        (
            DictationFields {
                words,
                save: None,
                all: false,
            },
            subs,
        )
    }
}

impl Settings {
    fn save_words(&mut self, cx: &mut Context<Self>) {
        let text = self.dictation.words.read(cx).text().to_string();
        let engine = self.model.read(cx).engine.clone();
        self.dictation.save = Some(cx.spawn(async move |_, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(600))
                .await;
            // Owned: the settings keep the lines.
            let lines: Vec<String> = text
                .lines()
                .map(str::trim)
                .filter(|l| !l.is_empty())
                .map(str::to_string)
                .collect();
            engine.set_config(|c| c.dictation.words = lines);
        }));
    }

    pub(super) fn render_dictation(&self, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme().clone();
        // The settings copied out of the engine's lock, for a few values.
        let cfg = self.model.read(cx).engine.config().dictation;
        let lang = cfg.language();
        let in_use = cfg.model().map(|m| m.id.as_str());
        let muted = theme.text_muted;
        // The choice in force stands out, the others stay quiet (as the appearance's).
        let choice = |id: SharedString, label: SharedString, on: bool| {
            Button::new(id, label).small().variant(if on {
                ButtonVariant::Secondary
            } else {
                ButtonVariant::Ghost
            })
        };
        // The language: the interface's, or one named; three to a row, never a row that wraps
        // (measured without a width, it takes a line per choice, and the page a gap).
        let interface = choice(
            "dictation-lang-ui".into(),
            s::dictation_language_interface().into(),
            cfg.language.is_none(),
        )
        .on_click(cx.listener(|this, _, _, cx| this.set_dictation(|d| d.language = None, cx)));
        let mut buttons = vec![interface];
        for (code, name) in LANGUAGES {
            buttons.push(
                choice(
                    // Allocated: the button's id, per frame (a handful of languages).
                    SharedString::from(format!("dictation-lang-{code}")),
                    name.into(),
                    cfg.language.as_deref() == Some(code),
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    // Owned: the settings keep the code.
                    this.set_dictation(|d| d.language = Some(code.to_string()), cx)
                })),
            );
        }
        let mut languages = div().flex().flex_col().gap(space::S2);
        let mut buttons = buttons.into_iter().peekable();
        while buttons.peek().is_some() {
            languages = languages.child(
                div()
                    .flex()
                    .gap(space::S2)
                    .children(buttons.by_ref().take(3)),
            );
        }
        // The models that speak it, and those here that do not (so they can be taken away):
        // the one in use, those here, then the one offered for the language and the
        // recommended first.
        let dictating = self.model.read(cx).dictating.clone();
        let here = |m: &catalog::Model| matches!(dictating.read(cx).state(m), ModelState::Here);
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
        // How long the model stays loaded after a dictation.
        let keep_now = cfg.keep.unwrap_or(15);
        let mut keeps = div().flex().gap(space::S2);
        for minutes in KEEPS {
            let label: SharedString = match minutes {
                0 => s::dictation_keep_never().into(),
                u32::MAX => s::dictation_keep_always().into(),
                60 => s::dictation_keep_hour().into(),
                // Allocated: the choice's words, per frame (six choices).
                n => s::dictation_keep_minutes()
                    .replace("{n}", &n.to_string())
                    .into(),
            };
            keeps = keeps.child(
                choice(
                    // Allocated: the button's id, per frame (six choices).
                    SharedString::from(format!("dictation-keep-{minutes}")),
                    label,
                    keep_now == minutes,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.set_dictation(|d| d.keep = (minutes != 15).then_some(minutes), cx)
                })),
            );
        }
        let label = |text: &'static str| {
            div()
                .text_scale(TextSize::Sm)
                .text_color(theme.text)
                .child(text)
        };
        Self::untitled()
            // Wrapping texts as wide as the section: measured without a width, a text keeps a
            // word per line of height.
            .child(
                div()
                    .w_full()
                    .text_scale(TextSize::Md)
                    .text_color(muted)
                    .child(s::dictation_body()),
            )
            .child(label(s::dictation_language()))
            .child(languages)
            .child(label(s::dictation_models()))
            .child(rows)
            .child(label(s::dictation_keep()))
            .child(keeps)
            .child(label(s::dictation_words()))
            .child(
                div()
                    .w_full()
                    .text_scale(TextSize::Sm)
                    .text_color(muted)
                    .child(s::dictation_words_body()),
            )
            .child(
                div()
                    .px(space::S4)
                    .py(space::S3)
                    .rounded(radius::MD)
                    .bg(theme.bg_surface)
                    .child(self.dictation.words.clone()),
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
        let theme = cx.theme().clone();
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
            facts.push(s::dictation_recommended().to_string());
        }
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
            .when(used, |d| d.bg(theme.bg_surface))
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

    fn set_dictation(
        &mut self,
        change: impl FnOnce(&mut alpaa_engine::dictation::DictationConfig),
        cx: &mut Context<Self>,
    ) {
        self.model
            .read(cx)
            .engine
            .set_config(|c| change(&mut c.dictation));
        cx.notify();
    }
}
