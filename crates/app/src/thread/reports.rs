//! A report or a message of another conversation in the thread (`alpaa_engine::subchats`): one
//! quiet line that names who sent it and what it says, its words under it. A task or a message
//! shows its words; a reply or an approval folds them under the line, unfolded by a click or
//! Enter on the keyboard's cursor, as a turn's steps.

use alpaa_core::Kind;
use alpaa_engine::subchats::said;
use alpaa_ui::focus::focus_ring;
use alpaa_ui::{
    ActiveTheme, Icon, IconButton, IconName, IconSize, StyledExt, TextSize, radius, size, space,
};
use gpui::{
    AnyElement, Context, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, div, prelude::FluentBuilder,
};

use super::ThreadView;

impl ThreadView {
    /// The row of message `first`, a report of another conversation; None: `text` is none.
    pub(super) fn render_report(
        &mut self,
        first: u64,
        kind: Kind,
        text: &str,
        ring: bool,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let report = said::read(kind, text)?;
        // The theme's colors outlive the borrow of `cx` the listener takes.
        let theme = cx.theme().clone();
        let body = said::has_body(report.said) && !report.body.trim().is_empty();
        // Toggled from its default: a task shows its words, a reply folds them.
        let open = body && said::open(report.said) != self.open_steps.contains(&first);
        let line = div()
            .id(("report", first))
            .relative()
            .min_w_0()
            .min_h(size::HIT_MIN)
            .pr(space::S1)
            .flex()
            .items_center()
            .gap(space::S2)
            .text_scale(TextSize::Sm)
            .text_color(theme.text_faint)
            .child(
                Icon::new(match (body, open, report.said) {
                    (false, _, said::Said::Wake) => IconName::Bell,
                    (false, _, said::Said::Shell) => IconName::Terminal,
                    (false, _, _) => IconName::MessageSquare,
                    (true, true, _) => IconName::ChevronDown,
                    (true, false, _) => IconName::ChevronRight,
                })
                .size(IconSize::Sm)
                .color(theme.text_faint),
            )
            .child(div().min_w_0().child(said::line(&report)))
            .when(ring, |d| d.child(focus_ring(radius::SM, cx)))
            .when(body, |d| {
                d.cursor_pointer()
                    .hover(|d| d.text_color(theme.text_muted))
                    .on_click(cx.listener(move |this, _, _, cx| this.toggle_steps(first, cx)))
            });
        // The conversation that sent it, a click away: on hover and on the keyboard's cursor
        // (its menu has it too, Shift+F10).
        let group: gpui::SharedString = format!("report-{first}").into();
        // Owned: the button keeps the sender's id past the item's borrow.
        let sender = report.id.to_string();
        let head = div()
            .flex()
            .items_center()
            .w_full()
            .group(group.clone())
            .child(line)
            // A wake-up comes from the conversation itself: no other conversation to open.
            .when(!report.id.is_empty(), |d| {
                d.child(
                    IconButton::new(
                        ("report-open", first as usize),
                        IconName::ExternalLink,
                        said::subchat_open(),
                    )
                    .reveal_on_hover(group)
                    .revealed(ring)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        // Copied: the click may come more than once.
                        let sender = sender.clone();
                        this.model.update(cx, |m, cx| m.select(&sender, cx));
                    })),
                )
            });
        if !open {
            return Some(head.into_any_element());
        }
        // A command's output cut in its message says where the whole of it is kept.
        let words = self.report_body(first, &said::body(&report), report.said, cx);
        Some(
            div()
                .flex()
                .flex_col()
                .gap(space::S1)
                .child(head)
                .child(div().pl(space::S6).child(words))
                .into_any_element(),
        )
    }
}
