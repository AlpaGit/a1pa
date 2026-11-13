//! Dictation's section (`alpaa_engine::dictation`): the language spoken, the model in use (its
//! line opens the sheet of the models, `dictation_sheet`), how long the model stays loaded, and
//! the user's own words.

use std::sync::Arc;

use std::time::Duration;

use alpaa_engine::config::Config;
use alpaa_engine::dictation::{KEEPS, ModelState};
use alpaa_ui::{
    ActiveTheme, Button, Dropdown, MenuEntry, MenuItem, TextArea, TextAreaEvent, radius, space,
};
use gpui::{
    AppContext, Context, Div, Entity, FocusHandle, IntoElement, ParentElement, SharedString,
    Styled, Subscription, Task, Window, div,
};

use super::{Settings, rows};

use crate::model::Model;
use crate::strings as s;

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

/// The section's own state: the words' field, its save a moment after the last key; the sheet
/// of the models open or not, its focus and where the focus was, every model shown in it or the
/// first ones.
pub(super) struct DictationFields {
    words: Entity<TextArea>,
    save: Option<Task<()>>,
    pub(super) sheet: bool,
    pub(super) sheet_focus: FocusHandle,
    pub(super) back: Option<FocusHandle>,
    pub(super) all: bool,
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
        // A handle on the dictation (a count), for the subscription; the page keeps both.
        let dictating = model.read(cx).dictating.clone();
        // Allocated: the page's subscriptions, once with it.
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
                sheet: false,
                sheet_focus: cx.focus_handle(),
                back: None,
                all: false,
            },
            subs,
        )
    }
}

impl Settings {
    fn save_words(&mut self, cx: &mut Context<Self>) {
        // Owned: the words go to the settings after the rest; the engine shared with the task.
        let text = self.dictation.words.read(cx).text().to_string();
        let engine = Arc::clone(&self.model.read(cx).engine);
        self.dictation.save = Some(cx.spawn(async move |_, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(600))
                .await;
            // Owned: the settings keep the lines.
            let lines: Vec<String> = text
                .lines()
                .map(str::trim)
                .filter(|l| !l.is_empty())
                // Owned: the settings keep the words, once after typing rests.
                .map(str::to_string)
                .collect();
            engine.set_config(|c| c.dictation.words = lines);
        }));
    }

    /// Dictation's card: the language spoken, the model (its line opens the sheet of the
    /// models), how long it stays loaded, and the user's own words.
    pub(super) fn render_dictation(&self, config: &Config, cx: &mut Context<Self>) -> Div {
        // Shared: the theme (a count), read while `cx` is lent to the listeners.
        let theme = Arc::clone(cx.theme());
        let cfg = &config.dictation;
        let weak = cx.entity().downgrade();
        // The language: the interface's, or one named.
        // Owned: the menu's closure keeps it (a few letters, once per frame).
        let chosen = cfg.language.clone();
        let lang_label: SharedString = match chosen
            .as_deref()
            .and_then(|code| LANGUAGES.iter().find(|(c, _)| *c == code))
        {
            Some((_, name)) => (*name).into(),
            None => s::dictation_language_interface().into(),
        };
        let languages = {
            // A weak handle (a count) for the menu's closure.
            let weak = weak.clone();
            Dropdown::new("dictation-lang", lang_label).entries(move |_, _| {
                // Allocated: the menu's entries, each time it opens (nine).
                let mut entries = Vec::with_capacity(LANGUAGES.len() + 1);
                let item = |label: &'static str, code: Option<&'static str>| {
                    // A weak handle per item (a count): each item's handler owns one.
                    let weak = weak.clone();
                    MenuEntry::Item(
                        MenuItem::new(label)
                            .checked(chosen.as_deref() == code)
                            .on_select(move |_, cx| {
                                let _ = weak.update(cx, |this, cx| {
                                    // Owned: the settings keep the code.
                                    this.set_dictation(
                                        |d| d.language = code.map(str::to_string),
                                        cx,
                                    )
                                });
                            }),
                    )
                };
                entries.push(item(s::dictation_language_interface(), None));
                for (code, name) in LANGUAGES {
                    entries.push(item(name, Some(code)));
                }
                entries
            })
        };
        // The model dictation uses now (one already here for the language before the one
        // offered) and whether it is here, said on its line; the sheet lists them all. A share
        // of the dictation's entity, read below.
        let dictating = self.model.read(cx).dictating.clone();
        let in_use = dictating.read(cx).model();
        let model_line: SharedString = match in_use {
            Some(m) => {
                let words = match dictating.read(cx).state(m) {
                    ModelState::Here => s::dictation_model_here(),
                    _ => s::dictation_model_absent(),
                };
                // Allocated: the line's words, once per drawing.
                words.replace("{name}", m.name.as_str()).into()
            }
            None => s::dictation_model_unknown().into(),
        };
        let choose = Button::new("dictation-choose", s::dictation_choose())
            .small()
            .on_click(cx.listener(|this, _, window, cx| this.open_dictation_sheet(window, cx)));
        // How long the model stays loaded after a dictation.
        let keep_now = cfg.keep.unwrap_or(15);
        let keep_label = |minutes: u32| -> SharedString {
            match minutes {
                0 => s::dictation_keep_never().into(),
                u32::MAX => s::dictation_keep_always().into(),
                60 => s::dictation_keep_hour().into(),
                // Allocated: the choice's words (six choices).
                n => s::dictation_keep_minutes()
                    .replace("{n}", &n.to_string())
                    .into(),
            }
        };
        let keeps = Dropdown::new("dictation-keep", keep_label(keep_now)).entries(move |_, _| {
            KEEPS
                .iter()
                .map(|&minutes| {
                    // A weak handle per item, as above.
                    let weak = weak.clone();
                    MenuEntry::Item(
                        MenuItem::new(keep_label(minutes))
                            .checked(keep_now == minutes)
                            .on_select(move |_, cx| {
                                let _ = weak.update(cx, |this, cx| {
                                    this.set_dictation(
                                        |d| d.keep = (minutes != 15).then_some(minutes),
                                        cx,
                                    )
                                });
                            }),
                    )
                })
                // Allocated: the menu's six items, each time it opens.
                .collect()
        });
        let words = div()
            .px(space::S3)
            .py(space::S2)
            .rounded(radius::SM)
            // On the card's surface, the field on the page's background.
            .bg(theme.bg_app)
            // A handle on the field (a count), drawn where it is placed.
            .child(self.dictation.words.clone());
        // Allocated: the card's rows, once per frame.
        let parts = vec![
            rows::row(s::dictation_language(), None, languages, cx).into_any_element(),
            rows::row_owned(s::dictation_model().into(), Some(model_line), choose, cx)
                .into_any_element(),
            rows::row(s::dictation_keep(), None, keeps, cx).into_any_element(),
            rows::block(
                s::dictation_words(),
                Some(s::dictation_words_body()),
                words,
                cx,
            )
            .into_any_element(),
        ];
        rows::card(None, parts, cx).child(rows::note(s::dictation_body(), cx))
    }

    pub(super) fn set_dictation(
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
