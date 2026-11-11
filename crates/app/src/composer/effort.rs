//! The reasoning effort of the model shown, changed in a keystroke (Cmd/Ctrl+Shift+E goes round
//! its levels; Left and Right on the panel, and the palette, one level up or down) or on the
//! panel's slider: its real levels only, least first (`alpaa_engine::effort`). The composer's
//! button says the level in force after the model's name, its default one when none is chosen.

use alpaa_core::Pick;
use alpaa_engine::connect::Offering;
use alpaa_engine::effort::{next_effort, step_effort};
use gpui::{App, Context};

use super::Composer;

/// The keys that change the effort, as the keymap binds them.
pub const EFFORT_KEYS: &str = "secondary-shift-e";

impl Composer {
    /// Whether the model shown takes effort levels (at an end of them, a step changes nothing,
    /// and nothing is said).
    pub fn takes_efforts(&self, cx: &App) -> bool {
        self.effort_of(cx).is_some()
    }

    /// The model shown, when it takes effort levels: its pick.
    fn effort_of(&self, cx: &App) -> Option<Pick> {
        let pick = self.current_pick(cx)?;
        let model = self.model.read(cx);
        let c = model
            .connectors
            .iter()
            .find(|c| c.config.id == pick.connector)?;
        Offering::of(c).takes_efforts(&pick.model).then_some(pick)
    }

    /// The next effort level for the model shown; false when it takes none.
    pub fn cycle_effort(&mut self, cx: &mut Context<Self>) -> bool {
        self.change_effort(cx, |o, pick| {
            next_effort(o, &pick.model, pick.effort.as_deref())
        })
    }

    /// One effort level up (`up`) or down for the model shown; false when it takes none, or is
    /// at that end already.
    pub fn step_effort(&mut self, up: bool, cx: &mut Context<Self>) -> bool {
        self.change_effort(cx, |o, pick| {
            step_effort(o, &pick.model, pick.effort.as_deref(), up)
        })
    }

    /// Sets the effort `to` says for the model shown (None: nothing to change).
    fn change_effort(
        &mut self,
        cx: &mut Context<Self>,
        to: impl FnOnce(&Offering<'_>, &Pick) -> Option<String>,
    ) -> bool {
        let Some(pick) = self.effort_of(cx) else {
            return false;
        };
        let model = self.model.read(cx);
        let Some(c) = model
            .connectors
            .iter()
            .find(|c| c.config.id == pick.connector)
        else {
            return false;
        };
        let o = Offering::of(c);
        let Some(next) = to(&o, &pick) else {
            return false;
        };
        // The model's default level chosen: the conversation follows its default again.
        let keep = alpaa_engine::effort::chosen(&o, &pick.model, &next);
        model.engine.set_effort(self.draft_of.as_deref(), keep);
        cx.notify();
        true
    }
}
