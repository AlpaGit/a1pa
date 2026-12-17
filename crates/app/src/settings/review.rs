//! The coding agents' adversarial review (the built-in skill `adversarial-review`): off unless
//! the user turns it on, for the conversations that follow the settings; each conversation can
//! decide otherwise (its agent's mode menu, the palette). A row with its switch (`rows`).

use alpaa_engine::config::Config;
use alpaa_engine::setting_list::Change;
use alpaa_engine::skills::said;
use alpaa_ui::Switch;
use gpui::{Context, Div};

use super::{Settings, rows};

impl Settings {
    pub(super) fn render_review(&self, config: &Config, cx: &mut Context<Self>) -> Div {
        let on = config.review();
        // The texts are static: nothing allocated but the elements of the drawing.
        let switch =
            Switch::new("review", on).on_toggle(cx.listener(move |this, _: &bool, _, cx| {
                this.model
                    .read(cx)
                    .engine
                    .apply_setting(Change::Review(!on));
                // The mode menu shows the state of the conversations that follow the settings:
                // drawn again with the new one.
                this.model.update(cx, |_, cx| cx.notify());
                cx.notify();
            }));
        rows::row(said::review_title(), Some(said::review_body()), switch, cx)
    }
}
