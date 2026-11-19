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
use alpaa_engine::picks::is_favorite;
use alpaa_ui::{ActiveTheme, Button, IconName, Popover, StyledExt, TextSize, size, space};
use gpui::{
    App, Context, Div, InteractiveElement, IntoElement, ParentElement, Pixels,
    StatefulInteractiveElement, Styled, canvas, div, prelude::FluentBuilder,
};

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
use super::pick_list::{PickEntry, label_on};
use super::pick_presets::Choice;
use super::pick_rows::RowState;
use crate::actions::{
    ConfirmItem, DropItem, FavoriteItem, NextConnector, OpenConversation1, OpenConversation2,
    OpenConversation3, OpenConversation4, OpenConversation5, OpenConversation6, OpenConversation7,
    OpenConversation8, OpenConversation9, PreviousConnector, SelectNextItem, SelectPreviousItem,
    ToggleItem,
};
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

    /// While the list is open, the filter's keys drive it: arrows and Enter; Cmd/Ctrl+1 to 9
    /// pick the first nine lines (the keys that open the N-th conversation elsewhere);
    /// Cmd/Ctrl+Shift+Up and Down go to the connector before or after.
    pub(super) fn picker_keys(&self, d: Div, cx: &mut Context<Self>) -> Div {
        d.on_action(cx.listener(|this, _: &SelectNextItem, _, cx| {
            let n = this.choices(cx).len();
            this.picker_sel = (this.picker_sel + 1).min(n.saturating_sub(1));
            this.reveal_pick(cx);
            cx.notify();
        }))
        .on_action(cx.listener(|this, _: &SelectPreviousItem, _, cx| {
            this.picker_sel = this.picker_sel.saturating_sub(1);
            this.reveal_pick(cx);
            cx.notify();
        }))
        .on_action(cx.listener(|this, _: &ConfirmItem, window, cx| {
            if let Some(ch) = this.choices(cx).into_iter().nth(this.picker_sel) {
                this.choose(ch, window, cx);
            }
        }))
        // Shift+Enter: the highlighted model gets the next message too, or no longer.
        .on_action(cx.listener(|this, _: &ToggleItem, _, cx| {
            if let Some(p) = this.highlighted_model(cx) {
                this.toggle_also(p, cx);
            }
        }))
        .on_action(cx.listener(|this, _: &FavoriteItem, _, cx| {
            if let Some(p) = this.highlighted_model(cx) {
                this.star(&p, cx);
            }
        }))
        .on_action(cx.listener(|this, _: &DropItem, window, cx| {
            if let Some(p) = this.highlighted_model(cx) {
                this.hide(&p, window, cx);
            }
        }))
        // Among an account's models, the next account's; elsewhere, the next connector's models.
        .on_action(cx.listener(|this, _: &NextConnector, w, cx| {
            if !this.step_account(true, w, cx) {
                this.picker_jump(true, cx)
            }
        }))
        .on_action(cx.listener(|this, _: &PreviousConnector, w, cx| {
            if !this.step_account(false, w, cx) {
                this.picker_jump(false, cx)
            }
        }))
        .on_action(cx.listener(|this, _: &OpenConversation1, w, cx| this.pick_nth(1, w, cx)))
        .on_action(cx.listener(|this, _: &OpenConversation2, w, cx| this.pick_nth(2, w, cx)))
        .on_action(cx.listener(|this, _: &OpenConversation3, w, cx| this.pick_nth(3, w, cx)))
        .on_action(cx.listener(|this, _: &OpenConversation4, w, cx| this.pick_nth(4, w, cx)))
        .on_action(cx.listener(|this, _: &OpenConversation5, w, cx| this.pick_nth(5, w, cx)))
        .on_action(cx.listener(|this, _: &OpenConversation6, w, cx| this.pick_nth(6, w, cx)))
        .on_action(cx.listener(|this, _: &OpenConversation7, w, cx| this.pick_nth(7, w, cx)))
        .on_action(cx.listener(|this, _: &OpenConversation8, w, cx| this.pick_nth(8, w, cx)))
        .on_action(cx.listener(|this, _: &OpenConversation9, w, cx| this.pick_nth(9, w, cx)))
    }

    /// The `n`-th line of the list (from 1), the digit it shows while Cmd/Ctrl is held; nothing
    /// past its end.
    fn pick_nth(&mut self, n: usize, window: &mut gpui::Window, cx: &mut Context<Self>) {
        if let Some(ch) = n
            .checked_sub(1)
            .and_then(|k| self.choices(cx).into_iter().nth(k))
        {
            self.choose(ch, window, cx);
        }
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

    /// The highlight goes to the first model of the connector after (or before) its own.
    fn picker_jump(&mut self, down: bool, cx: &mut Context<Self>) {
        let picks = self.picks(cx);
        // The presets before the models: from one, down is the first model.
        let presets = self.choices(cx).len() - picks.len();
        let jump = match self.picker_sel.checked_sub(presets) {
            Some(at) => connector_jump(&picks, at, down).map(|k| k + presets),
            None => (down && !picks.is_empty()).then_some(presets),
        };
        if let Some(k) = jump {
            self.picker_sel = k;
            self.reveal_pick(cx);
            cx.notify();
        }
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

    pub(super) fn render_picker(
        &self,
        window: &gpui::Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let current = self.current_pick(cx);
        // Cloned: the rows are drawn with `cx` lent to their listeners, so not borrowed from the
        // model (a few connectors, while the list is open).
        let connectors = self.model.read(cx).connectors.clone();
        let live = self.model.read(cx).engine.config();
        let now = chrono::Utc::now().timestamp_millis();
        let (entries, more) = self.pick_entries(cx);
        let found = entries.iter().any(|e| {
            matches!(
                e,
                PickEntry::Model(..) | PickEntry::Preset(_) | PickEntry::Account(_)
            )
        });
        // In an account's models, the way back to the accounts, before the filter.
        let back = self.chosen_account(cx).is_some() && connectors.len() > 1;
        let digits = alpaa_ui::shortcut_hints(cx);
        // Its children are the entries, one each: the highlight is scrolled to by its place. At
        // most half the window, and the only part that gives up room: the filter, the lines
        // under the list and the buttons always show, down to the smallest window, and the
        // field is never covered.
        let half = window.viewport_size().height * 0.5;
        let mut list = div()
            .id("picker-list")
            .flex()
            .flex_col()
            .flex_shrink()
            .min_h_0()
            .max_h(half.min(size::PALETTE_HEIGHT))
            .overflow_y_scroll()
            .track_scroll(&self.picker_scroll);
        let mut k = 0;
        // What the providers say of the models listed: the highlighted one's, whole, under the
        // list, in a room kept while any of them says something (nothing moves as it changes).
        let mut any_about = false;
        let mut sel_about = None;
        for (row, entry) in entries.iter().enumerate() {
            match entry {
                PickEntry::Presets => list = list.child(self.render_presets_head(cx)),
                PickEntry::Preset(p) => {
                    let digit = (digits && k < 9).then_some(k + 1);
                    // Its note shows where a model's description does, under the list, for the
                    // highlight as for the pointer.
                    let note = p.when.trim();
                    any_about |= !note.is_empty();
                    if k == self.picker_sel && !note.is_empty() {
                        // Owned: drawn under the list.
                        sel_about = Some(note.to_string());
                    }
                    list = list.child(self.render_preset_row(p, k == self.picker_sel, digit, cx));
                    k += 1;
                }
                PickEntry::Account(ci) => {
                    let c = &connectors[*ci];
                    let state = super::pick_accounts::AccountState {
                        highlighted: k == self.picker_sel,
                        selected: current.as_ref().is_some_and(|p| p.connector == c.config.id),
                        digit: (digits && k < 9).then_some(k + 1),
                    };
                    list = list.child(self.render_account_row(c, state, now, &live, cx));
                    k += 1;
                }
                PickEntry::Connector(ci) => {
                    list = list.child(self.render_head(&connectors[*ci], row == 0, now, &live, cx));
                }
                PickEntry::Model(ci, pick) => {
                    let c = &connectors[*ci];
                    let o = Offering::of(c);
                    let state = RowState {
                        highlighted: k == self.picker_sel,
                        selected: current.as_ref().is_some_and(|p| {
                            p.connector == pick.connector && o.same(&p.model, &pick.model)
                        }),
                        also: self.also_has(pick, cx),
                        favorite: is_favorite(&live, &pick.connector, &pick.model),
                        digit: (digits && k < 9).then_some(k + 1),
                    };
                    let about = o.about(&pick.model);
                    any_about |= about.is_some();
                    list =
                        list.child(self.render_pick_row(c, pick, state, about.as_deref(), now, cx));
                    if k == self.picker_sel {
                        sel_about = about;
                    }
                    k += 1;
                }
            }
        }
        let mut popover = Popover::new().width(size::PICKER_WIDTH);
        if let Some(room) = self.room_over(window) {
            popover = popover.max_height(room);
        }
        let mut col = popover
            // Its text lines up with the models' names; the choice saved as a preset at its end,
            // a quiet button (and the palette).
            .child(
                div()
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap(space::S1)
                    .pl(if back { space::S1 } else { space::S3 })
                    .pr(space::S1)
                    .py(space::S1)
                    .when(back, |d| {
                        d.child(
                            alpaa_ui::IconButton::new(
                                "picker-back",
                                IconName::ChevronLeft,
                                s::picker_accounts(),
                            )
                            .tab_stop(false)
                            .on_click(cx.listener(
                                |this, _, window, cx| {
                                    this.back_to_accounts(window, cx);
                                },
                            )),
                        )
                    })
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .py(space::S1)
                            .child(self.picker_filter.clone()),
                    )
                    .child(
                        alpaa_ui::IconButton::new(
                            "picker-save-preset",
                            IconName::ListPlus,
                            alpaa_engine::presets::preset_save(),
                        )
                        .tab_stop(false)
                        .on_click(cx.listener(|this, _, _, cx| this.save_as_preset(cx))),
                    ),
            )
            .child(list);
        if any_about {
            // Apart from the last connector's lines above it: a hairline, as a menu's sections.
            col = col
                .child(
                    div()
                        .flex_none()
                        .mt(space::S1)
                        .mx(space::S2)
                        .h(size::HAIRLINE)
                        .bg(cx.theme().border),
                )
                .child(
                    div()
                        .flex_none()
                        .h(TextSize::Xs.line_height() * 2. + space::S2)
                        .overflow_hidden()
                        .px(space::S3)
                        .pt(space::S2)
                        .text_scale(TextSize::Xs)
                        .text_color(cx.theme().text_muted)
                        .children(sel_about),
                );
        }
        if !found && !self.picker_filter.read(cx).text().trim().is_empty() {
            col = col.child(picker_line(s::picker_no_match().to_string(), cx));
        }
        if more > 0 {
            let line = s::picker_more().replace("{n}", &more.to_string());
            col = col.child(picker_line(line, cx));
        }
        // What Shift does, while more than one model is listed (a preset is no model).
        if self.picks(cx).len() > 1 {
            col = col.child(picker_line(s::also_hint().to_string(), cx));
        }
        col.child(div().flex_none().h(space::S1))
            .children(self.render_smart_row(cx))
            .child(
                div().flex_none().px(space::S1).pb(space::S1).child(
                    Button::new("picker-add", s::add_connector())
                        .ghost()
                        .small()
                        .icon(IconName::Plus)
                        .full_width()
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.close_model_menus(window, cx);
                            if let Some(f) = &this.on_settings {
                                f(window, cx);
                            }
                        })),
                ),
            )
    }
}

/// A quiet line under the list: nothing found, or how many more there are.
fn picker_line(text: String, cx: &App) -> Div {
    div()
        .flex_none()
        .px(space::S3)
        .py(space::S1)
        .text_scale(TextSize::Xs)
        .text_color(cx.theme().text_faint)
        .child(text)
}

/// Where the highlight goes from `at` to the first model of the next connector (or the
/// previous one), among `picks` in the list's order; None at either end.
fn connector_jump(picks: &[Pick], at: usize, down: bool) -> Option<usize> {
    let here = &picks.get(at)?.connector;
    let start = picks.iter().position(|p| &p.connector == here)?;
    if down {
        picks[start..]
            .iter()
            .position(|p| &p.connector != here)
            .map(|k| start + k)
    } else {
        let before = &picks.get(start.checked_sub(1)?)?.connector;
        picks.iter().position(|p| &p.connector == before)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(c: &str, m: &str) -> Pick {
        Pick {
            connector: c.into(),
            model: m.into(),
            effort: None,
            speed: None,
        }
    }

    /// From anywhere in a connector's models, the jump lands on the first model of the next
    /// connector, or of the one before; nothing past either end.
    #[test]
    fn the_jump_goes_to_the_first_model_of_the_next_connector() {
        let picks = [
            p("a", "1"),
            p("a", "2"),
            p("b", "1"),
            p("c", "1"),
            p("c", "2"),
        ];
        assert_eq!(connector_jump(&picks, 1, true), Some(2));
        assert_eq!(connector_jump(&picks, 2, true), Some(3));
        assert_eq!(connector_jump(&picks, 4, true), None);
        assert_eq!(connector_jump(&picks, 4, false), Some(2));
        assert_eq!(connector_jump(&picks, 2, false), Some(0));
        assert_eq!(connector_jump(&picks, 0, false), None);
    }
}
