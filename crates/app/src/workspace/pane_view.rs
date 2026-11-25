//! The panes drawn (`panes`): one as it always was; two side by side, three with one alone on
//! its row, four in a square, each its title line and its close button; their splits, dragged or
//! evened by a double click, each pane keeping its least size; as tabs when they lack room.

use alpaa_ui::autoscroll::MiddleClick;
use alpaa_ui::{
    ActiveTheme, IconButton, IconName, OneLine, StyledExt, TextSize, radius, size, space,
};
use gpui::{
    AnyElement, App, AppContext, Context, DragMoveEvent, InteractiveElement, IntoElement,
    MouseButton, ParentElement, Pixels, SharedString, StatefulInteractiveElement, Styled, Window,
    div, prelude::FluentBuilder, px, relative,
};

use alpaa_engine::panes::MAX;

use super::Workspace;
use super::pane_drop::DraggedSplit;
use super::pane_tabs::pane_title;
use super::panes::PaneViews;
use crate::actions::{
    CollapseItem, ConfirmItem, ContextMenu, ExpandItem, ScrollToEnd, ScrollToStart, SelectNextItem,
    SelectPreviousItem,
};
use crate::strings as s;

impl Workspace {
    /// The panes' area, from the window's size as last told (`viewport`): what the panes share.
    fn panes_area(&self, cx: &App) -> gpui::Size<Pixels> {
        let list = if self.list_open() {
            self.list_width()
        } else {
            px(0.)
        };
        let git = if self.browser.read(cx).open && self.viewport.width >= size::NARROW_WINDOW {
            self.browser_width(cx)
        } else if (self.git.read(cx).is_open() || self.progress.read(cx).open)
            && self.viewport.width >= size::NARROW_WINDOW
        {
            size::SIDE_PANEL
        } else {
            px(0.)
        };
        gpui::size(
            self.viewport.width - list - git,
            self.viewport.height - size::TITLEBAR,
        )
    }

    /// Whether the panes are too small to show side by side: they become tabs.
    pub(super) fn panes_cramped(&self, cx: &App) -> bool {
        let panes = &self.model.read(cx).panes;
        let area = self.panes_area(cx);
        let wide = if panes.has_columns() {
            size::PANE_MIN_W * 2. + space::S2
        } else {
            size::PANE_MIN_W
        };
        let tall = if panes.has_rows() {
            size::PANE_MIN_H * 2. + space::S2
        } else {
            size::PANE_MIN_H
        };
        area.width < wide || area.height < tall
    }

    /// The conversation page: one pane as it always was, else the panes side by side (or as
    /// tabs when they lack room). `git_over`: the git panel lies over the page (a narrow window).
    pub(super) fn render_panes(
        &mut self,
        git_over: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let area = self.panes_area(cx);
        // The splits as kept, each pane held to its least size in this window (a split dragged
        // in a wide window, then the window made narrower); and the panes' places at them.
        let share = |kept: u16, least: Pixels, length: Pixels| {
            let low = if length > px(0.) {
                (least / length).min(0.5)
            } else {
                0.5
            };
            (f32::from(kept) / 1000.).clamp(low, 1. - low)
        };
        let (n, active, rects, x, y, wide_top) = {
            let panes = &self.model.read(cx).panes;
            let x = share(panes.x, size::PANE_MIN_W, area.width);
            let y = share(panes.y, size::PANE_MIN_H, area.height);
            (
                panes.len(),
                panes.active(),
                panes.rects_at(x, y),
                x,
                y,
                panes.wide_top,
            )
        };
        let dragging = self.conv_dragged();
        // One pane (or the views not made yet), or panes too small side by side: the active one
        // alone, under its tabs. A conversation dragged there opens beside it at a side (while
        // another pane fits), or takes its place in the middle.
        let alone = n <= 1 || self.panes.len() != n;
        if alone || self.tabs {
            let at = active.min(self.panes.len().saturating_sub(1));
            let pane = self.render_pane(at, false, true, git_over, window, cx);
            let key = self.panes.get(at).map(|p| p.key);
            // Four already: no side takes a fifth (it takes a pane's place).
            let sides = if n < MAX { 1 } else { MAX };
            return div()
                .flex_1()
                .min_h_0()
                .flex()
                .flex_col()
                .when(!alone, |d| d.child(self.render_tabs(window, cx)))
                .child(
                    div()
                        .relative()
                        .flex_1()
                        .min_h_0()
                        .flex()
                        .child(pane)
                        .when(dragging, |d| {
                            d.children(key.map(|key| self.drop_here(key, cx)))
                                .children(self.drop_sides(sides, false, 0., cx))
                        }),
                )
                .into_any_element();
        }
        // The column split runs where two panes meet side by side: the whole height, or the
        // row with two.
        let (col_top, col_h) = match n {
            3 if wide_top => (y, 1. - y),
            3 => (0., y),
            _ => (0., 1.),
        };
        let mut panes = div().id("panes").relative().flex_1().min_h_0();
        // The pane at the bottom right holds the notice: the last one, in reading order.
        for (k, r) in rects.into_iter().enumerate().take(n) {
            // Half the space between two panes on each side that meets another.
            let half = space::S1;
            let pane = self.render_pane(k, true, k + 1 == n, git_over, window, cx);
            let key = self.panes[k].key;
            panes = panes.child(
                div()
                    .absolute()
                    .left(relative(r.x))
                    .top(relative(r.y))
                    .w(relative(r.w))
                    .h(relative(r.h))
                    .flex()
                    .when(r.x > 0., |d| d.pl(half))
                    .when(r.x + r.w < 0.999, |d| d.pr(half))
                    .when(r.y > 0., |d| d.pt(half))
                    .when(r.y + r.h < 0.999, |d| d.pb(half))
                    .child(pane)
                    .when(dragging, |d| d.child(self.drop_here(key, cx))),
            );
        }
        panes
            .child(self.render_split(true, x, col_top, col_h, cx))
            .when(n >= 3, |d| d.child(self.render_split(false, y, 0., 1., cx)))
            .when(dragging, |d| {
                d.children(self.drop_sides(n, wide_top, y, cx))
            })
            .on_drag_move(cx.listener(|this, e: &DragMoveEvent<DraggedSplit>, _, cx| {
                let Some(split) = e.dragged_item().downcast_ref::<DraggedSplit>() else {
                    return;
                };
                let (at, from, length, least) = if split.columns {
                    (
                        e.event.position.x,
                        e.bounds.left(),
                        e.bounds.size.width,
                        size::PANE_MIN_W,
                    )
                } else {
                    (
                        e.event.position.y,
                        e.bounds.top(),
                        e.bounds.size.height,
                        size::PANE_MIN_H,
                    )
                };
                if length <= px(0.) {
                    return;
                }
                // Each side keeps its least size, as far as the area allows.
                let low = (least / length).min(0.5);
                let share = ((at - from) / length).clamp(low, 1. - low);
                let thousandths = (share * 1000.).round() as u16;
                let columns = split.columns;
                this.model.update(cx, |m, cx| {
                    if columns {
                        m.set_split(Some(thousandths), None, cx)
                    } else {
                        m.set_split(None, Some(thousandths), cx)
                    }
                });
            }))
            // The drag ends, over the panes or anywhere else: the splits are kept for the next
            // run (unchanged, nothing is written).
            .on_drop(cx.listener(|this, _: &DraggedSplit, _, cx| {
                this.model.update(cx, |m, _| m.keep_split());
            }))
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| this.model.update(cx, |m, _| m.keep_split())),
            )
            .into_any_element()
    }

    /// A split, to drag (and a double click evens the panes): its hit target as wide as a
    /// control, over the space between the panes, a quiet line on hover. It hides what is under
    /// it from the pointer: a press there grabs the split, never the pane beside it.
    fn render_split(
        &self,
        columns: bool,
        at: f32,
        from: f32,
        length: f32,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let theme = cx.theme();
        // A fixed name, shared (no copy) by the split and its line's hover.
        let group: SharedString = if columns { "split-x" } else { "split-y" }.into();
        let line = div()
            .when(columns, |d| d.w(size::RING).h_full())
            .when(!columns, |d| d.h(size::RING).w_full())
            .rounded(radius::FULL)
            .group_hover(group.clone(), |s| s.bg(theme.bg_active));
        div()
            .id(group.clone())
            .group(group)
            .absolute()
            .occlude()
            .flex()
            .items_center()
            .justify_center()
            .when(columns, |d| {
                d.left(relative(at))
                    .ml(-size::HIT_MIN / 2.)
                    .w(size::HIT_MIN)
                    .top(relative(from))
                    .h(relative(length))
                    .cursor_col_resize()
            })
            .when(!columns, |d| {
                d.top(relative(at))
                    .mt(-size::HIT_MIN / 2.)
                    .h(size::HIT_MIN)
                    .left(relative(from))
                    .w(relative(length))
                    .cursor_row_resize()
            })
            .child(line)
            .on_drag(DraggedSplit { columns }, |d, _, _, cx| cx.new(|_| *d))
            .on_click(cx.listener(|this, e: &gpui::ClickEvent, _, cx| {
                if e.click_count() >= 2 {
                    this.model.update(cx, |m, cx| m.even_split(cx));
                }
            }))
    }

    /// One pane: its title line (`head`, from two panes), its thread (in its zone of F6), and
    /// its composer; `notice`: the notice floats over its thread (the pane at the bottom right).
    /// It holds the focus a press on what takes none leaves (its title line, the composer's
    /// card): what is typed then goes to the active pane, this one.
    fn render_pane(
        &self,
        k: usize,
        head: bool,
        notice: bool,
        git_over: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(p) = self.panes.get(k) else {
            return div().flex_1().into_any_element();
        };
        let key = p.key;
        // The thread given the focus by F6 says so, inside its edges, until the cursor on a
        // message shows it there.
        let ring = p.zone.is_focused(window)
            && alpaa_ui::focus_visible(cx)
            && !p.thread.read(cx).has_cursor();
        div()
            .id(("pane", key))
            // Shared: the pane's name, made once, for its head's hover.
            .group(p.group.clone())
            .track_focus(&p.root)
            .flex_1()
            .min_w_0()
            .min_h_0()
            .flex()
            .flex_col()
            // Pressed here: this pane is the active one before the press acts in it.
            .capture_any_mouse_down(
                cx.listener(move |this, _, window, cx| this.pane_pressed(key, window, cx)),
            )
            .when(head, |d| d.child(self.render_pane_head(k, window, cx)))
            .child(
                // The thread's zone, and the notice over it, beside it rather than in it: the
                // notice's buttons are not the thread's (its keys, its focus).
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .child(self.render_thread_zone(p, ring, cx))
                    .when(notice, |d| {
                        d.child(crate::clear::measure_area(
                            self.notice.is_some() || self.notice_leaving(),
                        ))
                        .children(self.render_notice_over(git_over, window, cx))
                    }),
            )
            // Shared: the pane's composer view, a counted handle.
            .child(p.composer.clone())
            .into_any_element()
    }

    /// A pane's title line, over its reading column as its composer's card is: its
    /// conversation's title (the active pane's in the text's color), and its close button on
    /// hover and while the keyboard's focus is in the pane.
    fn render_pane_head(
        &self,
        k: usize,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let p = &self.panes[k];
        let key = p.key;
        let (active, title) = {
            let model = self.model.read(cx);
            (k == model.panes.active(), pane_title(model, key))
        };
        let color = if active {
            cx.theme().text
        } else {
            cx.theme().text_muted
        };
        let focused = p.has_focus(window, cx) && alpaa_ui::focus_visible(cx);
        div()
            .flex_none()
            .h(size::CONTROL_MD)
            .px(space::S6)
            .flex()
            .justify_center()
            .child(
                div()
                    .w_full()
                    .h_full()
                    .flex()
                    .items_center()
                    .gap(space::S2)
                    .text_scale(TextSize::Sm)
                    .text_color(color)
                    // A middle click on the title closes the pane, as on its tab.
                    .on_middle_click(
                        ("pane-head", key),
                        cx.listener(move |this, _, window, cx| {
                            this.close_pane_key(key, window, cx)
                        }),
                    )
                    .child(div().flex_1().min_w_0().child(OneLine::new(title)))
                    .child(
                        IconButton::new(("pane-close", key), IconName::X, s::pane_close())
                            .size(alpaa_ui::ButtonSize::Sm)
                            .shortcut(crate::actions::CLOSE_PANE_KEYS)
                            .tab_stop(false)
                            // Shared: the pane's name, made once.
                            .reveal_on_hover(p.group.clone())
                            .revealed(focused)
                            .on_click(cx.listener(move |this, _, window, cx| {
                                cx.stop_propagation();
                                this.close_pane_key(key, window, cx)
                            })),
                    ),
            )
    }

    /// The thread of pane `p`, in its zone of F6: its messages from the keyboard (a cursor, a
    /// message's menu), and the ring F6 shows (`ring`) until the cursor on a message shows it
    /// there.
    fn render_thread_zone(
        &self,
        p: &PaneViews,
        ring: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        // Shared: the zone's handlers act on this pane's thread (counted handles).
        let (next, back, menu, confirm, unfold, fold) = (
            p.thread.clone(),
            p.thread.clone(),
            p.thread.clone(),
            p.thread.clone(),
            p.thread.clone(),
            p.thread.clone(),
        );
        // Shared: Enter reads whether the zone itself has the focus.
        let zone = p.zone.clone();
        // Shared: Home and End act on this pane's thread (counted handles).
        let (top, end) = (p.thread.clone(), p.thread.clone());
        div()
            .relative()
            .flex_1()
            .min_h_0()
            .track_focus(&p.zone)
            .key_context("ThreadZone")
            .on_action(move |_: &ScrollToStart, _, cx| top.update(cx, |t, cx| t.jump_to_top(cx)))
            .on_action(move |_: &ScrollToEnd, _, cx| end.update(cx, |t, cx| t.jump_to_bottom(cx)))
            .on_action(move |_: &SelectNextItem, _, cx| {
                next.update(cx, |t, cx| t.cursor_step(false, cx))
            })
            .on_action(move |_: &SelectPreviousItem, _, cx| {
                back.update(cx, |t, cx| t.cursor_step(true, cx))
            })
            .on_action(move |_: &ContextMenu, window, cx| {
                menu.update(cx, |t, cx| t.cursor_menu(window, cx))
            })
            // A finished turn's details, folded (the setting "Thread"): the right arrow opens
            // those of the cursor's turn, the left one folds them.
            // Only when the zone itself has the focus, as Enter: a card or a button inside it
            // keeps its own arrows.
            .on_action({
                // Shared: as above.
                let zone = p.zone.clone();
                move |_: &ExpandItem, window, cx| {
                    if zone.is_focused(window) {
                        unfold.update(cx, |t, cx| t.cursor_fold(true, cx));
                    } else {
                        cx.propagate();
                    }
                }
            })
            .on_action({
                // Shared: as above.
                let zone = p.zone.clone();
                move |_: &CollapseItem, window, cx| {
                    if zone.is_focused(window) {
                        fold.update(cx, |t, cx| t.cursor_fold(false, cx));
                    } else {
                        cx.propagate();
                    }
                }
            })
            // Enter unfolds the cursor's steps only when the zone itself has the focus: a
            // button inside it takes its own Enter.
            .on_action(move |_: &ConfirmItem, window, cx| {
                if zone.is_focused(window) {
                    confirm.update(cx, |t, cx| t.cursor_confirm(window, cx));
                } else {
                    cx.propagate();
                }
            })
            // Shared: the pane's thread view, a counted handle.
            .child(p.thread.clone())
            .when(ring, |d| {
                d.child(
                    div()
                        .absolute()
                        .top(space::S2)
                        .bottom(space::S2)
                        .left(space::S2)
                        .right(space::S2)
                        .child(alpaa_ui::focus::focus_ring(radius::LG, cx)),
                )
            })
    }
}
