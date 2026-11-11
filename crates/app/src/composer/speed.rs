//! The speed of the model shown (docs/CONNECTORS.md §7), changed in a keystroke (`SPEED_KEYS`, the
//! palette) or from the panel's bolt: normal, then each speed the model declares
//! (`alpaa_engine::speed`). Only a model that declares more than its normal speed has one; the
//! composer's model button says it with a bolt when it is not normal, and the line under the
//! composer says why when a turn ran slower than asked.

use alpaa_core::{Pick, ULTRAFAST};
use alpaa_engine::connect::Offering;
use alpaa_engine::speed::next_speed;
use alpaa_ui::IconName;
use gpui::{App, Context};

use super::Composer;

/// The keys that change the speed, as the keymap binds them ("F" for fast, beside the effort's
/// Cmd/Ctrl+Shift+E).
pub const SPEED_KEYS: &str = "secondary-shift-f";

/// The quiet icon a speed shows with after the model's name: a filled bolt for fast, a filled
/// bolt with its outlined echo for ultrafast, a filled bolt for a faster tier of the provider's
/// own word; none for normal (the panel's toggle shows the outlined bolt then).
pub fn speed_icon(speed: Option<&str>) -> Option<IconName> {
    match speed {
        None => None,
        Some(ULTRAFAST) => Some(IconName::ZapEchoFilled),
        Some(_) => Some(IconName::ZapFilled),
    }
}

impl Composer {
    /// The model shown and its connector's offering, when the model runs at more than one speed.
    fn speed_of(&self, cx: &App) -> Option<Pick> {
        let pick = self.current_pick(cx)?;
        let model = self.model.read(cx);
        let c = model
            .connectors
            .iter()
            .find(|c| c.config.id == pick.connector)?;
        let speeds = Offering::of(c).speeds(&pick.model);
        (!speeds.is_empty()).then_some(pick)
    }

    /// The next speed of the model shown; false when it runs at one only.
    pub fn cycle_speed(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(pick) = self.speed_of(cx) else {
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
        let next = next_speed(&Offering::of(c), &pick.model, pick.speed.as_deref());
        model.engine.set_speed(self.draft_of.as_deref(), next);
        cx.notify();
        true
    }

    /// The speed of the model shown, as chosen (the palette).
    pub fn set_speed(&mut self, speed: Option<String>, cx: &mut Context<Self>) {
        let model = self.model.read(cx);
        model.engine.set_speed(self.draft_of.as_deref(), speed);
        cx.notify();
    }
}
