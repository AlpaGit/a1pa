//! Settings of one switch, here or from the palette (`alpaa_engine::setting_list`): turns cut by a
//! restart go on (`Config::resume_turns`), the API keys' cache kept an hour
//! (`Config::long_cache`), the system's notifications (`Config::notifications`), working copies
//! tidied (`Config::tidy_copies`) and the Auto mode of agents' questions (`Config::auto_answers`).
//! Each a row: its title and the sentence that says what it does, a switch beside them (`rows`).

use alpaa_engine::config::Config;
use alpaa_engine::setting_list::Change;
use alpaa_ui::Switch;
use gpui::{Context, Div};

use super::{Settings, rows};
use crate::strings as s;

impl Settings {
    pub(super) fn render_resume(&self, config: &Config, cx: &mut Context<Self>) -> Div {
        // The texts are static.
        let on = config.resume_turns();
        self.toggle(
            s::resume_turns(),
            s::resume_turns_body(),
            "resume-turns",
            on,
            Change::ResumeTurns(!on),
            cx,
        )
    }

    pub(super) fn render_long_cache(&self, cx: &mut Context<Self>) -> Div {
        use alpaa_engine::setting_list::said;
        // Read in place: one flag.
        let on = self.model.read(cx).engine.long_cache_setting();
        self.toggle(
            said::long_cache(),
            said::long_cache_body(),
            "long-cache",
            on,
            Change::LongCache(!on),
            cx,
        )
    }

    pub(super) fn render_notifications(&self, cx: &mut Context<Self>) -> Div {
        // Read in place: one flag.
        let on = self.model.read(cx).engine.notifications();
        self.toggle(
            s::notifications(),
            s::notifications_body(),
            "notifications",
            on,
            Change::Notifications(!on),
            cx,
        )
    }

    pub(super) fn render_tidy_copies(&self, config: &Config, cx: &mut Context<Self>) -> Div {
        // The texts are static.
        let on = config.tidy_copies();
        self.toggle(
            alpaa_engine::copies::said::tidy(),
            alpaa_engine::copies::said::tidy_body(),
            "tidy-copies",
            on,
            Change::TidyCopies(!on),
            cx,
        )
    }

    pub(super) fn render_auto_answers(&self, cx: &mut Context<Self>) -> Div {
        // Read in place: one flag; the texts are static.
        let on = self.model.read(cx).engine.auto_answers_setting();
        self.toggle(
            alpaa_engine::questions::said::decisions_setting(),
            alpaa_engine::questions::said::decisions_setting_help(),
            "auto-answers",
            on,
            Change::AutoAnswers(!on),
            cx,
        )
    }

    /// A row of one switch: its title and sentence, and the switch that applies `change`.
    pub(super) fn toggle(
        &self,
        name: &'static str,
        body: &'static str,
        id: &'static str,
        on: bool,
        change: Change,
        cx: &mut Context<Self>,
    ) -> Div {
        let switch = Switch::new(id, on).on_toggle(cx.listener(move |this, _: &bool, _, cx| {
            let engine = &this.model.read(cx).engine;
            engine.apply_setting(change);
            cx.notify();
        }));
        rows::row(name, Some(body), switch, cx)
    }
}
