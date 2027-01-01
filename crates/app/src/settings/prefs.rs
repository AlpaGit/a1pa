//! The appearance and the conversations' settings, each a row of their card: the theme (dark,
//! light, the system's, one's own), the signature color, the text size (every size follows it),
//! how a thread shows its turns, the interface's language; the list's layout, when it puts
//! conversations away, the system's notifications. Each applied at once.

use std::sync::Arc;

use alpaa_engine::config::{Config, ENTRY_MACHINE, ThemeChoice};
use alpaa_engine::lang::LanguageChoice;
use alpaa_engine::sections::Grouping;
use alpaa_engine::setting_list::{Change, Setting, words};
use alpaa_ui::theme::{TEXT_SCALES, text_scale};
use alpaa_ui::{Dropdown, MenuEntry, MenuItem, Segmented, Switch, ThemeMode};
use gpui::{AnyElement, App, Context, Div, Entity, IntoElement, SharedString};

use super::{Settings, rows};
use crate::model::Model;
use crate::strings as s;

/// The days after which a conversation is put away, the last never.
const PUT_AWAY: [u32; 4] = [3, 7, 30, 0];
/// The days after which a settled conversation goes to the trash, the last never.
const TRASH_SETTLED: [u32; 4] = [7, 30, 90, 0];

/// Sets the text size (in percent of the default), kept in the settings.
pub fn set_text_scale(percent: u32, model: &Entity<Model>, cx: &mut App) {
    alpaa_ui::theme::set_text_scale(percent, cx);
    let percent = text_scale();
    model.read(cx).engine.set_config(|c| {
        c.text_scale = (percent != alpaa_engine::config::DEFAULT_TEXT_SCALE).then_some(percent)
    });
}

/// The words of a choice of the days a conversation waits before it is put away.
fn put_away_label(days: u32) -> SharedString {
    match days {
        0 => s::inactive_never().into(),
        // Allocated: the choice's words, a few per frame.
        n => s::inactive_after().replace("{n}", &n.to_string()).into(),
    }
}

/// The themes in their segment's order.
const THEMES: [ThemeChoice; 4] = [
    ThemeChoice::Dark,
    ThemeChoice::Light,
    ThemeChoice::System,
    ThemeChoice::Custom,
];

/// Where `theme` stands in its segment.
fn theme_at(theme: ThemeChoice) -> usize {
    match theme {
        ThemeChoice::Dark => 0,
        ThemeChoice::Light => 1,
        ThemeChoice::System => 2,
        ThemeChoice::Custom => 3,
    }
}

/// The languages in their segment's order.
const LANGUAGES: [LanguageChoice; 3] = [
    LanguageChoice::System,
    LanguageChoice::French,
    LanguageChoice::English,
];

fn language_at(language: LanguageChoice) -> usize {
    match language {
        LanguageChoice::System => 0,
        LanguageChoice::French => 1,
        LanguageChoice::English => 2,
    }
}

/// Where a text scale stands in its segment: the scale is always one of `TEXT_SCALES`
/// (`set_text_scale` brings any value to the nearest), the default otherwise.
fn scale_at(percent: u32) -> usize {
    match percent {
        90 => 0,
        110 => 2,
        125 => 3,
        _ => 1,
    }
}

impl Settings {
    /// The appearance's card: theme, signature, text size, thread, language.
    pub(super) fn render_appearance(&self, config: &Config, cx: &mut Context<Self>) -> Div {
        // A share of the model, for the choice's handler (a count).
        let model = self.model.clone();
        let theme = Segmented::new(
            "theme",
            // Allocated: the segment's four words, once per frame (some segments' words are
            // made, a percent: one shape for all).
            THEMES
                .map(|t| SharedString::new_static(words::theme_name(t)))
                .to_vec(),
            theme_at(config.theme),
        )
        .on_pick(cx.listener(move |this, k: &usize, _, cx| match THEMES[*k] {
            ThemeChoice::Dark => crate::set_theme(ThemeMode::Dark, &model, cx),
            ThemeChoice::Light => crate::set_theme(ThemeMode::Light, &model, cx),
            ThemeChoice::System => crate::set_theme(ThemeMode::System, &model, cx),
            ThemeChoice::Custom => this.choose_own_theme(cx),
        }));
        // A share of the model, as above.
        let model = self.model.clone();
        let text_size = Segmented::new(
            "text-scale",
            // Allocated: the four percents' words, once per frame.
            TEXT_SCALES
                .map(|p| SharedString::from(s::percent(p)))
                .to_vec(),
            scale_at(text_scale()),
        )
        .on_pick(move |k: &usize, _, cx| set_text_scale(TEXT_SCALES[*k], &model, cx));
        // A share of the model, as above.
        let model = self.model.clone();
        let language = Segmented::new(
            "language",
            // Allocated: the segment's three words, once per frame.
            LANGUAGES
                .map(|l| SharedString::new_static(words::language_name(l)))
                .to_vec(),
            language_at(config.language),
        )
        .on_pick(move |k: &usize, _, cx| crate::set_language(LANGUAGES[*k], &model, cx));
        let theme_row = rows::row(words::theme(), Some(s::theme_hint()), theme, cx);
        // Allocated: the card's rows, a handful per frame.
        let mut parts: Vec<AnyElement> =
            vec![self.tagged(Setting::Theme, theme_row).into_any_element()];
        if let Some(own) = self.render_own_theme(config, cx) {
            parts.push(rows::under(own).into_any_element());
        }
        let size_row = rows::row(s::text_size(), Some(s::text_size_hint()), text_size, cx);
        let language_row = rows::row(words::language(), Some(s::language_hint()), language, cx);
        parts.extend([
            self.tagged(Setting::Signature, self.render_signature(config, cx))
                .into_any_element(),
            self.tagged(Setting::TextSize, size_row).into_any_element(),
            self.tagged(Setting::ThreadView, self.render_thread_view(cx))
                .into_any_element(),
            self.tagged(Setting::Language, language_row)
                .into_any_element(),
        ]);
        rows::card(None, parts, cx)
    }

    /// How a thread shows its turns: whole, or finished turns folded (`alpaa_engine::fold`).
    fn render_thread_view(&self, cx: &mut Context<Self>) -> Div {
        use alpaa_engine::fold::{self, ThreadView};
        let at = match self.model.read(cx).engine.thread_view() {
            ThreadView::Full => 0,
            ThreadView::Turns => 1,
        };
        let choice = Segmented::new(
            "thread-view",
            // Allocated: the segment's two words, once per frame.
            vec![fold::thread_full().into(), fold::thread_turns().into()],
            at,
        )
        .on_pick(cx.listener(move |this, k: &usize, _, cx| {
            let view = match k {
                0 => ThreadView::Full,
                _ => ThreadView::Turns,
            };
            this.model
                .read(cx)
                .engine
                .apply_setting(Change::ThreadView(view));
            cx.notify();
        }));
        rows::row(
            fold::thread_setting(),
            Some(fold::thread_help()),
            choice,
            cx,
        )
    }

    /// The conversations' card: the list's layout, the machine at its foot, when it puts
    /// conversations away, the system's notifications.
    pub(super) fn render_conversations(&self, config: &Config, cx: &mut Context<Self>) -> Div {
        let at = match config.list_grouping() {
            Grouping::Projects => 0,
            Grouping::Status => 1,
        };
        let grouping = Segmented::new(
            "list-grouping",
            // Allocated: the segment's two words, once per frame.
            vec![s::list_by_project().into(), s::list_by_status().into()],
            at,
        )
        .on_pick(cx.listener(move |this, k: &usize, _, cx| {
            let grouping = match k {
                0 => Grouping::Projects,
                _ => Grouping::Status,
            };
            // A share of the engine (a count), called past the model's borrow.
            let engine = Arc::clone(&this.model.read(cx).engine);
            engine.apply_setting(Change::ListGrouping(grouping));
            // The list is made again in its new layout.
            this.model
                .update(cx, |_, cx| cx.emit(crate::model::Change::List));
            cx.notify();
        }));
        let days_now = config.put_away_days();
        let weak = cx.entity().downgrade();
        let put_away = Dropdown::new("put-away", put_away_label(days_now)).entries(move |_, _| {
            PUT_AWAY
                .iter()
                .map(|&days| {
                    // A weak handle per item (a count): each item's handler owns one.
                    let weak = weak.clone();
                    MenuEntry::Item(
                        MenuItem::new(put_away_label(days))
                            .checked(days == days_now)
                            .on_select(move |_, cx| {
                                let _ = weak.update(cx, |this, cx| this.set_put_away(days, cx));
                            }),
                    )
                })
                // Allocated: the menu's four items, each time it opens.
                .collect()
        });
        let trash_now = config.trash_settled_days();
        let weak = cx.entity().downgrade();
        let trash_settled =
            Dropdown::new("trash-settled", put_away_label(trash_now)).entries(move |_, _| {
                TRASH_SETTLED
                    .iter()
                    .map(|&days| {
                        // A weak handle per item (a count): each item's handler owns one.
                        let weak = weak.clone();
                        MenuEntry::Item(
                            MenuItem::new(put_away_label(days))
                                .checked(days == trash_now)
                                .on_select(move |_, cx| {
                                    let _ = weak.update(cx, |this, cx| {
                                        // A share of the engine (a count), past the borrow.
                                        let engine = Arc::clone(&this.model.read(cx).engine);
                                        engine.apply_setting(Change::TrashSettled(days));
                                        cx.notify();
                                    });
                                }),
                        )
                    })
                    // Allocated: the menu's four items, each time it opens.
                    .collect()
            });
        let trash_settled_row = rows::row(
            s::trash_settled_setting(),
            Some(s::trash_settled_body()),
            trash_settled,
            cx,
        );
        let grouping_row = rows::row(
            s::list_grouping(),
            Some(s::list_grouping_body()),
            grouping,
            cx,
        );
        let put_away_row = rows::row(
            s::inactive_setting(),
            Some(s::inactive_body()),
            put_away,
            cx,
        );
        // A share of the model, for the switch's handler (a count).
        let model = self.model.clone();
        let meter_on = !config.entry_hidden(ENTRY_MACHINE);
        let meter = Switch::new("machine-meter-setting", meter_on).on_toggle(cx.listener(
            move |_, _: &bool, _, cx| {
                model.read(cx).engine.hide_entry(ENTRY_MACHINE, meter_on);
                cx.notify();
            },
        ));
        let meter_row = rows::row(s::meter_setting(), Some(s::meter_setting_body()), meter, cx);
        // Allocated: the card's five rows, once per frame.
        let parts = vec![
            self.tagged(Setting::ListGrouping, grouping_row)
                .into_any_element(),
            self.tagged(Setting::MachineMeter, meter_row)
                .into_any_element(),
            self.tagged(Setting::PutAway, put_away_row)
                .into_any_element(),
            self.tagged(Setting::TrashSettled, trash_settled_row)
                .into_any_element(),
            self.tagged(Setting::Notifications, self.render_notifications(cx))
                .into_any_element(),
        ];
        rows::card(None, parts, cx)
    }

    fn set_put_away(&mut self, days: u32, cx: &mut Context<Self>) {
        // A share of the engine (a count), called past the model's borrow.
        let engine = Arc::clone(&self.model.read(cx).engine);
        engine.apply_setting(Change::PutAway(days));
        // The list is made again with the new line.
        self.model
            .update(cx, |_, cx| cx.emit(crate::model::Change::List));
        cx.notify();
    }
}
