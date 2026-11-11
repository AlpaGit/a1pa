//! The automatic switch between connectors (docs/CONNECTORS.md §4): off unless the user turns
//! it on, here or from the palette (`alpaa_engine::setting_list`). On, how it chooses (the most
//! room, the week first, what expires first, the user's order), its thresholds (the five hours',
//! which every window follows by default, and the week's if it has one), and for each connector
//! of its list whether the switch takes it, an account's own threshold, a key as a last resort;
//! under the user's order, the list in that order, each connector moved up or down in one click.

use alpaa_engine::Strategy;
use alpaa_engine::config::Config;
use alpaa_engine::rotation;
use alpaa_engine::setting_list::SwitchChange;
use alpaa_ui::{
    ActiveTheme, Button, ButtonSize, ButtonVariant, IconButton, IconName, MenuEntry, MenuItem,
    OneLine, PointerMenu, StyledExt, TextSize, radius, size, space,
};
use gpui::{
    Context, Div, IntoElement, ParentElement, SharedString, Styled, Window, div,
    prelude::FluentBuilder,
};

use super::Settings;
use crate::strings as s;

impl Settings {
    pub(super) fn render_switch(&self, cx: &mut Context<Self>) -> Div {
        let cfg = self.model.read(cx).engine.config();
        let switch_on = cfg.switch.enabled;
        let muted = cx.theme().text_muted;
        let head = div()
            .flex()
            .items_center()
            .gap(space::S3)
            .child(
                // Shrinks and wraps, so the switch beside it always shows.
                div()
                    .flex_1()
                    .min_w_0()
                    .text_scale(TextSize::Md)
                    .text_color(muted)
                    .child(s::auto_switch_body()),
            )
            .child(
                Button::new("switch", if switch_on { s::on() } else { s::off() })
                    .variant(if switch_on {
                        ButtonVariant::Primary
                    } else {
                        ButtonVariant::Secondary
                    })
                    .small()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.model.read(cx).engine.set_switch(!switch_on);
                        cx.notify();
                    })),
            );
        let section = Self::untitled().child(head);
        if !switch_on {
            return section;
        }
        section
            .child(self.render_strategy(&cfg, cx))
            .child(self.render_lines(&cfg, cx))
            .child(self.render_rotation(&cfg, cx))
    }

    /// One choice among a few, chosen in one click (`on` marks the one in force): a change of
    /// the switch, by its one way (`Engine::switch_change`).
    fn chip(
        &self,
        id: SharedString,
        label: impl Into<SharedString>,
        on: bool,
        change: SwitchChange,
        cx: &mut Context<Self>,
    ) -> Button {
        Button::new(id, label)
            .small()
            .variant(if on {
                ButtonVariant::Secondary
            } else {
                ButtonVariant::Ghost
            })
            .on_click(cx.listener(move |this, _, _, cx| {
                // Cloned: each click hands the engine its own copy (a few words).
                this.model.read(cx).engine.switch_change(change.clone());
                cx.notify();
            }))
    }

    fn render_strategy(&self, cfg: &Config, cx: &mut Context<Self>) -> Div {
        let muted = cx.theme().text_muted;
        let now = cfg.switch.strategy;
        let row = rotation::STRATEGIES.map(|k| {
            let id = match k {
                Strategy::MostRoom => "switch-most-room",
                Strategy::WeekFirst => "switch-week-first",
                Strategy::MyOrder => "switch-my-order",
                Strategy::ExpiresFirst => "switch-expires",
            };
            self.chip(
                id.into(),
                s::strategy(k).0,
                now == k,
                SwitchChange::Strategy(k),
                cx,
            )
        });
        let about = s::strategy(now).1;
        div()
            .flex()
            .flex_col()
            .gap(space::S2)
            .child(div().flex().flex_wrap().gap(space::S2).children(row))
            .child(
                super::wrapping(about)
                    .text_scale(TextSize::Sm)
                    .text_color(muted),
            )
    }

    /// The thresholds, under their title: the five hours', then the week's, which follows the
    /// five hours' unless it has its own.
    fn render_lines(&self, cfg: &Config, cx: &mut Context<Self>) -> Div {
        let muted = cx.theme().text_muted;
        let line = |label: &'static str| {
            div()
                .w(space::S16 + space::S12)
                .flex_none()
                .text_scale(TextSize::Sm)
                .text_color(muted)
                .child(label)
        };
        // Allocated: each chip's words, once per drawing.
        let pct = |v: u8| s::switch_pct().replace("{pct}", &v.to_string());
        let short_now = rotation::pct(cfg.switch.short_line);
        let short = rotation::SHORT_LINES.map(|v| {
            self.chip(
                // Allocated: each chip's id, once per drawing.
                format!("switch-short-{v}").into(),
                pct(v),
                short_now == v,
                SwitchChange::Line {
                    short: true,
                    pct: v,
                },
                cx,
            )
        });
        let week_now = cfg.switch.week_line.map(rotation::pct);
        let follows = self.chip(
            "switch-long-follows".into(),
            s::switch_week_follows(),
            week_now.is_none(),
            SwitchChange::WeekFollows,
            cx,
        );
        let long = rotation::LONG_LINES.map(|v| {
            self.chip(
                // Allocated: as above.
                format!("switch-long-{v}").into(),
                pct(v),
                week_now == Some(v),
                SwitchChange::Line {
                    short: false,
                    pct: v,
                },
                cx,
            )
        });
        div()
            .flex()
            .flex_col()
            .gap(space::S2)
            .child(
                div()
                    .text_scale(TextSize::Sm)
                    .text_color(muted)
                    .child(s::switch_lines()),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(space::S2)
                    .child(line(s::switch_line_short()))
                    .children(short),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(space::S2)
                    .child(line(s::switch_line_long()))
                    .child(follows)
                    .children(long),
            )
    }

    /// Each connector of the switch's list: an account in or out of rotation with its own
    /// threshold, a key let in as a last resort or not (it costs money); under the user's
    /// order, each connector moved up or down.
    fn render_rotation(&self, cfg: &Config, cx: &mut Context<Self>) -> Div {
        // Cloned: the theme's colors, read while the rows are built.
        let theme = cx.theme().clone();
        let mut list = div().flex().flex_col().gap(space::S1);
        let my_order = cfg.switch.strategy == Strategy::MyOrder;
        let ids = alpaa_engine::switch_list(cfg);
        let last = ids.len().saturating_sub(1);
        let mut accounts = false;
        for (at, id) in ids.into_iter().enumerate() {
            let Some(c) = cfg.connector(id) else {
                continue;
            };
            let key = c.kind.costs_money();
            let (label, change) = if key {
                let paid = cfg.switch.paid.iter().any(|p| p == id);
                let label = if paid {
                    s::switch_key_in()
                } else {
                    s::switch_key_out()
                };
                // Owned: the change names the connector.
                let change = SwitchChange::Paid {
                    connector: id.to_string(),
                    paid: !paid,
                };
                (label, change)
            } else {
                let out = cfg.switch.out.iter().any(|o| o == id);
                let label = if out { s::switch_out() } else { s::switch_in() };
                // Owned: as above.
                let change = SwitchChange::Out {
                    connector: id.to_string(),
                    out: !out,
                };
                (label, change)
            };
            let toggle = self.chip(
                // Allocated: the row's id, once per drawing.
                format!("switch-rotation-{id}").into(),
                label,
                true,
                change,
                cx,
            );
            accounts |= !key;
            let own = (!key).then(|| self.own_line(cfg, id, cx));
            let moves = my_order.then(|| self.order_buttons(id, at, last, cx));
            list = list.child(
                self.rotation_row(&c.name, &theme).child(
                    // The row's buttons together, at its end; on a narrow page, under the name.
                    div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .gap(space::S3)
                        .ml_auto()
                        .when_some(own, |d, o| d.child(o))
                        // A width of its own: the row's other buttons never move as it changes.
                        .child(
                            div()
                                .flex_none()
                                .w(space::S16 * 3. + space::S8)
                                .flex()
                                .justify_end()
                                .child(toggle),
                        )
                        .when_some(moves, |d, m| d.child(m)),
                ),
            );
        }
        list.when(accounts, |d| {
            d.child(
                super::wrapping(s::switch_own_about())
                    .pt(space::S1)
                    .text_scale(TextSize::Sm)
                    .text_color(theme.text_muted),
            )
        })
    }

    /// An account's own threshold on its row: its button, and the menu of values under it.
    fn own_line(&self, cfg: &Config, id: &str, cx: &mut Context<Self>) -> Div {
        let own = cfg.switch.window.get(id).copied().map(rotation::pct);
        let label: SharedString = match own {
            // Allocated: the button's words, once per drawing.
            Some(p) => s::switch_own_line().replace("{pct}", &p.to_string()).into(),
            None => s::switch_own_follows().into(),
        };
        let open = self.line_menu.as_ref().is_some_and(|(n, _)| n == id);
        // Owned: the handler names the account whose menu it opens.
        let account = id.to_string();
        let button = Button::new(
            // Allocated: the button's id, once per drawing.
            SharedString::from(format!("switch-own-{id}")),
            label,
        )
        .small()
        .variant(ButtonVariant::Ghost)
        .menu(open)
        .on_click(cx.listener(move |this, _, window, cx| {
            this.open_line_menu(&account, own, window, cx);
        }));
        // A flex column of its own: the button keeps its label's width, and its menu opens under
        // it; a width of its own, the button at its end: the row's other buttons never move as
        // the value changes.
        div()
            .flex()
            .flex_col()
            .flex_none()
            .w(space::S16 * 2. + space::S8)
            .items_end()
            .child(button.into_any_element())
            .when_some(
                self.line_menu.as_ref().filter(|(n, _)| n == id),
                |d, (_, menu)| d.child(menu.render()),
            )
    }

    /// Opens account `id`'s menu of thresholds under its button, `own` checked (None: the
    /// switch's); a value chosen is set at once.
    fn open_line_menu(
        &mut self,
        id: &str,
        own: Option<u8>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some((was, menu)) = self.line_menu.take() {
            menu.close(window, cx);
            if was == id {
                cx.notify();
                return;
            }
        }
        let weak = cx.entity().downgrade();
        let short = rotation::pct(self.model.read(cx).engine.config().switch.short_line);
        let values = std::iter::once(None).chain(rotation::OWN_LINES.map(Some));
        // The menu owns its items.
        let entries: Vec<MenuEntry> = values
            .map(|v| {
                // Allocated: each item's words, once per opening.
                let label = match v {
                    Some(p) => s::switch_pct().replace("{pct}", &p.to_string()),
                    None => format!(
                        "{} ({})",
                        s::switch_own_follows(),
                        s::switch_pct().replace("{pct}", &short.to_string())
                    ),
                };
                // Cloned: each item's handler owns the account and the page it sets.
                let (account, weak) = (id.to_string(), weak.clone());
                MenuItem::new(label)
                    .checked(v == own)
                    .on_select(move |_, cx| {
                        weak.update(cx, |this, cx| {
                            this.model.read(cx).engine.switch_change(SwitchChange::Own {
                                connector: account.clone(),
                                pct: v,
                            });
                            cx.notify();
                        })
                        .ok();
                    })
                    .into()
            })
            .collect();
        let menu = PointerMenu::open(
            entries,
            None,
            window,
            cx,
            |this: &mut Settings, window, cx| {
                if let Some((_, menu)) = this.line_menu.take() {
                    menu.close(window, cx);
                }
                cx.notify();
            },
        );
        // Owned: the page keeps which account's menu is open.
        self.line_menu = Some((id.to_string(), menu));
        cx.notify();
    }

    /// A connector's row in the switch's list: its name, then what it holds (under the name when
    /// the page is too narrow for both).
    fn rotation_row(&self, name: &str, theme: &alpaa_ui::Theme) -> Div {
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(space::S3)
            .min_h(size::CONTROL_MD)
            .pl(space::S4)
            .pr(space::S2)
            .rounded(radius::MD)
            .bg(theme.bg_surface)
            .child(
                div()
                    .flex_1()
                    .min_w(space::S16 * 2.)
                    .text_scale(TextSize::Md)
                    .text_color(theme.text)
                    // Owned: the row's own copy of the connector's name.
                    .child(OneLine::new(name.to_string())),
            )
    }

    /// Up and down in the user's order: one place each click (never past the ends, where the
    /// button is off).
    fn order_buttons(&self, id: &str, at: usize, last: usize, cx: &mut Context<Self>) -> Div {
        let step = |by: i32, icon: IconName, label: &'static str, off: bool| {
            // Owned: the handler names the connector it moves.
            let connector = id.to_string();
            IconButton::new(
                // Allocated: the button's id, once per drawing.
                SharedString::from(format!("switch-move-{by}-{id}")),
                icon,
                label,
            )
            .size(ButtonSize::Sm)
            .disabled(off)
            .on_click(cx.listener(move |this, _, _, cx| {
                // Cloned: the change keeps its own copy of the id.
                let change = SwitchChange::Move {
                    connector: connector.clone(),
                    by,
                };
                this.model.read(cx).engine.switch_change(change);
                cx.notify();
            }))
        };
        div()
            .flex()
            .flex_none()
            .gap(space::S1)
            .child(step(-1, IconName::ArrowUp, s::switch_move_up(), at == 0))
            .child(step(
                1,
                IconName::ArrowDown,
                s::switch_move_down(),
                at == last,
            ))
    }
}
