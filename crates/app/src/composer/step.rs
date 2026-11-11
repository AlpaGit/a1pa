//! The next model of the conversation's connector, or the one before, in a keystroke, without
//! opening the picker (`STEP_MODEL_KEYS`, `STEP_BACK_MODEL_KEYS`, or the palette): the picker's
//! order (starred first, hidden ones left out), round from one end to the other
//! (`alpaa_engine::picks::neighbor`). The model reached keeps the effort and the speed set where
//! it takes them, as a pick in the picker does.

use alpaa_core::Pick;
use alpaa_engine::connect::Offering;
use alpaa_engine::picks::{neighbor, ordered};
use gpui::Context;

use super::Composer;

/// The keys that go to the next model of the connector, and to the one before: Alt with the keys
/// of `>` and `<` (on a French keyboard, `;` beside `,`), except on macOS, where Option types a
/// character in a text field and Ctrl is free (as for the recent model's keys).
#[cfg(not(target_os = "macos"))]
pub const STEP_MODEL_KEYS: &str = "alt-.";
#[cfg(not(target_os = "macos"))]
pub const STEP_MODEL_KEYS_AZERTY: &str = "alt-;";
#[cfg(not(target_os = "macos"))]
pub const STEP_BACK_MODEL_KEYS: &str = "alt-,";
#[cfg(target_os = "macos")]
pub const STEP_MODEL_KEYS: &str = "ctrl-.";
#[cfg(target_os = "macos")]
pub const STEP_MODEL_KEYS_AZERTY: &str = "ctrl-;";
#[cfg(target_os = "macos")]
pub const STEP_BACK_MODEL_KEYS: &str = "ctrl-,";

impl Composer {
    /// Picks a model from elsewhere (the palette), as the list would.
    pub fn pick_model(&mut self, pick: Pick, cx: &mut Context<Self>) {
        self.set_model(pick, cx);
    }

    /// The next model of the conversation's connector (`back`: the one before); false when it
    /// has no other.
    pub fn step_model(&mut self, back: bool, cx: &mut Context<Self>) -> bool {
        let Some(current) = self.current_pick(cx) else {
            return false;
        };
        let cfg = self.model.read(cx).engine.config();
        let model = self.model.read(cx);
        let Some(c) = model
            .connectors
            .iter()
            .find(|c| c.config.id == current.connector)
        else {
            return false;
        };
        let o = Offering::of(c);
        let models = ordered(&c.config.id, &o.models(), &cfg);
        let Some(next) = neighbor(&models, &current.model, back, |a, b| o.same(a, b)) else {
            return false;
        };
        let pick = Pick {
            // Owned: the pick goes to the engine.
            connector: current.connector.clone(),
            model: next.to_string(),
            effort: None,
            speed: None,
        };
        self.set_model(pick, cx);
        true
    }
}
