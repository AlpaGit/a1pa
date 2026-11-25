//! The agent's profile in the model's panel (docs/CONNECTORS.md §1.4): a quiet button beside the
//! model's, shown only for an agent that offers profiles (Kiro's agents, another agent's modes),
//! and its list in the panel's place: each profile by the agent's name for it, what the agent
//! says of it under, the one in force checked. A click opens the list, never steps; arrows,
//! Enter, Escape (back to the panel). The words are the engine's (`alpaa_engine::profile`).

use alpaa_engine::config::AgentProfileSettings;
use alpaa_engine::profile::{about, in_force, offered, profile_title};
use alpaa_ui::Autoscroll;
use alpaa_ui::components::menu::{
    Cancel, Confirm, SelectFirst, SelectLast, SelectNext, SelectPrevious,
};
use alpaa_ui::{
    ActiveTheme, Button, Icon, IconName, IconSize, Popover, StyledExt, TextSize, radius, size,
    space,
};
use gpui::{
    AnyElement, App, Context, FocusHandle, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder,
};

use super::Composer;

impl Composer {
    /// The profiles the shown conversation's agent offers, and the one in force. None: no
    /// conversation shown, or its connector offers less than two (nothing to choose). Cloned: a
    /// handful of short rows, read when the list draws or steps.
    fn profiles(&self, cx: &App) -> Option<(Vec<AgentProfileSettings>, usize)> {
        let pick = self.current_pick(cx)?;
        let model = self.model.read(cx);
        // The shown conversation's choice; on the empty screen, the one its first message will
        // open the conversation with.
        let chosen = match self.draft_of.as_deref() {
            Some(id) => model.meta(id)?.profile.as_ref(),
            None => model.pending_profile.as_ref(),
        };
        let c = model
            .connectors
            .iter()
            .find(|c| c.config.id == pick.connector)?;
        let list = offered(&c.config);
        if list.len() < 2 {
            return None;
        }
        let at = in_force(&c.config, chosen)?;
        let k = list.iter().position(|p| p.id == at.id)?;
        Some((list.to_vec(), k))
    }

    /// The profile's button for the panel's model row: the profile in force, by the agent's name.
    pub(super) fn render_profile_button(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (list, k) = self.profiles(cx)?;
        // Owned: the button keeps its words (a short name).
        let name = list[k].label().to_string();
        Some(
            Button::new("panel-profile", name)
                .ghost()
                .small()
                // A person: the agent's own way of working, never taken for a model.
                .icon(IconName::User)
                .trail(Some(IconName::ChevronDown))
                .tooltip(profile_title())
                .on_click(cx.listener(|this, _, window, cx| this.open_profiles(window, cx)))
                .into_any_element(),
        )
    }

    /// The list in the panel's place, the profile in force highlighted.
    pub(super) fn open_profiles(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((_, k)) = self.profiles(cx) else {
            return;
        };
        if let Some(panel) = self.panel.as_mut() {
            panel.profiles = Some(k);
            panel.profiles_scroll.scroll_to_item(k);
            window.focus(&panel.focus);
            cx.notify();
        }
    }

    /// Back to the panel from the list.
    fn close_profiles(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(panel) = self.panel.as_mut() {
            panel.profiles = None;
            window.focus(&panel.focus);
            cx.notify();
        }
    }

    fn choose_profile(&mut self, k: usize, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((list, _)) = self.profiles(cx)
            && let Some(p) = list.get(k)
        {
            match self.draft_of.as_deref() {
                // Owned: the engine keeps the profile's id with the conversation.
                Some(id) => self
                    .model
                    .read(cx)
                    .engine
                    .set_profile(id, Some(p.id.clone())),
                // The empty screen: kept for the conversation its first message opens.
                None => {
                    let connector = self.current_pick(cx).map(|pick| pick.connector);
                    // Owned: the window keeps the choice until the conversation exists.
                    let chosen = connector.map(|c| (c, p.id.clone()));
                    self.model.update(cx, |m, _| m.pending_profile = chosen);
                }
            }
        }
        self.close_profiles(window, cx);
    }

    fn step_profile(&mut self, to: impl Fn(usize, usize) -> usize, cx: &mut Context<Self>) {
        let n = self.profiles(cx).map_or(0, |(l, _)| l.len());
        if let Some(panel) = self.panel.as_mut()
            && let Some(sel) = panel.profiles.as_mut()
            && n > 0
        {
            *sel = to(*sel, n).min(n - 1);
            panel.profiles_scroll.scroll_to_item(*sel);
            cx.notify();
        }
    }

    /// The list, while the panel shows it. None: the agent offers none any more (another
    /// conversation shown, another connector): the panel shows again.
    pub(super) fn render_profiles(
        &mut self,
        focus: FocusHandle,
        sel: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let (list, at) = self.profiles(cx)?;
        // Shared, not copied: the scroll's handle, which the rows' element tracks.
        let scroll = self.panel.as_ref()?.profiles_scroll.clone();
        // Copied: the theme's colors, read while `cx` is lent to the rows' listeners.
        let theme = cx.theme().clone();
        let mut pop = Popover::new().width(size::PICKER_WIDTH).child(
            div()
                .px(space::S3)
                .pt(space::S2)
                .pb(space::S1)
                .text_scale(TextSize::Xs)
                .text_color(theme.text_faint)
                .child(profile_title()),
        );
        // The rows scroll when the window is too low for them all (never over the title bar).
        let mut rows = div()
            .id("profile-rows")
            .flex()
            .flex_col()
            .flex_shrink()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&scroll)
            .autoscroll(&scroll);
        for (k, p) in list.iter().enumerate() {
            let body = about(p);
            rows = rows.child(
                div()
                    // By the profile's id, never by its place in a list that may change
                    // (allocated: one short id a row, while the list is open).
                    .id(gpui::SharedString::from(format!("profile-{}", p.id)))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(space::S2)
                    .min_h(size::CONTROL_MD)
                    .px(space::S3)
                    .py(space::S1)
                    .rounded(radius::SM)
                    .cursor_pointer()
                    .when(k == sel, |d| d.bg(theme.bg_active))
                    .hover(|d| d.bg(theme.bg_hover))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .min_w_0()
                            .child(
                                div()
                                    .text_scale(TextSize::Md)
                                    .text_color(theme.text)
                                    // Owned: the row keeps its name (a short line).
                                    .child(p.label().to_string()),
                            )
                            .when_some(body, |d, body| {
                                d.child(
                                    div()
                                        .text_scale(TextSize::Xs)
                                        .text_color(theme.text_faint)
                                        .child(body),
                                )
                            }),
                    )
                    .when(k == at, |d| {
                        d.child(
                            Icon::new(IconName::Check)
                                .size(IconSize::Sm)
                                .color(theme.text_muted),
                        )
                    })
                    .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                        if let Some(sel) = this.panel.as_mut().and_then(|p| p.profiles.as_mut())
                            && *hovered
                            && *sel != k
                        {
                            *sel = k;
                            cx.notify();
                        }
                    }))
                    .on_click(
                        cx.listener(move |this, _, window, cx| this.choose_profile(k, window, cx)),
                    ),
            );
        }
        if let Some(room) = self.room_over(window) {
            pop = pop.max_height(room);
        }
        let pop = pop.child(rows);
        Some(
            div()
                .id("profile-list")
                .key_context("Menu")
                .track_focus(&focus)
                .pb(space::S2)
                .on_action(cx.listener(|this, _: &SelectNext, _, cx| {
                    this.step_profile(|k, n| (k + 1) % n, cx)
                }))
                .on_action(cx.listener(|this, _: &SelectPrevious, _, cx| {
                    this.step_profile(|k, n| (k + n - 1) % n, cx)
                }))
                .on_action(
                    cx.listener(|this, _: &SelectFirst, _, cx| this.step_profile(|_, _| 0, cx)),
                )
                .on_action(
                    cx.listener(|this, _: &SelectLast, _, cx| this.step_profile(|_, n| n - 1, cx)),
                )
                .on_action(cx.listener(|this, _: &Confirm, window, cx| {
                    if let Some(k) = this.panel.as_ref().and_then(|p| p.profiles) {
                        this.choose_profile(k, window, cx);
                    }
                }))
                .on_action(
                    cx.listener(|this, _: &Cancel, window, cx| this.close_profiles(window, cx)),
                )
                .on_mouse_down_out(
                    cx.listener(|this, _, window, cx| this.close_model_menus(window, cx)),
                )
                .child(pop)
                .into_any_element(),
        )
    }
}
