//! The coding agent's approvals where they were asked (docs/CONNECTORS.md §6.3), under the item
//! of the last message logged then (the step of its tool call): a card for each one waiting
//! (what it wants, why, three answers), a quiet line for each one answered, here or in another
//! front end, and the line saying the agent works in another mode. What the agent writes after
//! comes below them: nothing moves. The keys answer the first card waiting, from anywhere in
//! the window (`actions`): it shows them. A card never takes the focus: what the user types
//! still goes to the composer.

use alpaa_core::Decision;
use alpaa_ui::{
    ActiveTheme, Button, ButtonVariant, Icon, IconName, IconSize, Kbd, OneLine, StyledExt,
    TextSize, Tooltip, radius, shortcut_hints, space,
};
use gpui::{
    AnyElement, Context, FontWeight, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, anchored, deferred, div, prelude::FluentBuilder,
};

use super::ThreadView;
use crate::actions::{ALLOW_KEYS, ALLOW_TURN_KEYS, DENY_KEYS};
use crate::model::{Ask, Thread};
use crate::strings as s;

/// Lines of an action shown before the rest is asked for (a long diff).
const SHORT: usize = 12;

/// Whether the coding agent waits on the user with nothing written or thought yet.
pub(super) fn waits_silent(t: &Thread) -> bool {
    t.asks.first_waiting().is_some() && t.streaming.is_empty() && t.thinking.is_empty()
}

/// The messages after which an approval shows under the item starting at `first`: its own, up
/// to the next item, or on to the end (in a window, its last message loaded: what comes after
/// is not shown).
fn item_span(t: &Thread, first: u64) -> Option<(u64, Option<u64>)> {
    let k = t.item_index(first)?;
    let until = match t.items.get(k + 1) {
        Some(next) => Some(next.first()),
        None if t.windowed() => t.roots.keys().next_back().map(|i| i + 1),
        None => None,
    };
    Some((first, until))
}

/// What an approval was about, in one line: its action's first line, else its tool.
fn gist(ask: &Ask) -> String {
    ask.approval
        .what
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .map_or_else(|| ask.approval.tool.clone(), str::to_string)
}

/// The action as the card shows it: whole, or its first lines and how many there are.
fn shown_what(what: &str, open: bool) -> (String, Option<usize>) {
    let lines = what.lines().count();
    if open || lines <= SHORT {
        return (what.to_string(), (lines > SHORT).then_some(lines));
    }
    let head: Vec<&str> = what.lines().take(SHORT).collect();
    (head.join("\n"), Some(lines))
}

impl ThreadView {
    /// The approvals asked after the messages of the item starting at `first`, and the mode
    /// line said there, in the order they came; None: none there.
    pub(super) fn render_asks(&mut self, first: u64, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (asks, mode, keyed, instead) = {
            let t = self.model.read(cx).thread_of(self.id.as_deref())?;
            if t.asks.is_empty() {
                return None;
            }
            let (from, until) = item_span(t, first)?;
            let asks: Vec<Ask> = t.asks.within(from, until).cloned().collect();
            let mode = t.asks.ran_in_within(from, until);
            if asks.is_empty() && mode.is_none() {
                return None;
            }
            // The keys answer the active pane's approvals only: elsewhere, no key is offered.
            let model = self.model.read(cx);
            let active = model.panes.len() < 2 || model.panes.active_key() == self.pane;
            let keyed = t
                .asks
                .first_waiting()
                .filter(|_| active)
                .map(|a| a.approval.id.clone());
            // A message declines the cards only while their call runs (one kept for background
            // work, or posed again after a restart, has none to answer it in), all of them.
            let instead = match t.asks.waiting() {
                _ if !t.at_work() => None,
                1 => Some(alpaa_engine::approval::approval_instead()),
                _ => Some(alpaa_engine::approval::approval_instead_many()),
            };
            (asks, mode, keyed, instead)
        };
        Some(
            div()
                .flex()
                .flex_col()
                .gap(space::S3)
                .when_some(mode, |d, mode| {
                    d.child(Self::quiet(
                        s::ran_in().replace("{mode}", s::mode_label(mode)),
                        cx,
                    ))
                })
                .children(asks.iter().map(|ask| match ask.answer {
                    Some(decision) => self.render_answered(ask, decision, cx),
                    None => {
                        let keys = keyed.as_deref() == Some(ask.approval.id.as_str());
                        self.render_card(ask, keys, instead.filter(|_| keys), cx)
                    }
                }))
                .into_any_element(),
        )
    }

    /// An approval answered: one quiet line.
    fn render_answered(&self, ask: &Ask, decision: Decision, cx: &Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let icon = match decision {
            Decision::Deny | Decision::Answered => IconName::X,
            _ => IconName::Check,
        };
        div()
            .flex()
            .items_center()
            .gap(space::S2)
            .text_scale(TextSize::Sm)
            .text_color(theme.text_faint)
            .child(Icon::new(icon).size(IconSize::Sm).color(theme.text_faint))
            .child(OneLine::new(s::answered(decision, &gist(ask))))
            .into_any_element()
    }

    /// An approval waiting: what the agent wants, why, and the three answers. `keyed`: the keys
    /// answer this one (the first waiting).
    fn render_card(
        &self,
        ask: &Ask,
        keyed: bool,
        instead: Option<&'static str>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme().clone();
        let a = &ask.approval;
        let (what, lines) = shown_what(&a.what, ask.open);
        let why = a.why.as_deref().map(str::trim).filter(|w| !w.is_empty());
        let hints = keyed && shortcut_hints(cx);
        let id = a.id.clone();
        let answer = |label: &'static str,
                      variant: ButtonVariant,
                      decision: Decision,
                      keys: &'static str,
                      cx: &mut Context<Self>| {
            let id = id.clone();
            let button = Button::new(SharedString::from(format!("ask-{keys}-{id}")), label)
                .variant(variant)
                .small()
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.model
                        .update(cx, |m, _| m.answer_in(this.id.as_deref(), &id, decision));
                }));
            with_keys(button, keyed.then_some(keys), label, hints)
        };
        let deny = answer(
            s::deny(),
            ButtonVariant::Ghost,
            Decision::Deny,
            DENY_KEYS,
            cx,
        );
        let turn = answer(
            s::allow_turn(),
            ButtonVariant::Secondary,
            Decision::AllowTurn,
            ALLOW_TURN_KEYS,
            cx,
        );
        // One main action at a time: the card the keys answer.
        let allow = answer(
            s::allow(),
            if keyed {
                ButtonVariant::Primary
            } else {
                ButtonVariant::Secondary
            },
            Decision::Allow,
            ALLOW_KEYS,
            cx,
        );
        div()
            .relative()
            .flex()
            .flex_col()
            .gap(space::S3)
            .px(space::S4)
            .py(space::S3)
            .rounded(radius::MD)
            .bg(theme.bg_surface)
            // What it asks and its answers are kept clear of the notice (`crate::clear`).
            .child(crate::clear::keep_clear(false))
            .child(
                div()
                    .flex()
                    .items_baseline()
                    .justify_between()
                    .gap(space::S3)
                    .child(
                        div()
                            .flex_none()
                            .text_scale(TextSize::Md)
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(theme.text)
                            .child(s::need_label(a.need)),
                    )
                    // The tool as the agent names it, for who knows it.
                    .child(
                        div()
                            .flex()
                            .min_w_0()
                            .font_family(theme.font_mono.clone())
                            .text_scale(TextSize::Xs)
                            .text_color(theme.text_faint)
                            .child(OneLine::new(a.tool.clone())),
                    ),
            )
            .when(!what.trim().is_empty(), |d| {
                d.child(
                    div()
                        .px(space::S3)
                        .py(space::S2)
                        .rounded(radius::SM)
                        // Set in the card, in the window's own ground: it reads in both themes.
                        .bg(theme.bg_app)
                        .font_family(theme.font_mono.clone())
                        .text_scale(TextSize::Sm)
                        .text_color(theme.text)
                        .child(what),
                )
            })
            .when_some(lines, |d, n| {
                let label = if ask.open {
                    s::ask_show_less().to_string()
                } else {
                    s::ask_show_all().replace("{n}", &n.to_string())
                };
                let id = a.id.clone();
                d.child(
                    div().flex().child(
                        Button::new(SharedString::from(format!("ask-open-{id}")), label)
                            .link()
                            .small()
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.model.update(cx, |m, cx| {
                                    m.toggle_ask_in(this.id.as_deref(), &id, cx)
                                });
                            })),
                    ),
                )
            })
            .when_some(why, |d, why| {
                d.child(
                    div()
                        .text_scale(TextSize::Sm)
                        .text_color(theme.text_muted)
                        .child(s::clean(why)),
                )
            })
            // What its turn's leave would cover, before it is taken, when a1pa knows it.
            .when_some(alpaa_engine::approval::covers(a), |d, covers| {
                d.child(
                    div()
                        .text_scale(TextSize::Sm)
                        .text_color(theme.text_faint)
                        .child(SharedString::from(covers)),
                )
            })
            // The card the keys answer: a message written now answers it too, declined.
            .when_some(instead, |d, instead| {
                d.child(
                    div()
                        .text_scale(TextSize::Sm)
                        .text_color(theme.text_faint)
                        .child(instead),
                )
            })
            // One main action, last, where the composer's own is.
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .justify_end()
                    .gap(space::S2)
                    .child(deny)
                    .child(turn)
                    .child(allow),
            )
            .into_any_element()
    }
}

/// A card's button, with its keys when they answer this card: in its tooltip, and under it
/// while Cmd/Ctrl is held (`hints`), over what is below, taking no room.
fn with_keys(
    button: Button,
    keys: Option<&'static str>,
    label: &'static str,
    hints: bool,
) -> AnyElement {
    let Some(keys) = keys else {
        return button.into_any_element();
    };
    div()
        .id(SharedString::from(format!("keys-{keys}")))
        .relative()
        .flex()
        .tooltip(Tooltip::with_shortcut(label, keys))
        .child(button)
        .when(hints, |d| {
            d.child(
                div().absolute().top_full().left_0().child(
                    deferred(anchored().snap_to_window_with_margin(space::S2).when_some(
                        alpaa_ui::shown_keys(keys),
                        |d, keys| {
                            // The user's keys in place of a1pa's, none if taken away.
                            d.child(div().pt(space::S1).child(Kbd::keystroke(held_off(&keys))))
                        },
                    ))
                    .with_priority(1),
                ),
            )
        })
        .into_any_element()
}

/// Keys without the Cmd/Ctrl being held to show them: `secondary-shift-y` reads Shift Y.
fn held_off(keys: &str) -> &str {
    keys.strip_prefix("secondary-").unwrap_or(keys)
}

#[cfg(test)]
mod tests {
    use super::*;
    use alpaa_core::{Approval, Need};

    fn ask(what: &str) -> Ask {
        Ask {
            approval: Approval {
                id: "p1".into(),
                need: Need::Edit,
                tool: "fileChange".into(),
                what: what.into(),
                why: None,
                input: Default::default(),
                covers: Default::default(),
            },
            answer: None,
            takes_enter: false,
            open: false,
            after: None,
            placed: true,
            came: std::time::Instant::now(),
            armed: false,
        }
    }

    #[test]
    fn a_long_action_shows_its_first_lines_until_opened() {
        let short = "cargo test";
        assert_eq!(shown_what(short, false), (short.to_string(), None));
        let long: String = (0..30).map(|k| format!("+ line {k}\n")).collect();
        let (head, n) = shown_what(&long, false);
        assert_eq!(head.lines().count(), SHORT);
        assert_eq!(n, Some(30));
        assert_eq!(shown_what(&long, true), (long.clone(), Some(30)));
    }

    #[test]
    fn an_answered_approval_reads_its_first_line() {
        assert_eq!(gist(&ask("\n  src/lib.rs\n@@ -1 +1 @@")), "src/lib.rs");
        assert_eq!(gist(&ask("  ")), "fileChange");
    }
}
