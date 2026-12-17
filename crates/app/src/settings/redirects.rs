//! Permanent model redirections in the Connectors section of the settings
//! (`alpaa_engine::redirect`): always replaces a requested input model (account-agnostic: a family
//! such as `opus` or `fable`, or a specific model id) with a chosen connector, model and optional
//! effort. Active whether or not threshold-based auto-switch is enabled.

mod menus;

use alpaa_engine::config::Config;
use alpaa_engine::connect::Offering;
use alpaa_engine::redirect::{self, ModelRedirect, RedirectChange, said};
use alpaa_ui::{
    ActiveTheme, Button, ButtonVariant, Dropdown, IconButton, IconName, StyledExt, Switch,
    TextSize, opacity, radius, size, space,
};
use gpui::{
    AnyElement, Context, Div, InteractiveElement, IntoElement, ParentElement, SharedString,
    Stateful, Styled, div, prelude::FluentBuilder,
};

use super::{Settings, SettingsEvent, rows};
use crate::strings as s;
use menus::{effort_dropdown, source_entries, target_entries};

/// Inline form state while the user is creating a new redirect rule.
#[derive(Default)]
pub(super) struct RedirectDraft {
    pub open: bool,
    pub from: Option<String>,
    pub target: Option<(String, String)>,
    pub effort: Option<String>,
}

impl RedirectDraft {
    pub fn reset(&mut self) {
        self.open = false;
        self.from = None;
        self.target = None;
        self.effort = None;
    }

    pub fn ready(&self) -> Option<ModelRedirect> {
        let from = self.from.as_ref()?.trim();
        let (connector, model) = self.target.as_ref()?;
        if from.is_empty() || connector.is_empty() || model.is_empty() {
            return None;
        }
        Some(ModelRedirect::new(
            // Owned: the new rule goes into the settings.
            from.to_string(),
            connector.clone(),
            model.clone(),
            self.effort.clone(),
        ))
    }
}

impl Settings {
    /// The permanent model redirections card in Connectors: always available when at least one
    /// connector is configured, independently of the threshold-based automatic switch.
    pub(super) fn render_redirects(&self, cfg: &Config, cx: &mut Context<Self>) -> Div {
        let add_btn = Button::new("redirect-add", said::add())
            .variant(if cfg.redirects.is_empty() && !self.redirect_draft.open {
                ButtonVariant::Secondary
            } else {
                ButtonVariant::Ghost
            })
            .small()
            .icon(IconName::Plus)
            .disabled(self.redirect_draft.open)
            .on_click(cx.listener(|this, _, _, cx| {
                this.redirect_draft.reset();
                this.redirect_draft.open = true;
                this.revealing_row = super::ROW_FRAMES;
                cx.notify();
            }));

        let head = rows::row(said::title(), Some(said::body()), add_btn, cx);
        // Allocated: the header row, one row per existing rule, and the optional inline form.
        let mut parts: Vec<AnyElement> =
            Vec::with_capacity(cfg.redirects.len() + usize::from(self.redirect_draft.open) + 1);
        parts.push(head.into_any_element());

        for rule in &cfg.redirects {
            parts.push(self.redirect_row(rule, cx).into_any_element());
        }

        if self.redirect_draft.open {
            parts.push(self.redirect_draft_row(cx).into_any_element());
        }

        self.tagged(
            alpaa_engine::setting_list::Setting::ModelRedirects,
            rows::card(None, parts, cx),
        )
    }

    /// One existing redirect rule row: source dropdown, active toggle and remove on line 1;
    /// target account/model dropdown and optional effort dropdown on line 2.
    fn redirect_row(&self, rule: &ModelRedirect, cx: &mut Context<Self>) -> Stateful<Div> {
        let muted = cx.theme().text_muted;
        let views = &self.model.read(cx).connectors;
        let weak = cx.entity().downgrade();
        let col = rows::column();

        // Stable element ids keyed by the unique input model, never by mutable list index.
        let stable = rule.from.to_ascii_lowercase();
        let group = SharedString::from(format!("redirect-row-{stable}"));
        let from_id = SharedString::from(format!("redirect-from-{stable}"));
        let to_id = SharedString::from(format!("redirect-to-{stable}"));
        let effort_id = SharedString::from(format!("redirect-effort-{stable}"));
        let switch_id = SharedString::from(format!("redirect-on-{stable}"));
        let remove_id = SharedString::from(format!("redirect-remove-{stable}"));

        let from_value: SharedString = redirect::source_label(&rule.from, s::demo()).into();
        // Cloned: captured by the source menu closure so selecting a new input updates by key.
        let from_key = rule.from.clone();
        // Weak handle shared across closures for this row (cheap ref-count increment).
        let weak_from = weak.clone();
        let from_menu = Dropdown::new(from_id, from_value)
            .max_width(col * 0.5)
            .menu_width(size::PICKER_WIDTH)
            .menu_height(size::PALETTE_HEIGHT)
            .entries(move |_, cx| {
                let Some(this) = weak_from.upgrade() else {
                    return Vec::new();
                };
                // Cloned: moves into the item-selection callback built when the menu opens.
                let key = from_key.clone();
                source_entries(
                    this.read(cx),
                    Some(&from_key),
                    move |this, new_from, cx| {
                        this.model
                            .read(cx)
                            .engine
                            .redirect_change(RedirectChange::Update {
                                // Cloned: the command owns the key.
                                key: key.clone(),
                                from: Some(new_from),
                                target: None,
                                effort: None,
                            });
                    },
                    cx,
                    weak_from.clone(),
                )
            });

        let to_value: SharedString = redirect::target_label(rule, views, s::demo()).into();
        // Cloned: captured by the target menu closure (key, current target and effort).
        let to_key = rule.from.clone();
        let to_current = (rule.connector.clone(), rule.model.clone());
        let to_effort = rule.effort.clone();
        let weak_to = weak.clone();
        let to_menu = Dropdown::new(to_id, to_value)
            .max_width(col * 0.45)
            .menu_width(size::PICKER_WIDTH)
            .menu_height(size::PALETTE_HEIGHT)
            .entries(move |_, cx| {
                let Some(this) = weak_to.upgrade() else {
                    return Vec::new();
                };
                // Cloned: moves into the target-selection callback when the menu opens.
                let key = to_key.clone();
                let had_effort = to_effort.clone();
                target_entries(
                    this.read(cx),
                    Some(&to_current),
                    move |this, connector, model_id, cx| {
                        let clear_effort = had_effort.as_deref().is_some_and(|eff| {
                            !this
                                .model
                                .read(cx)
                                .connectors
                                .iter()
                                .find(|v| v.config.id == connector)
                                .is_some_and(|v| Offering::of(v).takes_effort(&model_id, eff))
                        });
                        this.model
                            .read(cx)
                            .engine
                            .redirect_change(RedirectChange::Update {
                                // Cloned: the command owns the key.
                                key: key.clone(),
                                from: None,
                                target: Some((connector, model_id)),
                                effort: clear_effort.then_some(None),
                            });
                    },
                    cx,
                    weak_to.clone(),
                )
            });

        // Cloned: captured by the effort menu closure so updates address this rule by key.
        let eff_key = rule.from.clone();
        let effort_menu = effort_dropdown(
            effort_id,
            views,
            (&rule.connector, &rule.model),
            rule.effort.as_deref(),
            true,
            weak,
            move |this, effort, cx| {
                this.model
                    .read(cx)
                    .engine
                    .redirect_change(RedirectChange::Update {
                        // Cloned: the command owns the key.
                        key: eff_key.clone(),
                        from: None,
                        target: None,
                        effort: Some(effort),
                    });
            },
        );

        let enabled = rule.enabled;
        // Cloned: captured by the toggle listener so it addresses this rule by key.
        let toggle_key = rule.from.clone();
        let toggle = Switch::new(switch_id, enabled)
            .tooltip(if enabled {
                said::enabled()
            } else {
                said::paused()
            })
            .on_toggle(cx.listener(move |this, _: &bool, _, cx| {
                this.model
                    .read(cx)
                    .engine
                    .redirect_change(RedirectChange::SetEnabled {
                        // Cloned: the command owns the key.
                        from: toggle_key.clone(),
                        enabled: !enabled,
                    });
                cx.notify();
            }));

        // Cloned: captured by the remove click listener so Undo identifies this rule by key.
        let remove_key = rule.from.clone();
        let remove = IconButton::new(remove_id, IconName::Trash, said::remove())
            .reveal_on_hover(group.clone())
            .on_click(cx.listener(move |_, _, _, cx| {
                cx.emit(SettingsEvent::RemoveRedirect(remove_key.clone()));
            }));

        div()
            .id(group.clone())
            .group(group)
            .w_full()
            .px(space::S4)
            .py(space::S3)
            .flex()
            .flex_col()
            .gap(space::S2)
            .child(
                div()
                    .w_full()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(space::S3)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .items_center()
                            .gap(space::S2)
                            .child(
                                div()
                                    .flex()
                                    .min_w_0()
                                    .when(!enabled, |d| d.opacity(opacity::DISABLED))
                                    .child(from_menu),
                            )
                            .when(!enabled, |d| {
                                d.child(
                                    div()
                                        .flex_none()
                                        .whitespace_nowrap()
                                        .text_scale(TextSize::Sm)
                                        .text_color(muted)
                                        .child(said::paused()),
                                )
                            }),
                    )
                    .child(
                        div()
                            .flex_none()
                            .flex()
                            .items_center()
                            .gap(space::S2)
                            .child(remove)
                            .child(toggle),
                    ),
            )
            .child({
                let inner = col - space::S4 * 2.;
                div()
                    .w_full()
                    .when(inner > gpui::px(0.), |d| d.w(inner))
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(space::S2)
                    .when(!enabled, |d| d.opacity(opacity::DISABLED))
                    .child(
                        div()
                            .flex_none()
                            .text_scale(TextSize::Sm)
                            .text_color(muted)
                            .child(said::replaced_by()),
                    )
                    .child(to_menu)
                    .children(effort_menu)
            })
    }

    /// Inline creation form for adding a new permanent model redirection rule.
    fn redirect_draft_row(&self, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme();
        let (muted, bg) = (theme.text_muted, theme.bg_app);
        let views = &self.model.read(cx).connectors;
        let weak = cx.entity().downgrade();
        let col = rows::column();

        let from_value: SharedString = match &self.redirect_draft.from {
            Some(f) => redirect::source_label(f, s::demo()).into(),
            None => said::from_placeholder().into(),
        };
        let draft_from = self.redirect_draft.from.clone();
        let weak_from = weak.clone();
        let from_menu = Dropdown::new("redirect-draft-from", from_value)
            .max_width(col * 0.5)
            .menu_width(size::PICKER_WIDTH)
            .menu_height(size::PALETTE_HEIGHT)
            .entries(move |_, cx| {
                let Some(this) = weak_from.upgrade() else {
                    return Vec::new();
                };
                source_entries(
                    this.read(cx),
                    draft_from.as_deref(),
                    |this, from, _| {
                        this.redirect_draft.from = Some(from);
                    },
                    cx,
                    weak_from.clone(),
                )
            });

        let to_value: SharedString = match &self.redirect_draft.target {
            Some((conn, model_id)) => {
                let tmp = ModelRedirect::new(String::new(), conn.clone(), model_id.clone(), None);
                redirect::target_label(&tmp, views, s::demo()).into()
            }
            None => said::to_placeholder().into(),
        };
        let draft_target = self.redirect_draft.target.clone();
        let weak_to = weak.clone();
        let to_menu = Dropdown::new("redirect-draft-to", to_value)
            .max_width(col * 0.5)
            .menu_width(size::PICKER_WIDTH)
            .menu_height(size::PALETTE_HEIGHT)
            .entries(move |_, cx| {
                let Some(this) = weak_to.upgrade() else {
                    return Vec::new();
                };
                target_entries(
                    this.read(cx),
                    draft_target.as_ref(),
                    |this, conn, model_id, cx| {
                        if let Some(eff) = this.redirect_draft.effort.as_deref() {
                            let takes = this
                                .model
                                .read(cx)
                                .connectors
                                .iter()
                                .find(|v| v.config.id == conn)
                                .is_some_and(|v| Offering::of(v).takes_effort(&model_id, eff));
                            if !takes {
                                this.redirect_draft.effort = None;
                            }
                        }
                        this.redirect_draft.target = Some((conn, model_id));
                    },
                    cx,
                    weak_to.clone(),
                )
            });

        let effort_row = self.redirect_draft.target.as_ref().and_then(|(conn, m)| {
            let menu = effort_dropdown(
                "redirect-draft-effort".into(),
                views,
                (conn, m),
                self.redirect_draft.effort.as_deref(),
                false,
                weak,
                |this, effort, _| {
                    this.redirect_draft.effort = effort;
                },
            )?;
            Some(
                div()
                    .w_full()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(space::S3)
                    .child(
                        div()
                            .text_scale(TextSize::Sm)
                            .text_color(muted)
                            .child(said::effort_label()),
                    )
                    .child(menu),
            )
        });

        let ready = self.redirect_draft.ready().is_some();
        let cancel = Button::new("redirect-draft-cancel", said::cancel())
            .variant(ButtonVariant::Ghost)
            .small()
            .on_click(cx.listener(|this, _, _, cx| {
                this.redirect_draft.reset();
                cx.notify();
            }));
        let confirm = Button::new("redirect-draft-confirm", said::confirm_add())
            .variant(ButtonVariant::Primary)
            .small()
            .disabled(!ready)
            .on_click(cx.listener(|this, _, _, cx| {
                if let Some(rule) = this.redirect_draft.ready() {
                    this.model
                        .read(cx)
                        .engine
                        .redirect_change(RedirectChange::Add(rule));
                    this.redirect_draft.reset();
                    cx.notify();
                }
            }));

        rows::measured(
            rows::under(
                div()
                    .w_full()
                    .p(space::S3)
                    .rounded(radius::MD)
                    .bg(bg)
                    .flex()
                    .flex_col()
                    .gap(space::S3)
                    .child(
                        div()
                            .w_full()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(space::S3)
                            .child(
                                div()
                                    .flex_none()
                                    .text_scale(TextSize::Sm)
                                    .text_color(muted)
                                    .child(said::from_label()),
                            )
                            .child(from_menu),
                    )
                    .child(
                        div()
                            .w_full()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(space::S3)
                            .child(
                                div()
                                    .flex_none()
                                    .text_scale(TextSize::Sm)
                                    .text_color(muted)
                                    .child(said::to_label()),
                            )
                            .child(to_menu),
                    )
                    .children(effort_row)
                    .child(
                        div()
                            .w_full()
                            .flex()
                            .items_center()
                            .justify_end()
                            .gap(space::S2)
                            .child(div().flex_none().child(cancel))
                            .child(div().flex_none().child(confirm)),
                    ),
            ),
            &self.open_bounds,
        )
    }
}
