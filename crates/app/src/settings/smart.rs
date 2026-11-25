//! Smart-Compact, the setting (docs/MEMORY.md §9 bis): off unless the user turns it on, for the
//! conversations that follow the settings (a conversation's own choice, in the composer's menu
//! or the palette, wins). A row with its switch (`rows`).

use alpaa_engine::config::Config;
use alpaa_ui::Switch;
use gpui::{Context, Div};

use super::{Settings, rows};
use crate::strings as s;

impl Settings {
    pub(super) fn render_smart(&self, config: &Config, cx: &mut Context<Self>) -> Div {
        let on = config.smart_compact();
        // The texts are static: nothing allocated but the elements of the drawing.
        let switch = Switch::new("smart-compact", on).on_toggle(cx.listener(
            move |this, _: &bool, _, cx| {
                this.model.read(cx).engine.set_smart_compact(!on);
                // The composer's menu shows the state of the conversations that follow the
                // settings: drawn again with the new one.
                this.model.update(cx, |_, cx| cx.notify());
                cx.notify();
            },
        ));
        rows::row(
            s::smart_compact(),
            Some(s::smart_compact_body()),
            switch,
            cx,
        )
    }
}
