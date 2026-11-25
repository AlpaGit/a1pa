//! The model's panel, opened from the composer's one button (and Cmd/Ctrl+/): compact, above the
//! field, never over it. Its top row: the speed's bolt at the left edge (a click goes to the next
//! speed the model declares; its tooltip says the speed and its price; the slot kept empty for a
//! model with one speed), the effort in force in big words in the middle, in the signature color
//! (always a real level: there is no "default" one, `Offering::effort_in_force`), and back to the
//! defaults at the right edge (the model's default effort, the normal speed). Under the level,
//! the model's name, which opens the model list (`picker`); at its foot, a slider with a stop
//! per level of the model, and under it, for a model that searches its memory on its own only
//! from some effort, from which (`effort::recall_note`). The panel takes the keys while it is
//! open: Left and Right step the effort, Enter opens the list, Escape closes it; the window's
//! own keys (the speed, the next model) still work.

use std::time::{Duration, Instant};

use alpaa_engine::connect::Offering;
use alpaa_engine::effort::{chosen, effort_none, level_name, recall_note};
use alpaa_ui::components::menu::{Cancel, Confirm};
use alpaa_ui::{
    ActiveTheme, Button, ButtonSize, IconButton, IconName, Popover, StepSlider, StyledExt,
    TextSize, size, space,
};
use gpui::{
    AnyElement, Context, FocusHandle, FontWeight, InteractiveElement, IntoElement, ParentElement,
    SharedString, Styled, Window, div, prelude::FluentBuilder,
};

use super::Composer;
use super::pick_list::label_on;
use crate::strings as s;

/// The keys that open the model's panel, as the keymap binds them.
pub const MODEL_KEYS: &str = "secondary-/";

/// A click on the button right after a click outside closed the panel does not open it again.
const REOPEN_AFTER: Duration = Duration::from_millis(300);

/// The least size of the effort in big words, in pixels: large text by WCAG's measure (14 pt
/// bold), so that its signature color may stand at 3:1 at any text scale.
const LARGE_BOLD: f32 = 18.7;

/// The panel while it is open: its focus, and where the focus goes back when it closes.
pub(super) struct ModelPanel {
    pub(super) focus: FocusHandle,
    restore: Option<FocusHandle>,
    /// The agent's profiles show in the panel's place, this row highlighted (`profile`).
    pub(super) profiles: Option<usize>,
    /// The profiles' scroll, when the window is too low for them all: the highlighted row shows.
    pub(super) profiles_scroll: gpui::ScrollHandle,
}

impl Composer {
    /// The composer's button and Cmd/Ctrl+/: the panel opens, or closes (with the list over it).
    /// With no model yet, the list opens at once: there is nothing else to show.
    pub fn open_picker(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self
            .picker_closed_at
            .take()
            .is_some_and(|t| t.elapsed() < REOPEN_AFTER)
        {
            return;
        }
        if self.panel.is_some() || self.picker_open {
            self.close_model_menus(window, cx);
            return;
        }
        let Some(pick) = self.current_pick(cx) else {
            self.open_model_list(window, cx);
            return;
        };
        // Opened on its connector: a key its provider refused its list is read again.
        self.model.read(cx).engine.models_touched(&pick.connector);
        // One menu at a time above the field.
        self.close_mode_menu(window, cx);
        self.close_stash(cx);
        self.close_adds(window, cx);
        let restore = window.focused(cx);
        let focus = cx.focus_handle();
        window.focus(&focus);
        self.panel = Some(ModelPanel {
            focus,
            restore,
            profiles: None,
            profiles_scroll: gpui::ScrollHandle::new(),
        });
        cx.notify();
    }

    /// The panel's focus again (back from the list).
    pub(super) fn focus_panel(&self, window: &mut Window) -> bool {
        match &self.panel {
            Some(p) => {
                window.focus(&p.focus);
                true
            }
            None => false,
        }
    }

    /// The panel and the list over it close; the focus goes back where it was before.
    pub(super) fn close_model_menus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let list_keys = self.picker_open && self.filter_has_keys(window, cx);
        self.close_picker(cx);
        // A connector head's menu goes with its list.
        if let Some(menu) = self.rotation_menu.take() {
            menu.close(window, cx);
        }
        if let Some(panel) = self.panel.take() {
            self.picker_closed_at = Some(Instant::now());
            let kept = list_keys || panel.focus.contains_focused(window, cx);
            match panel.restore.filter(|_| kept) {
                Some(f) => window.focus(&f),
                None if kept => self.focus(window, cx),
                None => {}
            }
        } else if list_keys {
            self.focus(window, cx);
        }
        cx.notify();
    }

    /// Back to the defaults for the model shown, in one change: its default effort, the normal
    /// speed (the panel's button, Delete on the panel, the palette). Nothing to do: nothing done.
    pub fn reset_options(&mut self, cx: &mut Context<Self>) {
        let Some(mut pick) = self.current_pick(cx) else {
            return;
        };
        if pick.effort.is_none() && pick.speed.is_none() {
            return;
        }
        pick.effort = None;
        pick.speed = None;
        let model = self.model.read(cx);
        // Shared, not copied: the engine's handle (one `Arc` inside), lent while it takes the
        // pick; the id copied past the model's borrow.
        let engine = model.engine.clone();
        match self.draft_of.clone() {
            Some(id) => engine.set_pick(&id, pick),
            None => engine.set_config(|c| c.default_pick = Some(pick)),
        }
        cx.notify();
    }

    /// The effort at stop `k` of the model shown (the slider).
    fn set_effort_stop(&mut self, k: usize, cx: &mut Context<Self>) {
        let Some(pick) = self.current_pick(cx) else {
            return;
        };
        let model = self.model.read(cx);
        let Some(c) = model
            .connectors
            .iter()
            .find(|c| c.config.id == pick.connector)
        else {
            return;
        };
        let o = Offering::of(c);
        let Some(level) = alpaa_engine::effort::effort_at(&o, &pick.model, k) else {
            return;
        };
        // The model's default level chosen: the conversation follows its default again.
        let keep = chosen(&o, &pick.model, &level);
        if o.effort_in_force(&pick.model, pick.effort.as_deref()) != Some(level.as_str())
            || keep != pick.effort
        {
            model.engine.set_effort(self.draft_of.as_deref(), keep);
            cx.notify();
        }
    }

    /// The panel, while it is open and the list is not over it.
    pub(super) fn render_panel(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        // Shared, not copied: a focus handle the element tracks.
        let focus = self.panel.as_ref()?.focus.clone();
        if self.picker_open {
            return None;
        }
        if let Some(sel) = self.panel.as_ref()?.profiles {
            match self.render_profiles(focus.clone(), sel, window, cx) {
                Some(list) => return Some(list),
                // The agent offers none any more: the panel again.
                None => {
                    if let Some(p) = self.panel.as_mut() {
                        p.profiles = None;
                    }
                }
            }
        }
        let profile = self.render_profile_button(cx);
        let pick = self.current_pick(cx)?;
        let theme = cx.theme().clone();
        let model = self.model.read(cx);
        let several = model.connectors.len() > 1;
        let c = model
            .connectors
            .iter()
            .find(|c| c.config.id == pick.connector);
        let o = c.map(Offering::of);
        // Read once a drawing: its levels, the one in force, its default, its speeds.
        let levels = o.map(|o| o.efforts(&pick.model)).unwrap_or_default();
        let at = o.and_then(|o| o.effort_in_force(&pick.model, pick.effort.as_deref()));
        let default = o.and_then(|o| o.default_effort(&pick.model));
        let speeds = o.map(|o| o.speeds(&pick.model)).unwrap_or_default();
        // A model nothing here speaks of yet (an account's, before its offer is read again):
        // the level the conversation keeps, no slider, and no "no levels" it may not mean.
        let known = o.is_some_and(|o| o.knows(&pick.model) || o.takes_efforts(&pick.model));
        let shown = at.or(pick.effort.as_deref().filter(|_| !known));
        // What a reset would change: a level or a speed the conversation chose.
        let resettable = pick.effort.is_some() || pick.speed.is_some();
        // Owned: the button and its tooltip each keep the model's name (a short line).
        let name = match c {
            _ if pick.model.is_empty() => s::model().to_string(),
            Some(c) => label_on(c, &pick.model),
            None => crate::connect::model_label(&pick.model),
        };
        // Cloned: the button keeps the account's name (a few words).
        let account = c.filter(|_| several).map(|c| c.config.name.clone());
        // The speed's bolt: its tooltip says the speed in force and what it costs.
        let speed = (!speeds.is_empty()).then(|| {
            let sp = pick.speed.as_deref();
            let said = sp.and_then(|x| o.and_then(|o| o.speed_name(&pick.model, x)));
            let named = alpaa_engine::speed::name(sp, said);
            let price = sp
                .and_then(|x| o.and_then(|o| alpaa_engine::speed::price_line(&o, &pick.model, x)));
            // Allocated: the tooltip's line, made where it is drawn.
            let tip = price.unwrap_or_else(|| s::speed_entry().replace("{speed}", named));
            IconButton::new(
                "panel-speed",
                super::speed_icon(sp).unwrap_or(IconName::Zap),
                tip,
            )
            .size(ButtonSize::Sm)
            .selected(sp.is_some())
            .shortcut(super::SPEED_KEYS)
            .on_click(cx.listener(|this, _, _, cx| {
                this.cycle_speed(cx);
            }))
        });
        // Allocated: the tooltip's line, made where it is drawn.
        let reset_tip = match default {
            Some(level) => s::panel_reset().replace("{effort}", s::effort_word(level)),
            None => s::panel_reset_speed().to_string(),
        };
        // Each stop named by its level, least first. Allocated: the slider keeps its stops'
        // names for their tooltips (five words at most, once per drawing while the panel is open).
        let names: Vec<SharedString> = levels.iter().map(|l| level_name(l).into()).collect();
        let stop = at.and_then(|a| levels.iter().position(|l| *l == a));
        // From which effort the model searches its memory on its own, when the catalog knows:
        // said whatever the level, so moving it never moves the slider.
        let recall = o
            .filter(|o| o.recalls_from(&pick.model).is_some())
            .and_then(|o| {
                // Read only for a model with such a floor: the settings' copy is not small.
                let compacts = match self.draft_of.as_deref() {
                    Some(id) => model.smart_of(id).0,
                    None => {
                        let d = model.engine.smart_defaults();
                        d.global && alpaa_engine::smart::suits(&pick.model)
                    }
                };
                recall_note(&o, &pick.model, compacts)
            });
        // The level in force, big, in the signature (the one text allowed in it, AGENTS.md §4:
        // large text, at 3:1 or more on the raised surface, a color of one's own fitted to it
        // too); the text's color with none.
        let accent = theme.signature_or(theme.text);
        let level = div()
            .flex_1()
            .min_w_0()
            .flex()
            .justify_center()
            .map(|d| match shown {
                Some(level) => d
                    .text_scale(TextSize::Xl)
                    // Never under large text, whatever the text scale the user picked: at 90 %
                    // the type scale would bring it under 14 pt bold (the user's choice).
                    .text_size(gpui::px(f32::from(TextSize::Xl.size()).max(LARGE_BOLD)))
                    // Bold: large text by WCAG's measure (14 pt bold).
                    .font_weight(FontWeight::BOLD)
                    .text_color(accent)
                    .child(level_name(level)),
                None if known => d
                    .text_scale(TextSize::Sm)
                    .text_color(theme.text_faint)
                    .child(effort_none()),
                None => d,
            });
        let panel = Popover::new()
            .width(size::PANEL_WIDTH)
            // The bolt at the left edge, the level in the middle, the reset at the right edge.
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(space::S1)
                    .child(match speed {
                        Some(b) => b.into_any_element(),
                        None => div().flex_none().size(size::CONTROL_SM).into_any_element(),
                    })
                    .child(level)
                    .child(
                        IconButton::new("panel-reset", IconName::Undo, reset_tip)
                            .size(ButtonSize::Sm)
                            .shortcut("delete")
                            .disabled(!resettable)
                            .on_click(cx.listener(|this, _, _, cx| this.reset_options(cx))),
                    ),
            )
            // The model right under the level, the agent's profile beside it when it offers some.
            .child(
                div()
                    .flex()
                    .justify_center()
                    .gap(space::S1)
                    .child(
                        Button::new("panel-model", name)
                            .ghost()
                            .small()
                            .detail(account)
                            .trail(Some(IconName::ChevronDown))
                            .tooltip(s::panel_change_model())
                            .on_click(
                                cx.listener(|this, _, window, cx| this.open_model_list(window, cx)),
                            ),
                    )
                    .children(profile),
            )
            // The slider's row keeps its room for a model with no level: nothing moves.
            .child(
                div()
                    .px(space::S2)
                    .pt(space::S1)
                    .pb(space::S2)
                    .h(size::SLIDER_KNOB + space::S3)
                    .when_some(stop.filter(|_| !names.is_empty()), |d, k| {
                        // Weak: the slider's handler must not keep the composer alive.
                        let this = cx.entity().downgrade();
                        d.child(
                            StepSlider::new("panel-effort", names, k)
                                .fill(accent)
                                .on_change(move |k, _, cx| {
                                    this.update(cx, |c, cx| c.set_effort_stop(k, cx)).ok();
                                }),
                        )
                    }),
            )
            .when_some(recall, |p, note| {
                p.child(
                    div()
                        .px(space::S2)
                        .pb(space::S1)
                        .text_center()
                        .text_scale(TextSize::Sm)
                        .text_color(theme.text_muted)
                        .child(note),
                )
            });
        Some(
            div()
                .id("model-panel")
                // Its own keys, and a menu's (Enter, Escape).
                .key_context("Menu ModelPanel")
                .track_focus(&focus)
                .pb(space::S2)
                // Enter on the panel itself opens the list; on one of its buttons, that button's.
                .on_action(cx.listener(|this, _: &Confirm, window, cx| {
                    if this
                        .panel
                        .as_ref()
                        .is_some_and(|p| p.focus.is_focused(window))
                    {
                        this.open_model_list(window, cx)
                    } else {
                        cx.propagate();
                    }
                }))
                // A letter typed on the panel: the list, filtered by it (nothing typed is lost).
                .on_key_down(cx.listener(|this, ev: &gpui::KeyDownEvent, window, cx| {
                    let m = &ev.keystroke.modifiers;
                    if m.platform || m.function || m.control != m.alt {
                        return;
                    }
                    let Some(text) = ev.keystroke.key_char.as_deref() else {
                        return;
                    };
                    if text.trim().is_empty() || text.chars().any(char::is_control) {
                        return;
                    }
                    // Owned: the list's filter takes it once the list is open.
                    let text = text.to_string();
                    this.open_model_list(window, cx);
                    this.picker_filter.update(cx, |f, cx| f.insert(&text, cx));
                    cx.stop_propagation();
                }))
                .on_action(
                    cx.listener(|this, _: &Cancel, window, cx| this.close_model_menus(window, cx)),
                )
                .on_mouse_down_out(
                    cx.listener(|this, _, window, cx| this.close_model_menus(window, cx)),
                )
                .child(panel)
                .into_any_element(),
        )
    }
}
