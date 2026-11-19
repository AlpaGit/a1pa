//! The user's presets in the model list (`alpaa_engine::presets`): first, under their heading,
//! each with its name and what it sets; found by the filter by their name or their note. Picked
//! like a model (a click, Enter, Cmd/Ctrl+1 to 9), a preset writes its values into the
//! conversation's choice and is forgotten; the list and the panel close. "Save as preset", under
//! the list, keeps the conversation's choice as one.

use alpaa_core::Pick;
use alpaa_engine::config::Config;
use alpaa_engine::presets::{self, Preset};
use alpaa_ui::{ActiveTheme, OneLine, StyledExt, TextSize, radius, size, space};
use gpui::{
    App, Context, Div, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, div, prelude::FluentBuilder,
};

use super::Composer;
use super::pick_list::PickEntry;
use crate::strings as s;

/// What a line of the list picks: a preset by its name, an account (its models show), or a
/// model.
pub(super) enum Choice {
    Preset(String),
    Account(String),
    Model(Pick),
}

impl Composer {
    /// The presets the list shows first: those whose connector is there, found by the words
    /// typed, in the settings the list has copied for its frame (`order_config`). Owned: the rows
    /// keep them while the list is drawn (a few).
    pub(super) fn shown_presets(&self, words: &[String], cfg: &Config) -> Vec<Preset> {
        presets::usable(cfg)
            .filter(|(_, p)| presets::found(words, p))
            .map(|(_, p)| p.clone())
            .collect()
    }

    /// Where the first model sits among the lines, after the presets; 0 with none.
    pub(super) fn first_model(&self, cx: &App) -> usize {
        self.choices(cx)
            .iter()
            .position(|c| matches!(c, Choice::Model(_)))
            .unwrap_or(0)
    }

    /// Every line the highlight goes through, presets first, in the list's order.
    pub(super) fn choices(&self, cx: &App) -> Vec<Choice> {
        let connectors = &self.model.read(cx).connectors;
        self.pick_entries(cx)
            .0
            .into_iter()
            .filter_map(|e| match e {
                PickEntry::Preset(p) => Some(Choice::Preset(p.name)),
                // Owned: the choice names the account it opens (a short id).
                PickEntry::Account(k) => Some(Choice::Account(connectors[k].config.id.clone())),
                PickEntry::Model(_, p) => Some(Choice::Model(p)),
                PickEntry::Connector(_) | PickEntry::Presets => None,
            })
            .collect()
    }

    /// The model under the highlight; None on a preset.
    pub(super) fn highlighted_model(&self, cx: &App) -> Option<Pick> {
        match self.choices(cx).into_iter().nth(self.picker_sel)? {
            Choice::Model(p) => Some(p),
            Choice::Preset(_) | Choice::Account(_) => None,
        }
    }

    /// Picks the line under the highlight, or the `n`-th: a preset applied, or a model picked.
    pub(super) fn choose(
        &mut self,
        choice: Choice,
        window: &mut gpui::Window,
        cx: &mut Context<Self>,
    ) {
        match choice {
            Choice::Model(p) => self.pick(p, window, cx),
            Choice::Account(id) => self.open_account(id, window, cx),
            Choice::Preset(name) => self.apply_preset(&name, window, cx),
        }
    }

    /// Applies preset `name` to the conversation shown (else to what new ones start on): the
    /// next message goes to its model alone; the list and the panel close.
    pub fn apply_preset(&mut self, name: &str, window: &mut gpui::Window, cx: &mut Context<Self>) {
        self.clear_also();
        // Shared: the engine, called past the model's borrow.
        let engine = std::sync::Arc::clone(&self.model.read(cx).engine);
        engine.apply_preset(self.draft_of.as_deref(), name);
        self.close_model_menus(window, cx);
        cx.notify();
    }

    /// Keeps the conversation's choice as a preset (the settings name and note it), or finds the
    /// one that has it already: the list, which stays open, shows it highlighted (its filter
    /// emptied, which could hide it).
    pub(super) fn save_as_preset(&mut self, cx: &mut Context<Self>) {
        // Shared: the engine, called past the model's borrow.
        let engine = std::sync::Arc::clone(&self.model.read(cx).engine);
        let Some(name) = engine.save_preset(self.draft_of.as_deref()) else {
            return;
        };
        // The presets show above the accounts, never among one's models.
        self.picker_account = None;
        self.picker_filter.update(cx, |f, cx| f.clear(cx));
        if let Some(k) = self
            .choices(cx)
            .iter()
            .position(|c| matches!(c, Choice::Preset(n) if *n == name))
        {
            self.picker_sel = k;
        }
        self.reveal_pick(cx);
        cx.notify();
    }

    /// The presets' heading, quiet, as a connector's.
    pub(super) fn render_presets_head(&self, cx: &App) -> Div {
        div()
            .px(space::S3)
            .pt(space::S2)
            .pb(space::S1)
            .text_scale(TextSize::Xs)
            .text_color(cx.theme().text_faint)
            .child(presets::presets_title())
    }

    /// A preset's line: its name, then what it sets, quieter; its note in the tooltip.
    pub(super) fn render_preset_row(
        &self,
        p: &Preset,
        highlighted: bool,
        digit: Option<usize>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        // Cloned: the theme's colors, read past `cx`, lent to the row's listener.
        let theme = cx.theme().clone();
        let model = self.model.read(cx);
        let line = presets::summary(p, &model.connectors, s::mode_label);
        let when = p.when.trim();
        // Allocated: the tooltip's words, the row's id and the name the click applies, once per
        // row drawn while the list is open.
        let tip = (!when.is_empty()).then(|| format!("{}: {when}", p.name));
        let id = SharedString::from(format!("pick-preset-{}", p.name));
        let name = p.name.clone();
        div()
            .id(id)
            .flex()
            .items_center()
            .justify_between()
            .gap(space::S2)
            .h(size::CONTROL_MD)
            .pl(space::S3)
            .pr(space::S3)
            .rounded(radius::SM)
            .text_scale(TextSize::Md)
            .text_color(theme.text)
            .cursor_pointer()
            .when(highlighted, |d| d.bg(theme.bg_active))
            .hover(|d| d.bg(theme.bg_hover))
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .items_baseline()
                    .gap(space::S2)
                    .child(
                        div()
                            .flex()
                            .flex_none()
                            .max_w_full()
                            // Cloned: the line keeps its words while it is drawn.
                            .child(OneLine::new(p.name.clone())),
                    )
                    .child(
                        div()
                            .flex()
                            .min_w_0()
                            .text_scale(TextSize::Sm)
                            .text_color(theme.text_muted)
                            .child(OneLine::new(line)),
                    ),
            )
            .when_some(digit, |d, n| {
                d.child(
                    div()
                        .flex_none()
                        .text_scale(TextSize::Xs)
                        .text_color(theme.text_faint)
                        .child(n.to_string()),
                )
            })
            .when_some(tip, |d, tip| d.tooltip(alpaa_ui::Tooltip::text(tip)))
            .on_click(cx.listener(move |this, _, window, cx| {
                this.apply_preset(&name, window, cx);
            }))
    }
}
