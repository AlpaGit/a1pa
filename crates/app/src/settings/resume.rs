//! Settings of one toggle, here or from the palette (`alpaa_engine::setting_list`): turns cut by a
//! restart go on (`Config::resume_turns`), the system's notifications (`Config::notifications`),
//! and the Auto mode of agents' questions (`Config::auto_answers`). One toggle beside the sentence that says
//! what it does, as the automatic switch's.

use alpaa_engine::setting_list::Change;
use alpaa_ui::{ActiveTheme, Button, ButtonVariant, StyledExt, TextSize, space};
use gpui::{Context, Div, ParentElement, Styled, div};

use super::Settings;
use crate::strings as s;

impl Settings {
    pub(super) fn render_resume(&self, cx: &mut Context<Self>) -> Div {
        // The settings copied out of the engine's lock, for one value (as every section reads
        // them); the texts are static.
        let on = self.model.read(cx).engine.config().resume_turns();
        self.toggle(
            s::resume_turns(),
            s::resume_turns_body(),
            "resume-turns",
            (on, s::smart_state(on)),
            Change::ResumeTurns(!on),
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
            (on, s::notifications_state(on)),
            Change::Notifications(!on),
            cx,
        )
    }

    pub(super) fn render_auto_answers(&self, cx: &mut Context<Self>) -> Div {
        // The settings copied out of the engine's lock, for one value; the texts are static.
        let on = self.model.read(cx).engine.auto_answers_setting();
        self.toggle(
            alpaa_engine::questions::said::decisions_setting(),
            alpaa_engine::questions::said::decisions_setting_help(),
            "auto-answers",
            (on, s::smart_state(on)),
            Change::AutoAnswers(!on),
            cx,
        )
    }

    /// A section of one toggle: its sentence, and the toggle that applies `change`, on or not
    /// and the word that says so.
    fn toggle(
        &self,
        name: &'static str,
        body: &'static str,
        id: &'static str,
        (on, state): (bool, &'static str),
        change: Change,
        cx: &mut Context<Self>,
    ) -> Div {
        let muted = cx.theme().text_muted;
        Self::section(name, cx).child(
            div()
                .flex()
                .items_center()
                .gap(space::S3)
                .child(
                    // Shrinks and wraps, so the toggle beside it always shows.
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_scale(TextSize::Md)
                        .text_color(muted)
                        .child(body),
                )
                .child(
                    Button::new(id, state)
                        .variant(if on {
                            ButtonVariant::Primary
                        } else {
                            ButtonVariant::Secondary
                        })
                        .small()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            let engine = &this.model.read(cx).engine;
                            engine.apply_setting(change);
                            cx.notify();
                        })),
                ),
        )
    }
}
