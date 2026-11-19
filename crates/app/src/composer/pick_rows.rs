//! How the model list draws a connector and its models: its head (its name, its usage gauge,
//! its pace, its state), and a model's line (what its provider says of it after its name, its
//! digit while Cmd/Ctrl is held, its star and hide buttons, its return from a limit, the check of
//! the one in use).

use alpaa_core::Pick;
use alpaa_engine::Link;
use alpaa_ui::{
    ActiveTheme, Button, ButtonSize, Gauge, Icon, IconButton, IconName, IconSize, OneLine,
    StyledExt, TextSize, radius, size, space,
};
use gpui::{
    Context, Div, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, div, prelude::FluentBuilder,
};

use super::Composer;
use super::pick_list::label_on;
use crate::strings as s;

/// What a connector's head or an account's line says after its name: when it is back from its
/// limit, its state, its share used and when it is reset (its day and time), else its spending
/// of the day; a server's models being read, or why they could not be. Allocated: drawn where it
/// is made.
pub(super) fn usage_detail(c: &alpaa_engine::ConnectorView, now: i64) -> String {
    let usage = &c.usage;
    let window = usage.top_window(now);
    let limited = c.limited.filter(|&at| at > now);
    let detail = match (&window, c.link) {
        _ if let Some(at) = limited => s::limited_until().replace("{in}", &s::duration(at - now)),
        (_, Link::Disconnected) => s::disconnected().to_string(),
        (_, Link::Missing) => s::not_installed().to_string(),
        (Some((_, w)), _) => {
            // Allocated: the share said, put in the words below.
            let used = format!("{:.0}", w.used * 100.0);
            match w.resets_at {
                Some(at) => alpaa_engine::usage::said::used_reset()
                    .replace("{used}", &used)
                    .replace("{when}", &alpaa_engine::usage::said::reset_when(at, now)),
                None => s::usage_used().replace("{used}", &used),
            }
        }
        (None, _) if usage.today_micros > 0 => {
            s::usage_today().replace("{cost}", &s::dollars(usage.today_micros))
        }
        // No price known (a server of one's own): its tokens.
        (None, _) if usage.today.prefix() + usage.today.output > 0 => {
            let tokens = usage.today.prefix() + usage.today.output;
            s::usage_tokens_today().replace("{tokens}", &s::tokens(tokens))
        }
        _ => String::new(),
    };
    // A server's models being read, or why they could not be (cut to the width there is: the
    // card in the settings says the rest). Once it has models (added by name on a server with no
    // list), a failed read is the card's alone.
    let unlisted = c.config.server.as_ref().is_none_or(|s| s.models.is_empty());
    match &c.listing {
        Some(alpaa_engine::servers::Listing::Reading) => s::server_reading().to_string(),
        Some(alpaa_engine::servers::Listing::Failed(why)) if unlisted => {
            s::server_failed().replace("{why}", why)
        }
        // An agent that could not be read, in a1pa's own words.
        Some(other) => other.said().unwrap_or(detail),
        _ => detail,
    }
}

/// What a model shows of its state in the picker.
pub(super) struct RowState {
    pub highlighted: bool,
    /// The model in use.
    pub selected: bool,
    /// A model the next message goes to as well, on a branch.
    pub also: bool,
    pub favorite: bool,
    /// Its digit (Cmd/Ctrl and it pick it), shown while Cmd/Ctrl is held: the first nine lines.
    pub digit: Option<usize>,
}

impl Composer {
    /// A connector's head: its name, signed-in identity, usage or state, and gauge.
    pub(super) fn render_head(
        &self,
        c: &alpaa_engine::ConnectorView,
        first: bool,
        now: i64,
        cfg: &alpaa_engine::config::Config,
        cx: &mut Context<Self>,
    ) -> Div {
        let theme = cx.theme().clone();
        let usage = &c.usage;
        let window = usage.top_window(now);
        let detail = usage_detail(c, now);
        let reconnect =
            (c.link == Link::Disconnected && c.config.kind.signs_in()).then(|| c.config.clone());
        // An account the automatic switch weighs: taken out of its rotation or put back by its
        // head's menu (a right click; docs/CONNECTORS.md §4), and said quietly once out.
        // Read in the settings the list copied once for its frame; the switch's list allocated
        // per head, a few ids, only while the switch is on.
        let rotation = {
            let weighed = cfg.switch.enabled
                && c.config.kind.is_account()
                && alpaa_engine::switch_list(cfg).contains(&c.config.id.as_str());
            weighed.then(|| cfg.switch.out.contains(&c.config.id))
        };
        div()
            .flex()
            .flex_col()
            .gap(space::S1)
            .px(space::S3)
            .pt(if first { space::S2 } else { space::S3 })
            .pb(space::S1)
            .when_some(rotation, |d, out| {
                // Owned: the handler names the connector it acts on.
                let id = c.config.id.clone();
                d.on_mouse_down(
                    gpui::MouseButton::Right,
                    cx.listener(move |this, e: &gpui::MouseDownEvent, window, cx| {
                        cx.stop_propagation();
                        this.open_rotation_menu(&id, out, e.position, window, cx);
                    }),
                )
            })
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(space::S2)
                    .text_scale(TextSize::Xs)
                    .text_color(theme.text_faint)
                    .child(
                        // The provider's mark before the account's name, small and faint as
                        // the heading is.
                        div()
                            .flex()
                            .flex_none()
                            .items_center()
                            .gap(space::S2)
                            .child(
                                crate::providers::mark(&alpaa_engine::providers::provider_of(
                                    &c.config,
                                ))
                                .size(IconSize::Sm)
                                .color(theme.text_faint),
                            )
                            .child(c.config.name.clone())
                            .when(rotation == Some(true), |d| {
                                d.child(div().text_color(theme.text_muted).child(s::switch_out()))
                            }),
                    )
                    .child(
                        div()
                            .min_w_0()
                            .flex()
                            .items_center()
                            .gap(space::S2)
                            .child(OneLine::new(detail))
                            .when_some(reconnect, |d, cfg| {
                                // One click: the account's own login, from where it shows.
                                d.child(
                                    Button::new(
                                        SharedString::from(format!("reconnect-{}", cfg.id)),
                                        s::reconnect(),
                                    )
                                    .link()
                                    .small()
                                    .on_click(cx.listener(
                                        move |this, _, _, cx| {
                                            crate::connect::login(
                                                cfg.clone(),
                                                this.model.read(cx).engine.clone(),
                                            )
                                        },
                                    )),
                                )
                            }),
                    ),
            )
            .when_some(
                usage
                    .identity
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty()),
                |d, who| {
                    // Owned by the rendered text; the usage snapshot is borrowed only this frame.
                    d.child(
                        div()
                            .w_full()
                            .min_w_0()
                            .text_scale(TextSize::Xs)
                            .text_color(theme.text_faint)
                            .child(OneLine::new(who.to_string())),
                    )
                },
            )
            .when_some(window, |d, (name, w)| {
                // Where an even pace would be, and where this one is headed.
                let pace = alpaa_engine::usage::pace(name, w, now);
                let headed = pace.map(|p| match p.runs_out_at {
                    Some(at) => s::usage_pace_out().replace("{in}", &s::duration(at - now)),
                    None => s::usage_pace_left()
                        .replace("{left}", &format!("{:.0}", p.left_at_reset * 100.0)),
                });
                // The week's pace, as the Usage page says it: ahead of an even pace (never in
                // its first day, never on the five hours).
                let ahead = alpaa_engine::usage::ahead(name, w, now);
                d.child(
                    Gauge::new(w.used)
                        .warn_at(0.9)
                        .mark(pace.map(|p| p.elapsed)),
                )
                .when(headed.is_some() || ahead, |d| {
                    d.child(
                        div()
                            .flex()
                            .gap(space::S2)
                            .text_scale(TextSize::Xs)
                            .text_color(theme.text_faint)
                            .when_some(headed, |d, text| d.child(OneLine::new(text)))
                            .when(ahead, |d| {
                                d.child(
                                    div()
                                        .flex_none()
                                        .text_color(theme.warning)
                                        .child(alpaa_engine::usage::said::ahead()),
                                )
                            }),
                    )
                })
            })
    }

    /// A model's line: its name, what its provider says of it (muted, cut to the room there
    /// is, whole in its tooltip and under the list while it is highlighted), its digit while
    /// Cmd/Ctrl is held, its return from a limit, its star and hide buttons, and the check of
    /// the one in use.
    pub(super) fn render_pick_row(
        &self,
        c: &alpaa_engine::ConnectorView,
        pick: &Pick,
        state: RowState,
        about: Option<&str>,
        now: i64,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let theme = cx.theme().clone();
        let m = pick.model.as_str();
        let RowState {
            highlighted,
            selected,
            also,
            favorite,
            digit,
        } = state;
        let limited = c.limited.filter(|&at| at > now);
        let group = SharedString::from(format!("pick-row-{}-{m}", c.config.id));
        // Copied: each handler owns the model it acts on.
        let (to_star, to_hide, pick) = (pick.clone(), pick.clone(), pick.clone());
        // This model at its own limit, past the account's (the account's line says when
        // all of it is back): when it is back, on its row. It can still be picked, and is
        // then tried once.
        let name = label_on(c, m);
        // Allocated: the row's line and the tooltip's (the name then what the provider says,
        // then what Shift and a click do), drawn where they are made; the description itself
        // read once, by the list.
        let tip = about.map(|a| format!("{name}: {a}"));
        let about = about.map(|a| SharedString::from(a.to_owned()));
        let back = c
            .limited_for(m)
            .filter(|&at| at > now && limited.is_none_or(|all| at > all))
            .map(|at| s::model_back_in().replace("{in}", &s::duration(at - now)));
        div()
            .id(SharedString::from(format!("pick-{}-{m}", c.config.id)))
            .group(group.clone())
            .flex()
            .items_center()
            .justify_between()
            .gap(space::S2)
            .h(size::CONTROL_MD)
            .pl(space::S3)
            .pr(space::S1)
            .rounded(radius::SM)
            .text_scale(TextSize::Md)
            .text_color(if back.is_some() {
                theme.text_muted
            } else {
                theme.text
            })
            .cursor_pointer()
            .when(highlighted, |d| d.bg(theme.bg_active))
            .hover(|d| d.bg(theme.bg_hover))
            .child(
                // Flex: a block holding a line in a row is laid out at no width when the row
                // measures it (`OneLine`). The name keeps its room; what follows gives way.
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
                            .child(OneLine::new(name)),
                    )
                    .when_some(about, |d, about| {
                        d.child(
                            div()
                                .flex()
                                .min_w_0()
                                .text_scale(TextSize::Sm)
                                .text_color(theme.text_muted)
                                .child(OneLine::new(about)),
                        )
                    }),
            )
            .when_some(tip, |d, tip| d.tooltip(alpaa_ui::Tooltip::text(tip)))
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(space::S1)
                    // Against the buttons, which stay where they are.
                    .when_some(digit, |d, n| {
                        d.child(
                            div()
                                .text_scale(TextSize::Xs)
                                .text_color(theme.text_faint)
                                .child(n.to_string()),
                        )
                    })
                    .when_some(back, |d, back| {
                        d.child(
                            div()
                                .text_scale(TextSize::Xs)
                                .text_color(theme.text_faint)
                                .child(back),
                        )
                    })
                    // Starred: the star stays; else it shows with the row's hover
                    // or highlight, as the button that hides the model.
                    .child(
                        IconButton::new(
                            SharedString::from(format!("star-{}-{m}", c.config.id)),
                            if favorite {
                                IconName::StarFilled
                            } else {
                                IconName::Star
                            },
                            if favorite {
                                s::unstar_model()
                            } else {
                                s::star_model()
                            },
                        )
                        .size(ButtonSize::Sm)
                        .shortcut("secondary-d")
                        .reveal_on_hover(group.clone())
                        .revealed(favorite || highlighted)
                        .tab_stop(false)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.star(&to_star, cx);
                        })),
                    )
                    .child(
                        IconButton::new(
                            SharedString::from(format!("hide-{}-{m}", c.config.id)),
                            IconName::EyeOff,
                            s::hide_model(),
                        )
                        .size(ButtonSize::Sm)
                        .shortcut("shift-delete")
                        .reveal_on_hover(group.clone())
                        .revealed(highlighted)
                        .tab_stop(false)
                        .on_click(cx.listener(
                            move |this, _, window, cx| {
                                cx.stop_propagation();
                                this.hide(&to_hide, window, cx);
                            },
                        )),
                    )
                    // The check keeps its place: the buttons never move.
                    .child(
                        div()
                            .flex()
                            .justify_center()
                            .w(size::ICON_MD)
                            .when(selected, |d| {
                                d.child(
                                    Icon::new(IconName::Check)
                                        .size(IconSize::Sm)
                                        .color(theme.text_muted),
                                )
                            })
                            // Added for the next message: a branch of its own, not a check.
                            .when(also && !selected, |d| {
                                d.child(
                                    Icon::new(IconName::GitBranch)
                                        .size(IconSize::Sm)
                                        .color(theme.text_muted),
                                )
                            }),
                    ),
            )
            // Shift and a click: the next message goes to this model too, or no longer; a plain
            // click, to this one alone.
            .on_click(cx.listener(move |this, e: &gpui::ClickEvent, window, cx| {
                if e.modifiers().shift {
                    this.toggle_also(pick.clone(), cx);
                } else {
                    this.pick(pick.clone(), window, cx);
                }
            }))
    }
}
