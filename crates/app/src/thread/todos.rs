//! The agent's own list of what it does in the turn at work (`alpaa_core::todos`): a discreet
//! card under what it writes, its steps checked as they go (the step at work marked with the
//! turn's asterisk), gone once the turn ends. Its head, quiet as the steps line, folds it to the
//! step at work and unfolds it again (a click, or Enter on it); a long list shows a few steps
//! and counts the others (`alpaa_engine::todos::shown`).

use alpaa_core::TodoState;
use alpaa_engine::todos::{said as s, shown};
use alpaa_ui::{ActiveTheme, Button, Icon, IconName, IconSize, StyledExt, TextSize, space};
use gpui::{AnyElement, Context, IntoElement, ParentElement, SharedString, Styled, div};

use super::ThreadView;

impl ThreadView {
    /// The card, when the turn at work has a list.
    pub(super) fn render_todos(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let todos = &self.model.read(cx).thread_of(self.id.as_deref())?.todos;
        if todos.is_empty() {
            return None;
        }
        let theme = cx.theme();
        let (faint, muted, text) = (theme.text_faint, theme.text_muted, theme.text);
        let done = todos.iter().filter(|t| t.state == TodoState::Done).count();
        // Allocated: the head's words, drawn while a list shows (a frame comes when it changes).
        let head = s::todos_head()
            .replace("{done}", &done.to_string())
            .replace("{all}", &todos.len().to_string());
        let open = !self.todos_folded;
        let toggle = Button::new("todos-head", SharedString::from(head))
            .ghost()
            .small()
            .icon(match open {
                true => IconName::ChevronDown,
                false => IconName::ChevronRight,
            })
            .tooltip(match open {
                true => s::todos_fold(),
                false => s::todos_unfold(),
            })
            .on_click(cx.listener(|this, _, _, cx| {
                this.todos_folded = !this.todos_folded;
                cx.notify();
            }));
        let (range, more) = shown(todos, open);
        let rows = todos[range].iter().map(|t| {
            let (icon, color) = match t.state {
                TodoState::Done => (IconName::SquareCheck, faint),
                TodoState::Doing => (IconName::Asterisk, text),
                TodoState::Pending => (IconName::Square, muted),
            };
            div()
                .flex()
                .items_start()
                .gap(space::S2)
                .child(
                    div()
                        .flex_none()
                        .pt(space::S1)
                        .child(Icon::new(icon).size(IconSize::Sm).color(faint)),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .line_clamp(2)
                        .text_scale(TextSize::Sm)
                        .text_color(color)
                        // Owned: the step's words, drawn as the agent wrote them (those it
                        // gave for the step at work while it is).
                        .child(t.words().to_string()),
                )
        });
        // Allocated: the count of the steps that follow unshown, when there are.
        let more = (more > 0).then(|| s::todos_more().replace("{n}", &more.to_string()));
        Some(
            div()
                .flex()
                .flex_col()
                .gap(space::S1)
                .pt(space::S2)
                // The head's chevron on the column, as the steps line's: the button's own
                // padding drawn left of it.
                .child(div().flex().ml(-space::S3).child(toggle))
                .children(rows)
                .children(more.map(|more| {
                    div()
                        .pl(space::S6)
                        .text_scale(TextSize::Sm)
                        .text_color(faint)
                        .child(more)
                }))
                .into_any_element(),
        )
    }
}
