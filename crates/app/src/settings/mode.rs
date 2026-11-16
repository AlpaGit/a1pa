//! The agents' card: the coding agents' default mode (docs/CONNECTORS.md §6.2), what a
//! conversation linked to a folder lets its agent do until it picks another mode from the
//! composer (full access unless the user picks another, AGENTS.md §3: the defaults are good),
//! with what that mode does under it; then the shell (Windows), the adversarial review, the
//! Auto mode of questions and the working copies tidied.

use std::sync::Arc;

use alpaa_core::Mode;
use alpaa_engine::config::Config;
use alpaa_engine::setting_list::Setting;
use alpaa_ui::{Dropdown, MenuEntry, MenuItem};
use gpui::{AnyElement, Context, Div, IntoElement};

use super::{Settings, rows};
use crate::strings as s;

impl Settings {
    pub(super) fn render_agents(&self, config: &Config, cx: &mut Context<Self>) -> Div {
        let current = config.default_mode;
        let weak = cx.entity().downgrade();
        let modes = Dropdown::new("default-mode", s::mode_label(current)).entries(move |_, _| {
            Mode::ALL
                .into_iter()
                .map(|mode| {
                    // A weak handle per item (a count): each item's handler owns one.
                    let weak = weak.clone();
                    MenuEntry::Item(
                        MenuItem::new(s::mode_label(mode))
                            .checked(mode == current)
                            .on_select(move |_, cx| {
                                let _ = weak.update(cx, |this, cx| {
                                    // A share of the engine (a count), past the model's borrow.
                                    let engine = Arc::clone(&this.model.read(cx).engine);
                                    engine.set_config(|c| c.default_mode = mode);
                                    // The composer shows the mode of the conversations that
                                    // follow the settings: drawn again with the new one.
                                    this.model.update(cx, |_, cx| cx.notify());
                                    cx.notify();
                                });
                            }),
                    )
                })
                // Allocated: the menu's items, each time it opens.
                .collect()
        });
        let mode_row = rows::row(s::coding_agents(), Some(s::coding_agents_body()), modes, cx);
        // Allocated: the card's rows, a handful per frame.
        let mut parts: Vec<AnyElement> = vec![
            self.tagged(Setting::DefaultMode, mode_row)
                .into_any_element(),
            rows::under(rows::hint_line(s::mode_body(current).into(), cx)).into_any_element(),
        ];
        parts.extend(self.render_shell(config, cx));
        parts.push(self.render_agent_apps(config, cx).into_any_element());
        parts.extend([
            self.tagged(Setting::Review, self.render_review(config, cx))
                .into_any_element(),
            self.tagged(Setting::AutoAnswers, self.render_auto_answers(cx))
                .into_any_element(),
            self.tagged(Setting::TidyCopies, self.render_tidy_copies(config, cx))
                .into_any_element(),
        ]);
        rows::card(None, parts, cx)
    }
}
