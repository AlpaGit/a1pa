//! The model list, opened from the panel's model name (`panel`) or from a card that offers
//! another model, in two steps (AGENTS.md §3, "Modèle et compte"): the accounts, each with its
//! usage gauge, its share used and when it is reset, then the models of the one chosen, under
//! its head (`pick_accounts`); driven from its filter. The first nine lines are picked by
//! Cmd/Ctrl+1 to 9. In each connector, the models starred come first; a model hidden leaves the
//! list, the notice can bring it back, and so can the settings (`alpaa_engine::picks`). Picking
//! a model keeps the effort and the speed where it takes them, and closes the list and the panel.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Instant;

use alpaa_core::Pick;
use alpaa_engine::connect::Offering;
use alpaa_ui::{size, space};
use gpui::{App, Context, IntoElement, Pixels, Styled, canvas};

/// Where the composer's card was last drawn in the window: what floats above it grows up to its
/// top and no further, and a narrow card leaves the model's effort out of its button. Shared on
/// one thread: the card's probe writes it as the frame is laid out, the next render reads it.
pub(super) type CardTop = Rc<Cell<Option<gpui::Bounds<Pixels>>>>;

/// Whether the card, as last drawn, is narrow (a narrow window with its list open): its model's
/// button leaves the effort to its panel, and the mode's button leaves the row.
pub(super) fn narrow(card: Option<gpui::Bounds<Pixels>>) -> bool {
    card.is_some_and(|card| card.size.width < size::COMPOSER_NARROW)
}

use super::Composer;
use super::pick_list::label_on;
use super::pick_presets::Choice;
use crate::strings as s;

/// What the composer's button says: the model's name, the effort in force in a quieter word
/// (none for a model without levels), the icon of its speed when it is not normal, and all of it
/// in words for the tooltip, its account too.
pub(super) struct ModelLabel {
    pub name: String,
    pub detail: Option<String>,
    pub speed: Option<alpaa_ui::IconName>,
    pub words: String,
}

impl Composer {
    /// The list of models, over the panel when it is open: its filter takes the keys.
    pub fn open_model_list(&mut self, window: &mut gpui::Window, cx: &mut Context<Self>) {
        if self.picker_open {
            return;
        }
        self.picker_open = true;
        self.stash_menu = None;
        self.recall = None;
        self.goto = None;
        // Opened on the conversation's connector: a key its provider refused its list is read
        // again (`Engine::models_touched`; the panel's own opening asked already, within the
        // minute, so this asks nothing more).
        if let Some(pick) = self.current_pick(cx) {
            self.model.read(cx).engine.models_touched(&pick.connector);
        }
        if self.panel.is_none() {
            // One menu at a time above the field.
            self.close_mode_menu(window, cx);
        }
        // The accounts first, the conversation's highlighted.
        self.picker_account = None;
        self.enter_picker(window, cx);
        // The list keeps its order while it is open: a star moves its model next time.
        self.picker_favorites = Some(self.model.read(cx).engine.config().favorite_models);
        self.picker_sel = self.current_place(cx).unwrap_or(0);
        self.reveal_pick(cx);
        cx.notify();
    }

    /// Where the model in use sits among the list's lines, or its account among the accounts.
    pub(super) fn current_place(&self, cx: &App) -> Option<usize> {
        let current = self.current_pick(cx)?;
        let model = self.model.read(cx);
        let c = model
            .connectors
            .iter()
            .find(|c| c.config.id == current.connector)?;
        let o = Offering::of(c);
        self.choices(cx).iter().position(|ch| match ch {
            Choice::Model(p) => {
                p.connector == current.connector && o.same(&p.model, &current.model)
            }
            Choice::Account(id) => *id == current.connector,
            Choice::Preset(_) => false,
        })
    }

    pub(super) fn close_picker(&mut self, cx: &mut Context<Self>) {
        if self.picker_open {
            self.picker_open = false;
            self.picker_account = None;
            self.picker_closed_at = Some(Instant::now());
            cx.notify();
        }
    }

    /// Picks a model from the list: the list and the panel close (`set_model`). The next message
    /// goes to it alone.
    pub(super) fn pick(&mut self, pick: Pick, window: &mut gpui::Window, cx: &mut Context<Self>) {
        self.clear_also();
        self.set_model(pick, cx);
        self.close_model_menus(window, cx);
    }

    /// Sets the model: the effort and the speed set stay where the model picked takes them. An
    /// open panel stays, and shows the new model's options (Alt+. and Alt+, while it is open).
    pub(super) fn set_model(&mut self, pick: Pick, cx: &mut Context<Self>) {
        let pick = self.carried(pick, cx);
        let model = self.model.read(cx);
        // Copied: the conversation's id, read past the model's borrow (a short id).
        let id = self.draft_of.clone();
        // Shared: the engine, called past the model's borrow.
        let engine = std::sync::Arc::clone(&model.engine);
        match id {
            Some(id) => engine.set_pick(&id, pick),
            None => {
                // One of its models chosen, as `set_pick` tells it.
                engine.models_touched(&pick.connector);
                engine.set_config(|c| c.default_pick = Some(pick));
            }
        }
        cx.notify();
    }

    /// Notes where the card's top is drawn (`CardTop`): a probe over the card, drawing nothing.
    /// The card crossing the narrow width (the list or a pane opened, the window resized): the
    /// frame that finds it is drawn as the card was, and the next one, asked for at once, as it
    /// is (`narrow`): its width is known only once laid out, after its render.
    pub(super) fn card_probe(&self) -> impl IntoElement + use<> {
        // Shared: the probe writes it in the frame's layout, the next render reads it.
        let top = Rc::clone(&self.card_top);
        canvas(
            move |bounds, window, _| {
                if narrow(top.get()) != narrow(Some(bounds)) {
                    window.request_animation_frame();
                }
                top.set(Some(bounds));
            },
            |_, _, _, _| {},
        )
        .absolute()
        .size_full()
    }

    /// The room above the card for what floats there: the window's margin and its own gap
    /// under it taken off, never less than a few rows.
    pub(super) fn room_above(&self) -> Option<Pixels> {
        let top = self.card_top.get()?.origin.y;
        Some((top - space::S2 * 3.).max(size::ROW * 4.))
    }

    /// `room_above` for what floats from the card's top less its lift (over the folder chip
    /// while it shows), under the title bar: a menu never covers the window's buttons.
    pub(super) fn room_over(&self, window: &gpui::Window) -> Option<Pixels> {
        self.room_above()
            .map(|room| (room + self.float_lift(window) - size::TITLEBAR).max(size::ROW * 4.))
    }

    /// The settings as the open list orders its models: the stars it opened with.
    pub(super) fn order_config(&self, cx: &App) -> alpaa_engine::config::Config {
        let mut cfg = self.model.read(cx).engine.config();
        if let Some(stars) = self.picker_favorites.as_ref().filter(|_| self.picker_open) {
            cfg.favorite_models = stars.clone();
        }
        cfg
    }

    /// What the current conversation runs on.
    pub(super) fn current_pick(&self, cx: &App) -> Option<Pick> {
        let model = self.model.read(cx);
        self.draft_of
            .as_ref()
            .and_then(|id| model.meta(id))
            .and_then(|m| m.pick.clone())
            .or_else(|| model.engine.config().default_pick)
    }

    /// The button's words: the model, the effort in force, the speed; its account too in the
    /// tooltip, when there are several.
    pub(super) fn picker_label(&self, cx: &App) -> ModelLabel {
        let model = self.model.read(cx);
        let Some(p) = self.current_pick(cx) else {
            // Owned: the button and its tooltip each keep their words (one short line).
            let name = s::pick_model().to_string();
            return ModelLabel {
                words: name.clone(),
                name,
                detail: None,
                speed: None,
            };
        };
        let c = model.connectors.iter().find(|c| c.config.id == p.connector);
        let name = match c {
            _ if p.model.is_empty() => s::model().to_string(),
            Some(c) => label_on(c, &p.model),
            None => crate::connect::model_label(&p.model),
        };
        let o = c.map(Offering::of);
        let level = o.and_then(|o| o.effort_in_force(&p.model, p.effort.as_deref()));
        let detail = level.map(alpaa_engine::effort::level_name);
        // In the words' run: "Opus 5.5 on Claude perso, high, fast".
        let speed_name = p.speed.as_deref().map(|sp| {
            let said = o.and_then(|o| o.speed_name(&p.model, sp));
            alpaa_engine::speed::name(Some(sp), said).to_lowercase()
        });
        let mut words = match c {
            Some(c) if model.connectors.len() > 1 => s::pick_label()
                .replace("{model}", &name)
                .replace("{account}", &c.config.name),
            // Owned: the tooltip's words grow from the name, which the button keeps as it is.
            _ => name.clone(),
        };
        let effort = level.map(s::effort_word);
        for more in effort.into_iter().chain(speed_name.as_deref()) {
            words = alpaa_engine::speed::speed_with()
                .replace("{model}", &words)
                .replace("{speed}", more);
        }
        // Other models get the next message too: how many after the name, which in the tooltip.
        let others = self.also_picks(cx).len();
        let name = if others > 0 {
            // Allocated: the button's words, once per frame drawn while others are picked.
            format!("{name} +{others}")
        } else {
            name
        };
        if let Some(also) = self.also_status(cx) {
            // Allocated: the tooltip's two sentences.
            words = format!("{words}. {also}");
        }
        // Where the last turn's context went, in one line (the inspector says it whole).
        if let Some(spread) = model
            .thread_of(self.draft_of.as_deref())
            .and_then(|t| t.spreads.of(alpaa_engine::context::Call::Turn))
        {
            // Allocated: the tooltip's words and the line after them.
            words = format!("{words}. {}", alpaa_engine::context::said::summary(spread));
        }
        ModelLabel {
            speed: super::speed_icon(p.speed.as_deref()),
            name,
            detail,
            words,
        }
    }
}
