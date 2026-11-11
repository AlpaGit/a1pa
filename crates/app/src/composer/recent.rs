//! Back to a model the conversation ran on lately, in a keystroke (`NEXT_MODEL_KEYS`, and
//! `PREVIOUS_MODEL_KEYS` the other way, or the palette): the list and the going round are the
//! engine's (`alpaa_engine::recent`); the model picked keeps the effort set where it takes it,
//! as a pick in the picker does.

use alpaa_core::Pick;
use gpui::Context;

use super::Composer;

/// The keys that go to the next recent model, and to the one before: Alt+M, except on macOS,
/// where Option+M types a character in a text field (Ctrl is free there: Cmd is the
/// shortcuts' key).
#[cfg(not(target_os = "macos"))]
pub const NEXT_MODEL_KEYS: &str = "alt-m";
#[cfg(not(target_os = "macos"))]
pub const PREVIOUS_MODEL_KEYS: &str = "alt-shift-m";
#[cfg(target_os = "macos")]
pub const NEXT_MODEL_KEYS: &str = "ctrl-m";
#[cfg(target_os = "macos")]
pub const PREVIOUS_MODEL_KEYS: &str = "ctrl-shift-m";

impl Composer {
    /// The next model of the conversation's recent ones (`back`: the one before); false when
    /// it ran on no other.
    pub fn cycle_model(&mut self, back: bool, cx: &mut Context<Self>) -> bool {
        let Some(current) = self.current_pick(cx) else {
            return false;
        };
        let model = self.model.read(cx);
        let Some(id) = self.draft_of.clone() else {
            return false;
        };
        let engine = model.engine.clone();
        let next = self
            .recent_models
            .step(&id, &current, || engine.recent_models(&id), back);
        let Some((connector, model)) = next else {
            return false;
        };
        self.set_model(
            Pick {
                connector,
                model,
                effort: None,
                speed: None,
            },
            cx,
        );
        true
    }
}
