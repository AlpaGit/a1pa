//! A list's items from the keyboard (AGENTS.md §3: keyboard first) and as rows. The items are one
//! tab stop; inside, Up and Down move a cursor from item to item, Enter unfolds the cursor's item
//! (its texts, what it waits for, its notes and questions), Alt+Up and Alt+Down move it, Delete
//! drops it (Undo brings it back), Shift+F10 or the Menu key open its menu under its row, as a
//! right click opens it at the pointer.

use alpaa_engine::worklists::{Item, List, State, said};
use alpaa_ui::focus::note_pointer;
use alpaa_ui::{
    ActiveTheme, IconName, IconSize, OneLine, StyledExt, TextSize, focus_visible, radius, size,
    space,
};
use gpui::{
    AnyElement, Context, InteractiveElement, IntoElement, MouseButton, ParentElement,
    StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder, svg,
};

use super::{WorklistEvent, WorklistPanel};
use crate::actions::{
    ConfirmItem, ContextMenu, DropItem, MoveItemDown, MoveItemUp, SelectNextItem,
    SelectPreviousItem,
};

/// An item's state at a glance: an icon of the one set.
fn state_icon(s: State) -> IconName {
    match s {
        State::Todo => IconName::Square,
        State::Doing => IconName::Pencil,
        State::Done => IconName::Check,
        State::Verified => IconName::SquareCheck,
        State::Dropped => IconName::Minus,
    }
}

/// `text` with its first letter small, as it reads after a comma.
fn lowered(text: &str) -> String {
    let mut chars = text.chars();
    // Allocated: the line, once per row drawn.
    chars
        .next()
        .map_or_else(String::new, |c| c.to_lowercase().chain(chars).collect())
}

impl WorklistPanel {
    /// The item the cursor is on: the one it was put on if it is still there, else the first.
    pub(super) fn cursor_at(&self, cx: &gpui::App) -> Option<u32> {
        let list = self.list(cx)?;
        self.cursor
            .filter(|n| list.item(*n).is_some())
            .or_else(|| list.items.first().map(|i| i.id))
    }

    fn move_cursor(&mut self, delta: isize, cx: &mut Context<Self>) {
        let Some(list) = self.list(cx) else {
            return;
        };
        let Some(at) = self.cursor_at(cx) else {
            return;
        };
        let k = list.items.iter().position(|i| i.id == at).unwrap_or(0) as isize;
        let next = (k + delta).clamp(0, list.items.len() as isize - 1) as usize;
        self.cursor = list.items.get(next).map(|i| i.id);
        cx.notify();
    }

    /// Enter: the cursor's item unfolded, or folded again.
    fn toggle_unfold(&mut self, cx: &mut Context<Self>) {
        let at = self.cursor_at(cx);
        self.unfolded = if self.unfolded == at { None } else { at };
        cx.notify();
    }

    /// The items as a tab stop with their cursor's keys, around `list`.
    pub(super) fn items_keys(&self, list: AnyElement, cx: &Context<Self>) -> gpui::Div {
        div()
            .flex()
            .flex_col()
            .gap(space::S1)
            .track_focus(&self.items_focus)
            .key_context("WorklistItems")
            .on_action(cx.listener(|this, _: &SelectNextItem, _, cx| this.move_cursor(1, cx)))
            .on_action(cx.listener(|this, _: &SelectPreviousItem, _, cx| this.move_cursor(-1, cx)))
            .on_action(cx.listener(|this, _: &ConfirmItem, _, cx| this.toggle_unfold(cx)))
            .on_action(cx.listener(|this, _: &MoveItemUp, _, cx| {
                if let Some(n) = this.cursor_at(cx) {
                    this.move_item(n, true, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &MoveItemDown, _, cx| {
                if let Some(n) = this.cursor_at(cx) {
                    this.move_item(n, false, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &DropItem, _, cx| {
                if let Some(n) = this.cursor_at(cx) {
                    this.set_state(n, State::Dropped, said::dropped(), cx);
                }
            }))
            .on_action(cx.listener(|this, _: &ContextMenu, window, cx| {
                if let Some(n) = this.cursor_at(cx) {
                    this.open_item_menu(n, None, window, cx);
                }
            }))
            .child(list)
    }

    /// The title of the conversation `id`, as its line shows it.
    fn title_of(&self, id: &str, cx: &gpui::App) -> String {
        // Owned: the row keeps it.
        match self.model.read(cx).meta(id).map(|m| m.title.trim()) {
            Some(t) if !t.is_empty() => t.to_string(),
            _ => crate::strings::untitled().to_string(),
        }
    }

    /// Item `i`'s row: its state, number and title, its holder; unfolded, its texts and notes.
    pub(super) fn item_row(
        &self,
        list: &List,
        i: &Item,
        window: &Window,
        cx: &Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme();
        let n = i.id;
        let here = self.cursor_at(cx) == Some(n);
        // The cursor's row marked from the keyboard, and while its menu is open (the menu holds
        // the focus then).
        let ring = here
            && ((focus_visible(cx) && self.items_focus.is_focused(window))
                || self.item_menu.is_some());
        let finished = matches!(i.state, State::Verified | State::Dropped);
        let status = said::status(i);
        let waits = !list.ready(i) && i.state == State::Todo;
        let after = (!i.after.is_empty()).then(|| {
            // Allocated: the numbers, once per row drawn.
            let ids: Vec<String> = i.after.iter().map(u32::to_string).collect();
            said::after().replace("{ids}", &ids.join(", "))
        });
        // Held while it is worked on; once finished, who did it (dropped: no one to name); not
        // when its chat bears the item's own title, which the row says already.
        let holder = i
            .holder
            .as_deref()
            .filter(|_| i.state != State::Dropped)
            .map(|h| self.title_of(h, cx))
            .filter(|t| *t != i.title)
            .map(|t| {
                let words = if i.state.finished() {
                    said::done_by()
                } else {
                    said::held_by()
                };
                words.replace("{title}", &t)
            });
        let unfolded = self.unfolded == Some(n);
        let menu = self
            .item_menu
            .as_ref()
            .filter(|m| here && !m.at_pointer())
            .map(|m| m.render());
        let line = |text: String, color| {
            div()
                .min_w_0()
                .text_scale(TextSize::Xs)
                .text_color(color)
                .child(OneLine::new(text))
        };
        let head = div()
            .id(("worklist-item", n as usize))
            .flex()
            .items_start()
            .gap(space::S2)
            .px(space::S2)
            .py(space::S1)
            .min_h(size::HIT_MIN)
            .rounded(radius::SM)
            .cursor_pointer()
            .when(ring || unfolded, |d| d.bg(theme.bg_active))
            .when(!ring && !unfolded, |d| d.hover(|d| d.bg(theme.bg_hover)))
            .on_mouse_down(MouseButton::Left, |_, window, cx| note_pointer(window, cx))
            .on_click(cx.listener(move |this, _, window, cx| {
                this.cursor = Some(n);
                this.unfolded = if this.unfolded == Some(n) {
                    None
                } else {
                    Some(n)
                };
                window.focus(&this.items_focus);
                cx.notify();
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, ev: &gpui::MouseDownEvent, window, cx| {
                    this.open_item_menu(n, Some(ev.position), window, cx);
                }),
            )
            .child(
                svg()
                    .mt(space::S1)
                    .path(state_icon(i.state).path())
                    .size(IconSize::Sm.pixels())
                    .flex_none()
                    .text_color(match i.state {
                        State::Doing => theme.text,
                        State::Verified => theme.success,
                        _ => theme.text_faint,
                    }),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .flex()
                            .gap(space::S1)
                            .text_scale(TextSize::Sm)
                            .child(
                                div()
                                    .flex_none()
                                    .text_color(theme.text_faint)
                                    .child(format!("{n}.")),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .text_color(if finished {
                                        theme.text_muted
                                    } else {
                                        theme.text
                                    })
                                    .child(OneLine::new(i.title.clone())),
                            ),
                    )
                    // Its state in words (the icon alone says it to no one), then what it waits
                    // for or who holds it.
                    .child(line(
                        match status.or(holder) {
                            // After a comma, its first letter small: one sentence.
                            Some(more) => format!("{}, {}", said::state(i.state), lowered(&more)),
                            // Allocated: the line, once per row drawn.
                            None => said::state(i.state).to_string(),
                        },
                        theme.text_muted,
                    ))
                    .children(after.filter(|_| waits).map(|a| line(a, theme.text_faint))),
            );
        let body = unfolded.then(|| self.item_body(i, cx));
        div()
            .relative()
            .flex()
            .flex_col()
            .child(head)
            .children(body)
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
            .into_any_element()
    }

    /// An unfolded item: its texts (or their fields while edited), what it waits for, its notes
    /// and questions, and its conversation one click away.
    fn item_body(&self, i: &Item, cx: &Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let n = i.id;
        if let Some(e) = self.editing.as_ref().filter(|e| e.item == n) {
            return div()
                .flex()
                .flex_col()
                .gap(space::S2)
                .px(space::S2)
                .py(space::S2)
                .child(e.title.clone())
                .child(e.what.clone())
                .child(e.done_when.clone())
                .child(
                    div()
                        .flex()
                        .gap(space::S2)
                        .child(
                            alpaa_ui::Button::new("worklist-save", said::save())
                                .small()
                                .on_click(
                                    cx.listener(|this, _, window, cx| this.save_edit(window, cx)),
                                ),
                        )
                        .child(
                            alpaa_ui::Button::new("worklist-cancel", said::cancel())
                                .variant(alpaa_ui::ButtonVariant::Ghost)
                                .small()
                                .on_click(
                                    cx.listener(|this, _, window, cx| this.cancel_edit(window, cx)),
                                ),
                        ),
                )
                .into_any_element();
        }
        let part = |head: &'static str, text: &str| {
            (!text.trim().is_empty()).then(|| {
                div()
                    .flex()
                    .flex_col()
                    .gap(space::S1)
                    .child(
                        div()
                            .text_scale(TextSize::Xs)
                            .text_color(theme.text_faint)
                            .child(head),
                    )
                    .child(
                        div()
                            .text_scale(TextSize::Sm)
                            .text_color(theme.text_muted)
                            // Copied: the row keeps its text.
                            .child(text.trim().to_string()),
                    )
            })
        };
        let notes = (!i.notes.is_empty()).then(|| {
            // The latest three: the others in the conversation that wrote them.
            let lines = i.notes.iter().rev().take(3).rev().map(|note| {
                div()
                    .text_scale(TextSize::Sm)
                    .text_color(theme.text_muted)
                    // Copied: the row keeps its text.
                    .child(note.text.trim().to_string())
            });
            div()
                .flex()
                .flex_col()
                .gap(space::S1)
                .child(
                    div()
                        .text_scale(TextSize::Xs)
                        .text_color(theme.text_faint)
                        .child(said::notes()),
                )
                .children(lines)
        });
        let open = i.holder.clone().map(|h| {
            alpaa_ui::Button::new(("worklist-open", n as usize), said::open_holder())
                .variant(alpaa_ui::ButtonVariant::Ghost)
                .small()
                .on_click(cx.listener(move |_, _, _, cx| {
                    // Copied: the click may come again.
                    cx.emit(WorklistEvent::Open(h.clone()));
                }))
        });
        let edit = alpaa_ui::Button::new(("worklist-edit", n as usize), said::edit())
            .variant(alpaa_ui::ButtonVariant::Ghost)
            .small()
            .on_click(cx.listener(move |this, _, window, cx| this.edit_item(n, window, cx)));
        div()
            .flex()
            .flex_col()
            .gap(space::S3)
            .pl(space::S8)
            .pr(space::S2)
            .py(space::S2)
            .children(part(said::what_hint(), &i.what))
            .children(part(said::done_when_hint(), &i.done_when))
            .children(notes)
            .children(i.asked.iter().map(|q| {
                let answer = q.answer.as_deref().unwrap_or(said::waits_answer());
                div()
                    .text_scale(TextSize::Sm)
                    .text_color(theme.text_muted)
                    // Allocated: the question and its answer, once per row drawn.
                    .child(format!("{} {answer}", q.text.trim()))
            }))
            // Its review is said on its row already.
            .child(div().flex().gap(space::S2).child(edit).children(open))
            .into_any_element()
    }
}
