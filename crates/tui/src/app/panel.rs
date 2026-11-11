//! The model's panel in the terminal, as in the window (Ctrl+P, a click on the card's model): the
//! speed in force (F goes to the next one the model declares), back to the defaults (R: the
//! model's default effort and the normal speed), the effort in force in bold over the model's
//! name, and a slider of the model's levels drawn in plain characters. Left and Right step the
//! effort (always a real level: there is no "default" one), Enter opens the model list, Escape
//! closes it; Alt+. and Alt+, (or . and ,) go to the next or previous model of the connector.

use alpaa_engine::connect::Offering;
use alpaa_engine::effort::{chosen, effort_at, step_effort};
use crossterm::event::{KeyCode, KeyEvent};

use super::App;
use super::overlay::{Overlay, Picker};
use crate::port::Port;

/// What a click on the panel chooses: the speed, the defaults, the model's name, then each stop
/// of the slider from `STOP` on.
pub const SPEED: usize = 0;
pub const RESET: usize = 1;
pub const MODEL: usize = 2;
pub const STOP: usize = 10;

/// The panel's key for the speed, and for the defaults, as its line of keys says them.
pub const SPEED_KEY: char = 'F';
pub const RESET_KEY: char = 'R';

impl<P: Port> App<P> {
    /// Ctrl+P and the card's model: the panel, or the list at once while no model is chosen.
    pub(crate) fn open_panel(&mut self) {
        if let Some(pick) = self.pick() {
            // Opened on its connector: a key its provider refused its list is read again.
            self.port.models_touched(&pick.connector);
            self.overlay = Some(Overlay::Panel);
        } else {
            self.open_models(false);
        }
    }

    /// The model list; `back`: opened from the panel, Escape goes back to it.
    pub(crate) fn open_models(&mut self, back: bool) {
        if let Some(pick) = self.pick().filter(|_| !back) {
            // As the panel: opened from it, the panel asked already.
            self.port.models_touched(&pick.connector);
        }
        let mut picker = Picker::new(&self.connectors, self.pick().as_ref(), &self.order);
        picker.back = back;
        self.overlay = Some(Overlay::Picker(picker));
    }

    /// The effort of the model shown, one level up (`up`) or down; nothing past either end.
    pub(crate) fn step_effort(&mut self, up: bool) {
        let Some(mut pick) = self.pick() else {
            return;
        };
        let Some(c) = self.connector_view(&pick.connector) else {
            return;
        };
        let o = Offering::of(c);
        if let Some(level) = step_effort(&o, &pick.model, pick.effort.as_deref(), up) {
            // The model's default level: the conversation follows its default again.
            pick.effort = chosen(&o, &pick.model, &level);
            self.choose(pick);
        }
    }

    /// The effort at stop `k` of the model shown (a click on the slider).
    fn effort_stop(&mut self, k: usize) {
        let Some(mut pick) = self.pick() else {
            return;
        };
        let Some(c) = self.connector_view(&pick.connector) else {
            return;
        };
        let o = Offering::of(c);
        let Some(level) = effort_at(&o, &pick.model, k) else {
            return;
        };
        let keep = chosen(&o, &pick.model, &level);
        if keep != pick.effort {
            pick.effort = keep;
            self.choose(pick);
        }
    }

    /// Back to the defaults for the model shown: its default effort, the normal speed.
    pub(crate) fn reset_options(&mut self) {
        let Some(mut pick) = self.pick() else {
            return;
        };
        if pick.effort.is_some() || pick.speed.is_some() {
            pick.effort = None;
            pick.speed = None;
            self.choose(pick);
        }
    }

    pub(super) fn panel_key(&mut self, k: KeyEvent) {
        match k.code {
            KeyCode::Left => self.step_effort(false),
            KeyCode::Right => self.step_effort(true),
            KeyCode::Enter => self.open_models(true),
            KeyCode::Esc => self.overlay = None,
            KeyCode::Char(c) if c.eq_ignore_ascii_case(&SPEED_KEY) => self.cycle_speed(),
            KeyCode::Char(c) if c.eq_ignore_ascii_case(&RESET_KEY) => self.reset_options(),
            // The next model's keys without Alt too, here: no field takes them.
            KeyCode::Char('.' | ';') => self.step_model(false),
            KeyCode::Char(',') => self.step_model(true),
            // Any other letter: the list, filtered by it (nothing typed is lost).
            KeyCode::Char(c) if !c.is_control() => {
                self.open_models(true);
                if let Some(Overlay::Picker(p)) = &mut self.overlay {
                    p.filter.insert(c.encode_utf8(&mut [0; 4]));
                    p.typed(&self.connectors);
                }
            }
            _ => {}
        }
    }

    /// A click on the panel: what `k` chooses.
    pub(super) fn panel_click(&mut self, k: usize) {
        match k {
            SPEED => self.cycle_speed(),
            RESET => self.reset_options(),
            MODEL => self.open_models(true),
            k if k >= STOP => self.effort_stop(k - STOP),
            _ => {}
        }
    }
}
