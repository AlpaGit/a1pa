//! The model list's first step: the accounts, one per line (its provider's mark and name, who it
//! is signed in as, its usage gauge, the share used and when it is reset, or its state), the
//! conversation's checked. Choosing one shows its models under its head; Escape, or the button
//! before the filter, comes back to the accounts; Cmd/Ctrl+Shift+Up and Down go to the account
//! before or after. Entering an account reads its models when none were told yet.

use alpaa_engine::Link;
use alpaa_engine::config::Config;
use alpaa_ui::{
    ActiveTheme, Button, Gauge, Icon, IconName, IconSize, OneLine, StyledExt, TextSize, radius,
    size, space,
};
use gpui::{
    App, Context, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder,
};

use super::Composer;
use super::pick_presets::Choice;
use super::pick_rows::usage_detail;
use crate::strings as s;

/// What an account's line shows of its state.
pub(super) struct AccountState {
    pub highlighted: bool,
    /// The account the conversation runs on.
    pub selected: bool,
    /// Its digit (Cmd/Ctrl and it choose it), shown while Cmd/Ctrl is held.
    pub digit: Option<usize>,
}

impl Composer {
    /// The account whose models show, by its place among the connectors; None: the accounts
    /// (or every model, while words are typed), also once the account chosen is gone.
    pub(super) fn chosen_account(&self, cx: &App) -> Option<usize> {
        let id = self.picker_account.as_deref()?;
        self.model
            .read(cx)
            .connectors
            .iter()
            .position(|c| c.config.id == id)
    }

    /// The connectors changed: if the account whose models show is gone, the list shows the
    /// accounts again, the conversation's highlighted (the words typed stay).
    pub(super) fn account_gone(&mut self, cx: &mut Context<Self>) {
        if self.picker_account.is_none() || self.chosen_account(cx).is_some() {
            return;
        }
        self.picker_account = None;
        self.picker_sel = self.current_place(cx).unwrap_or(0);
        self.reveal_pick(cx);
        cx.notify();
    }

    /// Shows the models of account `id`, the filter emptied, the model in use highlighted when
    /// it is one of them.
    pub(super) fn open_account(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        // Its models read now when none were told yet (`Engine::models_touched`).
        self.model.read(cx).engine.models_touched(&id);
        self.picker_account = Some(id);
        self.enter_picker(window, cx);
        self.picker_sel = self.current_place(cx).unwrap_or(0);
        self.reveal_pick(cx);
        cx.notify();
    }

    /// From an account's models, back to the accounts, that one highlighted; false when the list
    /// shows no account's models.
    pub(super) fn back_to_accounts(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(id) = self.picker_account.take() else {
            return false;
        };
        self.enter_picker(window, cx);
        self.picker_sel = self
            .choices(cx)
            .iter()
            .position(|c| matches!(c, Choice::Account(a) if *a == id))
            .unwrap_or(0);
        self.reveal_pick(cx);
        cx.notify();
        true
    }

    /// Among an account's models, the models of the account after it (or before); true while
    /// the list shows an account's models, even at either end.
    pub(super) fn step_account(
        &mut self,
        down: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(k) = self.chosen_account(cx) else {
            return false;
        };
        let connectors = &self.model.read(cx).connectors;
        let next = match down {
            true => k + 1,
            false => match k.checked_sub(1) {
                Some(k) => k,
                None => return true,
            },
        };
        // Owned: the id the list keeps for the account it shows.
        if let Some(id) = connectors.get(next).map(|c| c.config.id.clone()) {
            self.open_account(id, window, cx);
        }
        true
    }

    /// An account's line: its mark and name, its digit and the check of the conversation's,
    /// who it is signed in as, its gauge, then its share used and when it is reset (or its
    /// state, with the way to sign in again).
    pub(super) fn render_account_row(
        &self,
        c: &alpaa_engine::ConnectorView,
        state: AccountState,
        now: i64,
        cfg: &Config,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        // Shared: the theme, read past `cx`, which the line's listeners borrow.
        let theme = cx.theme().clone();
        let AccountState {
            highlighted,
            selected,
            digit,
        } = state;
        let window = c.usage.top_window(now);
        let detail = usage_detail(c, now);
        let who = c
            .usage
            .identity
            .as_deref()
            .map(str::trim)
            .filter(|w| !w.is_empty())
            // Owned by the rendered text; the usage is borrowed only this frame.
            .map(str::to_owned);
        // Owned: the login runs with the account's settings, past the borrow of the list (made
        // only for an account to sign in again).
        let reconnect =
            (c.link == Link::Disconnected && c.config.kind.signs_in()).then(|| c.config.clone());
        // An account the automatic switch weighs: taken out of its rotation or put back by its
        // menu (a right click; docs/CONNECTORS.md §4), and said quietly once out.
        let rotation = {
            let weighed = cfg.switch.enabled
                && c.config.kind.is_account()
                && alpaa_engine::switch_list(cfg).contains(&c.config.id.as_str());
            weighed.then(|| cfg.switch.out.contains(&c.config.id))
        };
        // Owned: each handler names the account it acts on (a short id).
        let (open, menu) = (c.config.id.clone(), c.config.id.clone());
        div()
            // Allocated: the line's stable id, once per line drawn while the list is open.
            .id(SharedString::from(format!("pick-account-{}", c.config.id)))
            .flex()
            .flex_col()
            .gap(space::S1)
            .px(space::S3)
            .py(space::S2)
            .rounded(radius::SM)
            .cursor_pointer()
            .when(highlighted, |d| d.bg(theme.bg_active))
            .hover(|d| d.bg(theme.bg_hover))
            .when_some(rotation, |d, out| {
                d.on_mouse_down(
                    gpui::MouseButton::Right,
                    cx.listener(move |this, e: &gpui::MouseDownEvent, window, cx| {
                        cx.stop_propagation();
                        this.open_rotation_menu(&menu, out, e.position, window, cx);
                    }),
                )
            })
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(space::S2)
                    .text_scale(TextSize::Md)
                    .text_color(theme.text)
                    .child(
                        crate::providers::mark(&alpaa_engine::providers::provider_of(&c.config))
                            .size(IconSize::Sm)
                            .color(theme.text_muted),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_1()
                            .min_w_0()
                            // Cloned: the line keeps its words while it is drawn.
                            .child(OneLine::new(c.config.name.clone())),
                    )
                    .when(rotation == Some(true), |d| {
                        d.child(
                            div()
                                .flex_none()
                                .text_scale(TextSize::Xs)
                                .text_color(theme.text_muted)
                                .child(s::switch_out()),
                        )
                    })
                    .when_some(digit, |d, n| {
                        d.child(
                            div()
                                .flex_none()
                                .text_scale(TextSize::Xs)
                                .text_color(theme.text_faint)
                                // Allocated: one digit, drawn while Cmd/Ctrl is held.
                                .child(n.to_string()),
                        )
                    })
                    // The check keeps its place: nothing moves from one line to the next.
                    .child(
                        div()
                            .flex()
                            .flex_none()
                            .justify_center()
                            .w(size::ICON_MD)
                            .when(selected, |d| {
                                d.child(
                                    Icon::new(IconName::Check)
                                        .size(IconSize::Sm)
                                        .color(theme.text_muted),
                                )
                            }),
                    ),
            )
            .when_some(who, |d, who| {
                d.child(
                    div()
                        .w_full()
                        .min_w_0()
                        .text_scale(TextSize::Xs)
                        .text_color(theme.text_faint)
                        .child(OneLine::new(who)),
                )
            })
            .when_some(window, |d, (_, w)| d.child(Gauge::new(w.used).warn_at(0.9)))
            .when(!detail.is_empty() || reconnect.is_some(), |d| {
                d.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(space::S2)
                        .min_w_0()
                        .text_scale(TextSize::Xs)
                        .text_color(theme.text_muted)
                        .child(div().flex().min_w_0().child(OneLine::new(detail)))
                        .when_some(reconnect, |d, cfg| {
                            // One click: the account's own login, from where it shows.
                            d.child(
                                Button::new(
                                    // Allocated: the button's stable id, for an account signed out.
                                    SharedString::from(format!("account-reconnect-{}", cfg.id)),
                                    s::reconnect(),
                                )
                                .link()
                                .small()
                                .on_click(cx.listener(
                                    move |this, _, _, cx| {
                                        cx.stop_propagation();
                                        crate::connect::login(
                                            // Copied: the click may come again; the login keeps its own.
                                            cfg.clone(),
                                            std::sync::Arc::clone(&this.model.read(cx).engine),
                                        )
                                    },
                                )),
                            )
                        }),
                )
            })
            .on_click(cx.listener(move |this, _, window, cx| {
                // Copied: the click may come again; the list keeps the id it shows.
                this.open_account(open.clone(), window, cx);
            }))
    }
}
