//! The conversation list: one row per family of branches, by recency, virtualized (AGENTS.md §7:
//! a list of thousands of conversations draws only what shows). Under the pointer it holds its
//! order (AGENTS.md §3: nothing moves under the cursor): a reply arriving changes what a row
//! shows, never where it is; the new order comes once the pointer leaves.

use alpaa_ui::autoscroll::MiddleClick;
use alpaa_ui::{
    ActiveTheme, IconButton, IconName, Kbd, OneLine, StyledExt, TextSize, focus::focus_ring,
    focus_visible, radius, size, space,
};
use gpui::{
    Context, InteractiveElement, IntoElement, MouseButton, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder,
};

use super::Workspace;
use super::side_grid as grid;
use super::side_marks::Waits;
use crate::strings as s;

pub(super) use super::side_rows::SideRow;

/// The deepest level of the tree set in from its parent (`side_grid`).
const DEEPEST: usize = 4;

impl Workspace {
    /// The pointer came over the list, or left it: held, it keeps its order; let go, it takes
    /// the order of now.
    pub(super) fn hold_list(&mut self, held: bool, cx: &mut Context<Self>) {
        if self.side_held == held {
            return;
        }
        self.side_held = held;
        if !held {
            self.relist(cx);
            cx.notify();
        }
    }

    pub(super) fn render_side_row(
        &mut self,
        ix: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let theme = cx.theme().clone();
        let Some(row) = self.side_rows.get(ix).cloned() else {
            return div().into_any_element();
        };
        let family = match row {
            SideRow::Heading(label) => return Self::render_day(ix, label, cx),
            SideRow::Section {
                section,
                count,
                open,
            } => return self.render_section(ix, section, count, open, window, cx),
            SideRow::Project {
                key,
                name,
                count,
                open,
                urgent,
            } => return self.render_project(ix, key, name, count, open, urgent, window, cx),
            SideRow::Copy { branch, .. } => return self.render_copy(branch, cx),
            SideRow::More { key, hidden, open } => {
                return self.render_more(key, hidden, open, window, cx);
            }
            SideRow::Conversation(f) => *f,
        };
        let model = self.model.read(cx);
        let current = model.current.clone();
        // While the Analytics or Usage page shows, its button at the foot is the one marked.
        // A child shown (in no row of its own): the row of the conversation it comes from.
        let selected = self.side_selected.as_deref() == Some(family.root.as_str())
            && !matches!(self.page, super::Page::Analytics | super::Page::Usage);
        // Open in another pane: the branch it shows (a click goes to its pane), marked quietly.
        let beside = (!selected)
            .then(|| family.members.iter().find(|m| model.shown(m)).cloned())
            .flatten();
        // At work: a turn running or settling, not one waiting for a limit's end or a retry.
        let busy = family
            .members
            .iter()
            .any(|m| model.threads.get(m).is_some_and(|t| t.at_work()));
        let asks = family
            .members
            .iter()
            .any(|m| model.threads.get(m).is_some_and(|t| t.asks.waits()));
        let failed = family
            .members
            .iter()
            .any(|m| model.threads.get(m).is_some_and(|t| t.failure.is_some()));
        // How many things call the user here, the badge's rule (`attention`): its disc.
        let calls = super::attention::of_family(model, &family, |m| self.side_risen.contains(m));
        let waits = match calls {
            // Nothing calls the user: a failure a1pa repairs or retries on its own, quiet.
            0 => failed.then(|| Waits::Quiet(s::mark_trouble())),
            // Its words: a question first; else a goal blocked on the user's answer; else a
            // failure to act on; else what calls the user in its track, risen here.
            n => Some(Waits::Calls(
                n,
                if asks || alpaa_engine::questions::waits_for_user(&family.latest) {
                    s::mark_waiting()
                } else if alpaa_engine::goal::waits_for_user(family.latest.goal.as_ref()) {
                    alpaa_engine::goal::said::goal_waits_you()
                } else if family.members.iter().any(|m| self.side_risen.contains(m)) {
                    alpaa_engine::subchats::track::track_row_waits()
                } else {
                    s::mark_failure()
                },
            )),
        };
        // A turn that ended while the user looked elsewhere, a failure first, and its branch.
        let unseen = model.seen.worst(family.members.iter());
        // The row opens the branch marked, so its click takes the mark away; else the branch
        // shown last, or the newest one. Owned: the row's handlers keep it.
        // The row of the conversation shown keeps it: its other versions are under its message.
        let id = match unseen {
            _ if selected && current.as_ref().is_some_and(|c| family.members.contains(c)) => {
                current.unwrap_or_default()
            }
            Some((marked, _)) => marked.clone(),
            None => beside
                .clone()
                .or_else(|| self.history.last_of(&family.members).cloned())
                .unwrap_or_else(|| family.latest.id.clone()),
        };
        let unseen = unseen.map(|(_, u)| u);
        let beside = beside.is_some();
        let trash_id = id.clone();
        let rename_id = id.clone();
        // Ids follow the family, which stays while its branches come and go.
        let root = family.root.clone();
        // The keyboard's cursor is on this row: it shows its ring and its actions.
        // Before the cursor is placed, it is on the conversation shown.
        let cursor = self.side_focused(window)
            && focus_visible(cx)
            && self
                .side_cursor
                .as_deref()
                .map_or(selected, |c| c == root.as_str());
        // Cmd/Ctrl held: the first nine rows show the key that opens them.
        let ordinal = self.side_rows[..ix]
            .iter()
            .filter(|r| matches!(r, SideRow::Conversation(_)))
            .count()
            + 1;
        // Only the digit: Cmd/Ctrl is the key being held; the user's own keys whole, when the
        // user gave the row's action other keys (none when none).
        let hint = match ordinal <= 9 && alpaa_ui::shortcut_hints(cx) && !cursor {
            // Owned: the action's name, once per row drawn while the hints show.
            true => match alpaa_ui::keys_for(&format!("a1pa::OpenConversation{ordinal}")) {
                Some(user) => user.map(|k| alpaa_ui::shortcut_text(&k)),
                None => Some(ordinal.to_string()),
            },
            false => None,
        };
        let menu = self
            .row_menu
            .as_ref()
            .filter(|m| m.root == root && !m.menu.at_pointer())
            .map(|m| m.menu.render());
        // What the row's actions sit on: the row's background, hovered or at rest.
        // Opaque, as the row looks: the overlays are translucent, and the title must not show
        // through the actions.
        let hover_bg = theme.bg_sidebar.blend(theme.bg_hover);
        let rest_bg = if selected {
            theme.bg_sidebar.blend(theme.bg_active)
        } else {
            theme.bg_sidebar
        };
        let group_name: SharedString = format!("row-{root}").into();
        // On the list's grid (`side_grid`): a shared working copy and delegated ancestry each
        // set the row in by a level.
        let head = self.side_rows[..ix]
            .iter()
            .enumerate()
            .rev()
            .find(|(_, r)| {
                matches!(
                    r,
                    SideRow::Project { .. } | SideRow::Section { .. } | SideRow::Copy { .. }
                )
            });
        let in_copy = match head {
            Some((at, SideRow::Copy { count, .. })) => {
                let roots = self.side_rows[at + 1..=ix].iter().filter(|r| matches!(r, SideRow::Conversation(f) if self.side_tree.get(&f.root).is_none_or(|n| n.depth == 0))).count();
                roots <= *count
            }
            _ => false,
        };
        let tree = self.side_tree.get(&family.root);
        let depth = tree.map_or(0, |n| n.depth);
        // Keep the title readable in a narrow sidebar even for a very deep delegation chain:
        // past `DEEPEST`, a child stays on its parent's level, and no line joins them (it would
        // run straight down into the child's chevron).
        let base = usize::from(in_copy);
        let level = base + depth.min(DEEPEST);
        let parent_axis = grid::axis_at(base + depth.saturating_sub(1).min(DEEPEST));
        let icon_axis = grid::axis_at(level);
        let joined = depth > 0 && depth <= DEEPEST;
        let disclosure = tree.filter(|n| n.children).map(|node| {
            // Owned: the click handler outlives the row's borrowed tree facts.
            let root = family.root.clone();
            IconButton::new(
                // A changed disclosure gets fresh hover state, so its previous tooltip closes.
                SharedString::from(format!("side-tree-{root}-{}", node.open)),
                if node.open {
                    IconName::ChevronDown
                } else {
                    IconName::ChevronRight
                },
                if node.open {
                    s::side_tree_close()
                } else {
                    s::side_tree_open()
                },
            )
            .tab_stop(false)
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.toggle_side_tree(&root, cx);
            }))
        });
        // Descendants inherit the tree's indentation, but only a genuinely shared copy's
        // header can replace their own branch/PR information.
        let shared_copy = in_copy
            && matches!(head, Some((_, SideRow::Copy { copy, .. }))
            if family.latest.in_copy().is_some_and(|c| c.path == *copy));
        let info = self.info_line(&family, shared_copy, cx);
        // At its end, when it shows no state: the time of its last activity, quiet.
        let updated = family.latest.updated;
        let probe = self.card_probe(&root);
        let pinned = family.pinned.is_some();
        let title = if family.latest.title.is_empty() {
            s::untitled().to_string()
        } else {
            family.latest.title.clone()
        };
        // The open conversation's mark, at the list's edge: the signature's touch (AGENTS.md §4),
        // nothing when there is none.
        // Open in another pane: the same mark, neutral (the panes side by side).
        let mark_color = if selected {
            (!theme.signature.is_transparent()).then_some(theme.signature)
        } else {
            beside.then_some(theme.text_faint)
        };
        let mark = mark_color.map(|color| {
            div()
                .absolute()
                .left_0()
                .top_0()
                .bottom_0()
                .flex()
                .items_center()
                .child(
                    div()
                        .w(size::RING)
                        .h(size::ROW_MARK)
                        .rounded_tr(radius::FULL)
                        .rounded_br(radius::FULL)
                        .bg(color),
                )
        });
        // Dragged to the panes: it opens beside them, or in place of one.
        let dragged = super::pane_drop::DraggedConversation {
            // Copied: the drag outlives the row.
            id: id.clone(),
            title: SharedString::from(title.clone()),
        };
        // Shared by the click's handler and the middle click's, which open it beside: one copy
        // of the id for both (an `Rc`, where two `String`s would be two).
        let open_id: std::rc::Rc<str> = std::rc::Rc::from(id.as_str());
        let middle_id = std::rc::Rc::clone(&open_id);
        // Its state at the end (`side_marks`): waiting on the user first, then at work, then a
        // turn ended unseen. The actions stop short of it: it stays where it was, readable.
        let state = self.row_mark(&root, waits, busy, unseen, cx);
        let actions_end = match state.is_some() {
            true => space::S8 + space::S2,
            false => space::S1,
        };
        // Its end, the same width whatever it shows (a state, a time, nothing), so the title's
        // cut never moves; a date, past a week, may take more.
        let time = state.is_none().then(|| {
            alpaa_engine::sections::said::row_time(updated, chrono::Utc::now().timestamp_millis())
        });
        let end = div()
            .flex_none()
            .min_w(space::S8 + space::S2)
            .flex()
            .justify_end()
            .text_scale(TextSize::Xs)
            .text_color(theme.text_faint)
            .children(state)
            .children(time);
        // Copied: the hover's handler owns the row it is for.
        let hover_root = root.clone();
        // Allocated: the row's id, once per drawing; shared by its middle click (a count, no
        // copy of its text).
        let row_id = SharedString::from(format!("conv-{root}"));
        div()
            .px(space::S2)
            .pb(space::S1)
            .relative()
            .children(mark)
            .child(
                div()
                    .id(row_id.clone())
                    .group(group_name.clone())
                    .relative()
                    .flex()
                    .items_center()
                    .gap(space::S2)
                    .min_h(size::SIDE_ROW)
                    .when(info.is_some(), |d| d.py(space::S1))
                    .pl(grid::glyph_at(level))
                    .pr(space::S3)
                    .rounded(radius::MD)
                    .cursor_pointer()
                    .text_scale(TextSize::Md)
                    .text_color(if selected || beside {
                        theme.text
                    } else {
                        theme.text_muted
                    })
                    .when(selected, |d| d.bg(theme.bg_active))
                    .hover(|d| d.bg(theme.bg_hover).text_color(theme.text))
                    .children(probe)
                    // Continuing stems use the same axes through every visible descendant row
                    // (the stems of the rows joined to their parent).
                    .children(
                        (0..DEEPEST)
                            .filter(|guide| tree.is_some_and(|n| n.guides & (1 << guide) != 0))
                            .map(|guide| {
                                div()
                                    .absolute()
                                    .left(grid::axis_at(base + guide))
                                    .top(-space::S1)
                                    .bottom(-space::S1)
                                    .w(size::HAIRLINE)
                                    .bg(theme.text_faint)
                            }),
                    )
                    // The elbow follows actual row height, including a secondary branch label.
                    .when(joined, |d| {
                        d.child(
                            div()
                                .absolute()
                                .left(parent_axis)
                                .top(-space::S1)
                                .bottom(gpui::relative(0.5))
                                .w(icon_axis - parent_axis)
                                .border_b(size::HAIRLINE)
                                .border_color(theme.text_faint)
                                .child(
                                    div()
                                        .absolute()
                                        .left_0()
                                        .top_0()
                                        .bottom_0()
                                        .w(size::HAIRLINE)
                                        .bg(theme.text_faint),
                                ),
                        )
                        .when(tree.is_some_and(|n| !n.last), |d| {
                            d.child(
                                div()
                                    .absolute()
                                    .left(parent_axis)
                                    .top_0()
                                    .bottom(-space::S1)
                                    .w(size::HAIRLINE)
                                    .bg(theme.text_faint),
                            )
                        })
                    })
                    .when(
                        tree.is_some_and(|n| n.children && n.open) && depth < DEEPEST,
                        |d| {
                            d.child(
                                div()
                                    .absolute()
                                    .left(icon_axis)
                                    .top(gpui::relative(0.5))
                                    .mt(space::S2)
                                    .bottom(-space::S1)
                                    .w(size::HAIRLINE)
                                    .bg(theme.text_faint),
                            )
                        },
                    )
                    // Kept empty without children: every title starts on the same column.
                    .child(grid::glyph(disclosure))
                    .on_hover(cx.listener(move |this, over: &bool, _, cx| {
                        this.hover_row(&hover_root, *over, cx)
                    }))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w_0()
                            .child(OneLine::new(title))
                            .children(info),
                    )
                    .child(end)
                    // The row's actions, over its end (before its state, when it has one): they
                    // show on hover and on the keyboard's cursor, on the row's own background,
                    // and take no room at rest: the title keeps its width and never moves.
                    .child(
                        div()
                            .absolute()
                            .top_0()
                            .bottom_0()
                            .right(actions_end)
                            .flex()
                            .items_center()
                            .when(cursor, |d| d.child(fade(rest_bg)))
                            .when(!cursor, |d| {
                                d.child(
                                    div()
                                        .w(space::S4)
                                        .h_full()
                                        .group_hover(group_name.clone(), |s| {
                                            s.bg(fade_bg(hover_bg))
                                        }),
                                )
                            })
                            .child(
                                div()
                                    .h_full()
                                    .flex()
                                    .items_center()
                                    .gap(space::S1)
                                    .pr(space::S1)
                                    .when(cursor, |d| d.bg(rest_bg))
                                    .group_hover(group_name.clone(), |s| s.bg(hover_bg))
                                    .child(
                                        IconButton::new(
                                            SharedString::from(format!("pin-{root}")),
                                            if pinned {
                                                IconName::PinOff
                                            } else {
                                                IconName::Pin
                                            },
                                            if pinned {
                                                s::unpin_conversation()
                                            } else {
                                                s::pin_conversation()
                                            },
                                        )
                                        .shortcut("secondary-shift-p")
                                        .tab_stop(false)
                                        .reveal_on_hover(group_name.clone())
                                        .revealed(cursor)
                                        .on_click(
                                            cx.listener({
                                                let root = root.clone();
                                                move |this, _, _, cx| {
                                                    cx.stop_propagation();
                                                    this.toggle_pin(root.clone(), cx)
                                                }
                                            }),
                                        ),
                                    )
                                    .child(
                                        IconButton::new(
                                            SharedString::from(format!("rename-{root}")),
                                            IconName::Pencil,
                                            s::rename_conversation(),
                                        )
                                        .shortcut("f2")
                                        .tab_stop(false)
                                        .reveal_on_hover(group_name.clone())
                                        .revealed(cursor)
                                        .on_click(
                                            cx.listener(move |this, _, window, cx| {
                                                cx.stop_propagation();
                                                this.side_rename(rename_id.clone(), window, cx)
                                            }),
                                        ),
                                    )
                                    .child(
                                        IconButton::new(
                                            SharedString::from(format!("trash-{root}")),
                                            IconName::Trash,
                                            s::trash_conversation(),
                                        )
                                        .shortcut("delete")
                                        .tab_stop(false)
                                        .reveal_on_hover(group_name)
                                        .revealed(cursor)
                                        .on_click(
                                            cx.listener(move |this, _, _, cx| {
                                                cx.stop_propagation();
                                                this.trash_conversation(trash_id.clone(), cx)
                                            }),
                                        ),
                                    ),
                            ),
                    )
                    .when_some(hint, |d, keys| {
                        d.child(
                            div()
                                .absolute()
                                .top_0()
                                .bottom_0()
                                .right(space::S2)
                                .flex()
                                .items_center()
                                .child(fade(rest_bg))
                                .child(
                                    div()
                                        .h_full()
                                        .flex()
                                        .items_center()
                                        .bg(rest_bg)
                                        .child(Kbd::keystroke(&keys)),
                                ),
                        )
                    })
                    .when(cursor, |d| d.child(focus_ring(radius::MD, cx)))
                    // A right click: the row's menu, as Shift+F10 opens it on the cursor.
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener({
                            let root = root.clone();
                            move |this, event: &gpui::MouseDownEvent, window, cx| {
                                cx.stop_propagation();
                                // The pointer leads: no ring on what the menu gives back.
                                alpaa_ui::focus::note_pointer(window, cx);
                                this.open_row_menu(root.clone(), Some(event.position), window, cx)
                            }
                        }),
                    )
                    // Opened by the keyboard: under the row (at the pointer, the list draws it).
                    .when_some(menu, |d, menu| {
                        d.child(
                            div()
                                .absolute()
                                .top_full()
                                .right_0()
                                .w(size::MENU_WIDTH)
                                .child(menu),
                        )
                    })
                    .on_drag(dragged, {
                        let ws = cx.entity().downgrade();
                        move |d, _, _, cx| {
                            // Copied: the chip draws its own.
                            let chip = gpui::AppContext::new(cx, |_| d.clone());
                            let weak = chip.downgrade();
                            ws.update(cx, |this, cx| this.drag_started(weak, cx)).ok();
                            chip
                        }
                    })
                    // Cmd/Ctrl and a click: beside the conversations shown.
                    .on_click(cx.listener(move |this, e: &gpui::ClickEvent, window, cx| {
                        if e.modifiers().secondary() {
                            this.open_beside(&open_id, None, window, cx)
                        } else {
                            this.select(&id, window, cx)
                        }
                    }))
                    // So does a middle click; a middle press dragged on it scrolls the list.
                    .on_middle_click(
                        row_id,
                        cx.listener(move |this, _, window, cx| {
                            this.open_beside(&middle_id, None, window, cx)
                        }),
                    ),
            )
            .into_any_element()
    }
}

/// The fade the row's actions start with, over the end of the title: from nothing to `bg`.
fn fade_bg(bg: gpui::Hsla) -> gpui::Background {
    gpui::linear_gradient(
        90.,
        gpui::linear_color_stop(bg.opacity(0.), 0.),
        gpui::linear_color_stop(bg, 1.),
    )
}

fn fade(bg: gpui::Hsla) -> gpui::Div {
    div().w(space::S4).h_full().bg(fade_bg(bg))
}
