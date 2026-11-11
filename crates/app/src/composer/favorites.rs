//! Favorite and hidden models, from the open picker (`alpaa_engine::picks`): a star puts a model
//! first in its connector's list (Cmd/Ctrl+D, or its button), hiding takes it out (Shift+Delete,
//! or its button) and the notice can bring it back, so can the settings.

use alpaa_core::Pick;
use alpaa_engine::picks::is_favorite;
use gpui::{App, Context};

use super::Composer;
use super::pick_presets::Choice;

/// Tells the workspace a model was hidden (connector, model): its notice can bring it back.
pub type HiddenHook = Option<Box<dyn Fn(String, String, &mut gpui::Window, &mut App)>>;

impl Composer {
    /// Stars a model (first in its connector's list), or no longer; the highlight follows it.
    pub(super) fn star(&mut self, p: &Pick, cx: &mut Context<Self>) {
        let engine = self.model.read(cx).engine.clone();
        let on = !is_favorite(&engine.config(), &p.connector, &p.model);
        engine.star_model(&p.connector, &p.model, on);
        // Among every line, the presets first.
        if let Some(k) = self
            .choices(cx)
            .iter()
            .position(|c| matches!(c, Choice::Model(x) if x == p))
        {
            self.picker_sel = k;
        }
        cx.notify();
    }

    /// Hides a model from the picker; the notice can bring it back.
    pub(super) fn hide(&mut self, p: &Pick, window: &mut gpui::Window, cx: &mut Context<Self>) {
        self.model
            .read(cx)
            .engine
            .hide_model(&p.connector, &p.model, true);
        let n = self.choices(cx).len();
        self.picker_sel = self.picker_sel.min(n.saturating_sub(1));
        if let Some(f) = &self.on_hidden {
            f(p.connector.clone(), p.model.clone(), window, cx);
        }
        cx.notify();
    }
}
