//! The automatic switch between connectors (docs/CONNECTORS.md §4), in the Connectors section:
//! off unless the user turns it on, here or from the palette (`alpaa_engine::setting_list`). On,
//! a row each for how it chooses (the most room, the week first, what expires first, the user's
//! order) and its thresholds (the five hours', which every window follows by default, and the
//! week's if it has one), each a dropdown; then a card of the connectors of its list, each a row
//! with its switch (an account in or out of rotation, a key as a last resort or never), an
//! account's own threshold, and under the user's order its moves up and down.

use alpaa_engine::Strategy;
use alpaa_engine::config::Config;
use alpaa_engine::providers::titled;
use alpaa_engine::rotation;
use alpaa_engine::setting_list::SwitchChange;
use alpaa_ui::{ButtonSize, Dropdown, IconButton, IconName, MenuEntry, MenuItem, Switch, space};
use gpui::{
    AnyElement, Context, Div, IntoElement, ParentElement, SharedString, Styled, div,
    prelude::FluentBuilder,
};

use super::{Settings, rows};
use crate::strings as s;

/// A dropdown's choice: its words, whether it is the one in force, the change it makes.
type Choice = (SharedString, bool, SwitchChange);

/// A threshold's words: "90 %".
fn pct(v: u8) -> SharedString {
    // Allocated: the value's words, a few per frame.
    s::switch_pct().replace("{pct}", &v.to_string()).into()
}

impl Settings {
    pub(super) fn render_switch(&self, cfg: &Config, cx: &mut Context<Self>) -> Div {
        let switch_on = cfg.switch.enabled;
        let switch = Switch::new("switch", switch_on).on_toggle(cx.listener(
            move |this, _: &bool, _, cx| {
                this.model.read(cx).engine.set_switch(!switch_on);
                cx.notify();
            },
        ));
        let head = rows::row(s::auto_switch(), Some(s::auto_switch_body()), switch, cx);
        // Allocated: the card's rows, a handful per frame.
        let mut parts: Vec<AnyElement> = vec![head.into_any_element()];
        if !switch_on {
            return rows::card(None, parts, cx);
        }
        parts.extend(self.switch_rules(cfg, cx));
        let connectors = self.render_rotation(cfg, cx);
        div()
            .flex()
            .flex_col()
            .gap(space::S6)
            .child(rows::card(None, parts, cx))
            .children(connectors)
    }

    /// A dropdown of the switch's choices, each set by its one way (`Engine::switch_change`).
    fn switch_menu(
        &self,
        id: impl Into<gpui::ElementId>,
        value: SharedString,
        choices: Vec<Choice>,
        cx: &mut Context<Self>,
    ) -> Dropdown {
        let weak = cx.entity().downgrade();
        Dropdown::new(id, value).entries(move |_, _| {
            choices
                .iter()
                .map(|(label, on, change)| {
                    // Cloned: each item owns its words, its change and a weak handle on the page
                    // (a few words and counts), each time the menu opens.
                    let (change, weak) = (change.clone(), weak.clone());
                    MenuEntry::Item(MenuItem::new(label.clone()).checked(*on).on_select(
                        move |_, cx| {
                            let _ = weak.update(cx, |this, cx| {
                                // Cloned: the engine takes its own copy of the change.
                                this.model.read(cx).engine.switch_change(change.clone());
                                cx.notify();
                            });
                        },
                    ))
                })
                // Allocated: the menu's items, each time it opens.
                .collect()
        })
    }

    /// How the switch chooses, then its two thresholds: a row each, a dropdown each.
    fn switch_rules(&self, cfg: &Config, cx: &mut Context<Self>) -> [AnyElement; 3] {
        let now = cfg.switch.strategy;
        let strategies = rotation::STRATEGIES
            .iter()
            .map(|&k| (s::strategy(k).0.into(), now == k, SwitchChange::Strategy(k)))
            // Allocated: the menu's four choices, once per frame.
            .collect();
        let (name, about) = s::strategy(now);
        let strategy = self.switch_menu("switch-strategy", name.into(), strategies, cx);
        let short_now = rotation::pct(cfg.switch.short_line);
        let shorts = rotation::SHORT_LINES
            .iter()
            .map(|&v| {
                let change = SwitchChange::Line {
                    short: true,
                    pct: v,
                };
                (pct(v), short_now == v, change)
            })
            // Allocated: the menu's choices, once per frame.
            .collect();
        let short = self.switch_menu("switch-short", pct(short_now), shorts, cx);
        let week_now = cfg.switch.week_line.map(rotation::pct);
        let follows = (
            s::switch_week_follows().into(),
            week_now.is_none(),
            SwitchChange::WeekFollows,
        );
        let weeks = std::iter::once(follows)
            .chain(rotation::LONG_LINES.iter().map(|&v| {
                let change = SwitchChange::Line {
                    short: false,
                    pct: v,
                };
                (pct(v), week_now == Some(v), change)
            }))
            // Allocated: as above.
            .collect();
        let week_value = match week_now {
            Some(v) => pct(v),
            None => s::switch_week_follows().into(),
        };
        let week = self.switch_menu("switch-week", week_value, weeks, cx);
        [
            rows::row(s::switch_next(), Some(about), strategy, cx).into_any_element(),
            rows::row(
                s::switch_short_title(),
                Some(s::switch_lines_hint()),
                short,
                cx,
            )
            .into_any_element(),
            rows::row(s::switch_week_title(), None, week, cx).into_any_element(),
        ]
    }

    /// The card of the connectors of the switch's list, under its title: each one's row, its
    /// state under its name, its controls on the right; what an account's threshold does under
    /// the card. None while the list is empty.
    fn render_rotation(&self, cfg: &Config, cx: &mut Context<Self>) -> Option<Div> {
        let my_order = cfg.switch.strategy == Strategy::MyOrder;
        let ids = alpaa_engine::switch_list(cfg);
        let last = ids.len().saturating_sub(1);
        let mut accounts = false;
        // Allocated: a row per connector, once per frame.
        let mut parts: Vec<AnyElement> = Vec::with_capacity(ids.len());
        for (at, id) in ids.into_iter().enumerate() {
            let Some(c) = cfg.connector(id) else {
                continue;
            };
            let key = c.kind.costs_money();
            // In the switch: an account in rotation, a key let in as a last resort (it costs
            // money); the change that turns it the other way.
            let (on, state, change) = if key {
                let paid = cfg.switch.paid.iter().any(|p| p == id);
                let state = match paid {
                    true => s::switch_key_in(),
                    false => s::switch_key_out(),
                };
                // Owned: the change names the connector.
                let change = SwitchChange::Paid {
                    connector: id.to_string(),
                    paid: !paid,
                };
                (paid, state, change)
            } else {
                let out = cfg.switch.out.iter().any(|o| o == id);
                let state = match out {
                    true => s::switch_out(),
                    false => s::switch_in(),
                };
                // Owned: as above.
                let change = SwitchChange::Out {
                    connector: id.to_string(),
                    out: !out,
                };
                (!out, state, change)
            };
            let switch = Switch::new(
                // Allocated: the switch's id, once per drawing.
                SharedString::from(format!("switch-rotation-{id}")),
                on,
            )
            .tooltip(state)
            .on_toggle(cx.listener(move |this, _: &bool, _, cx| {
                // Cloned: each toggle hands the engine its own copy (a few words).
                this.model.read(cx).engine.switch_change(change.clone());
                cx.notify();
            }));
            accounts |= !key;
            let own = (!key).then(|| self.own_line(cfg, id, cx));
            let moves = my_order.then(|| self.order_buttons(id, at, last, cx));
            let controls = div()
                .flex()
                .items_center()
                .gap(space::S2)
                .children(own)
                .child(switch)
                .children(moves);
            parts.push(
                rows::row_owned(
                    // Owned: the row's words, once per drawing.
                    titled(c).into_owned().into(),
                    Some(state.into()),
                    controls,
                    cx,
                )
                .into_any_element(),
            );
        }
        if parts.is_empty() {
            return None;
        }
        let card = rows::card(Some(s::switch_connectors()), parts, cx);
        Some(card.when(accounts, |d| d.child(rows::note(s::switch_own_about(), cx))))
    }

    /// An account's own threshold on its row: a dropdown, the switch's threshold first.
    fn own_line(&self, cfg: &Config, id: &str, cx: &mut Context<Self>) -> Dropdown {
        let own = cfg.switch.window.get(id).copied().map(rotation::pct);
        let value: SharedString = match own {
            // Allocated: the value's words, once per drawing.
            Some(p) => s::switch_own_line().replace("{pct}", &p.to_string()).into(),
            None => s::switch_own_follows().into(),
        };
        let short = rotation::pct(cfg.switch.short_line);
        let choices = std::iter::once(None)
            .chain(rotation::OWN_LINES.map(Some))
            .map(|v| {
                let label = match v {
                    Some(p) => pct(p),
                    // Allocated: the item's words, once per drawing.
                    None => format!("{} ({})", s::switch_own_follows(), pct(short)).into(),
                };
                // Owned: each change names its account.
                let change = SwitchChange::Own {
                    connector: id.to_string(),
                    pct: v,
                };
                (label, v == own, change)
            })
            // Allocated: the menu's choices, once per drawing.
            .collect();
        self.switch_menu(
            // Allocated: the dropdown's id, once per drawing.
            SharedString::from(format!("switch-own-{id}")),
            value,
            choices,
            cx,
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
