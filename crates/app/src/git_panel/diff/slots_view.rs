//! The list's rows drawn: a line with its gutter (a click there or on its numbers comments it), a
//! row as read, or a comment under its line, a line high (the field shows its words whole).

use alpaa_ui::{ActiveTheme, Icon, IconName, OneLine, StyledExt, TextSize, Tooltip, space};
use gpui::{
    ClickEvent, Context, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, div, prelude::FluentBuilder,
};

use super::comments::{Slot, lines_said};
use super::draw::{Row, row};
use super::{Body, DiffView};
use crate::strings as s;

impl DiffView {
    /// A row of the list: a line with its gutter, another row as read, or a comment.
    pub(super) fn slot(&self, slot: Slot, cx: &mut Context<Self>) -> Option<gpui::AnyElement> {
        match slot {
            Slot::Row(k) => self.line_slot(k, cx),
            Slot::Comment(n, gone) => self.comment_slot(n, gone, cx),
        }
    }

    fn line_slot(&self, k: usize, cx: &mut Context<Self>) -> Option<gpui::AnyElement> {
        let Body::Rows(drawn) = &self.body else {
            return None;
        };
        let theme = cx.theme();
        let r = drawn.rows.get(k)?;
        let Row::Line {
            mark,
            numbers,
            text,
            ..
        } = r
        else {
            return Some(row(r, theme, None));
        };
        let picked = self.picked();
        let inside = picked.is_some_and(|(a, b)| (a..=b).contains(&k));
        let many = inside && picked.is_some_and(|(a, b)| a != b);
        let tip = if many {
            s::comment_lines()
        } else {
            s::comment_line()
        };
        // The keys' cursor shows its gutter, as a hover would.
        let cursor = self.pick_seen && self.pick.map(|p| p.1) == Some(k);
        let gutter = div()
            .id(("diff-gutter", k))
            .absolute()
            .left_0()
            .top_0()
            .w(space::S6)
            .h_full()
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .when(!cursor, |d| {
                d.opacity(0.).group_hover("diff-line", |s| s.opacity(1.))
            })
            .child(
                Icon::new(IconName::MessageSquarePlus)
                    .size(alpaa_ui::IconSize::Sm)
                    .color(theme.text_muted),
            )
            .tooltip(Tooltip::text(tip))
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                cx.stop_propagation();
                this.comment_from_gutter(k, window, cx);
            }));
        // The numbers take the click too: with the gutter, the target is wider than 28 px.
        let numbers = div()
            .id(("diff-numbers", k))
            .flex_none()
            .cursor_pointer()
            .text_color(theme.text_faint)
            // Shares of the texts made when the diff was read: no copy per frame.
            .child(numbers.clone())
            .tooltip(Tooltip::text(tip))
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                cx.stop_propagation();
                this.comment_from_gutter(k, window, cx);
            }));
        let color = match mark {
            alpaa_engine::changes::Mark::Added => theme.success,
            alpaa_engine::changes::Mark::Removed => theme.danger,
            alpaa_engine::changes::Mark::Kept => theme.text_muted,
        };
        Some(
            div()
                .id(("diff-row", k))
                .group("diff-line")
                .relative()
                .w_full()
                .h(TextSize::Sm.line_height())
                .flex()
                .items_center()
                .gap(space::S4)
                .px(space::S6)
                .whitespace_nowrap()
                // A share of the theme's font name.
                .font_family(theme.font_mono.clone())
                .text_scale(TextSize::Sm)
                .when(inside, |d| d.bg(theme.bg_active))
                .on_click(cx.listener(move |this, e: &ClickEvent, _, cx| {
                    this.click_line(k, e.modifiers().shift, cx)
                }))
                .child(gutter)
                .child(numbers)
                .child(div().flex_none().text_color(color).child(text.clone()))
                .into_any_element(),
        )
    }

    fn comment_slot(&self, n: u32, gone: bool, cx: &mut Context<Self>) -> Option<gpui::AnyElement> {
        let theme = cx.theme();
        let (conv, ..) = self.commented()?;
        let c = self
            .model
            .read(cx)
            .comments(conv)
            .iter()
            .find(|c| c.n == n)?;
        // The first line of the words: the row is a line high, the field shows them all.
        let first = c.body.lines().next().unwrap_or("");
        let editing = self.editor.as_ref().is_some_and(|e| e.n == Some(n));
        // Allocated: the place's words, a few per frame the row shows.
        let mut place = lines_said(c.side, c.from, c.to);
        if gone {
            place.push_str(", ");
            place.push_str(s::comment_gone_line());
        }
        // A plain box around the row, as a line's: it takes the list's whole width.
        Some(
            div()
                .id(("diff-comment", n as usize))
                .w_full()
                .bg(if editing {
                    theme.bg_active
                } else {
                    theme.bg_surface
                })
                .hover(|s| s.bg(theme.bg_hover))
                .cursor_pointer()
                .child(
                    div()
                        .w_full()
                        .h(TextSize::Sm.line_height())
                        .flex()
                        .items_center()
                        .gap(space::S2)
                        .px(space::S6)
                        .text_scale(TextSize::Sm)
                        .child(
                            Icon::new(IconName::MessageSquare)
                                .size(alpaa_ui::IconSize::Sm)
                                .color(theme.text_muted),
                        )
                        .child(div().flex_none().text_color(theme.text_faint).child(place))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .text_color(theme.text)
                                // Copied: the row's words, a line of them, per frame it shows.
                                .child(OneLine::new(first.to_string())),
                        ),
                )
                .tooltip(Tooltip::text(s::comment_edit()))
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    this.edit_comment(n, window, cx)
                }))
                .into_any_element(),
        )
    }
}
