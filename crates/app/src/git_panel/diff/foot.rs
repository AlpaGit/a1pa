//! The page's foot: the field of a comment being written, then the bar of the draft's comments:
//! their count (it opens them all), what the last send came to, and "Send to the agent" (the
//! conversation shown), with a quiet button for another conversation at work in the repository.

use alpaa_engine::feedback::Unsent;
use alpaa_ui::{
    ActiveTheme, Button, ButtonVariant, IconButton, IconName, OneLine, StyledExt, TextSize, radius,
    size, space,
};
use gpui::{ClickEvent, Context, IntoElement, ParentElement, Styled, div, prelude::FluentBuilder};

use super::DiffView;
use crate::model::feedback::Sent;
use crate::strings as s;

impl DiffView {
    /// The field and the bar, when there is a comment or something to say.
    pub(super) fn render_foot(&self, cx: &mut Context<Self>) -> Option<gpui::AnyElement> {
        let (conv, root, path) = self.commented()?;
        let m = self.model.read(cx);
        let all = m.comments(conv);
        let sent = m.comments_sent(conv);
        let going = m.comments_going(conv);
        let theme = cx.theme();
        let elsewhere = all.iter().filter(|c| !c.on(root, path)).count();
        // Allocated: the bar's words, once per frame it shows (a short line).
        let count = match all.len() {
            0 => String::new(),
            1 => s::comments_one().to_string(),
            n => s::comments_many().replace("{n}", &n.to_string()),
        };
        let count = match elsewhere {
            0 => count,
            1 => s::comments_elsewhere_one().replace("{n}", &count),
            k => s::comments_elsewhere_many()
                .replace("{n}", &count)
                .replace("{k}", &k.to_string()),
        };
        let said: String = match sent {
            Some(Sent::Going(_)) => s::comments_sending().to_string(),
            Some(Sent::To { title, kept }) => {
                let title = if title.is_empty() {
                    s::untitled()
                } else {
                    title
                };
                match kept {
                    0 => s::comments_sent().replace("{title}", title),
                    1 => s::comments_sent_kept_one().replace("{title}", title),
                    n => s::comments_sent_kept_many()
                        .replace("{title}", title)
                        .replace("{n}", &n.to_string()),
                }
            }
            Some(Sent::Not(Unsent::Gone)) => s::comments_unsent_gone().to_string(),
            Some(Sent::Not(Unsent::Unkept)) => s::comments_unsent_kept().to_string(),
            Some(Sent::Not(Unsent::Empty)) | None => String::new(),
        };
        if self.editor.is_none() && all.is_empty() && said.is_empty() {
            return None;
        }
        let editing = self.editor.is_some();
        let field = self.editor.as_ref().map(|ed| {
            div()
                .flex_none()
                .mx(space::S6)
                .mt(space::S2)
                .when(all.is_empty() && said.is_empty(), |d| d.mb(space::S4))
                .p(space::S3)
                .flex()
                .flex_col()
                .gap(space::S2)
                .rounded(radius::MD)
                .bg(theme.bg_surface)
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(space::S2)
                        .text_scale(TextSize::Sm)
                        .text_color(theme.text_muted)
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .child(OneLine::new(ed.head.clone())),
                        )
                        .when(ed.n.is_some(), |d| {
                            d.child(
                                IconButton::new(
                                    "comment-remove",
                                    IconName::Trash,
                                    s::comment_remove(),
                                )
                                .on_click(cx.listener(|this, _, _, cx| this.remove_edited(cx))),
                            )
                        })
                        // Escape is the field's own: no key hint here, the page's Close has it.
                        .child(
                            IconButton::new("comment-close", IconName::X, s::close())
                                .on_click(cx.listener(|this, _, _, cx| this.close_editor(cx))),
                        ),
                )
                // Shared: the field's entity.
                .child(ed.field.clone())
                .child(
                    div().flex().justify_end().child(
                        Button::new(
                            "comment-keep",
                            if ed.before.is_some() {
                                s::comment_save()
                            } else {
                                s::comment_add()
                            },
                        )
                        .primary()
                        .small()
                        .shortcut("enter")
                        .on_click(cx.listener(|this, _, _, cx| this.close_editor(cx))),
                    ),
                )
        });
        let barred = !all.is_empty() || !said.is_empty();
        let bar = div()
            .flex_none()
            .h(size::CONTROL_MD + space::S4)
            .px(space::S6)
            .flex()
            .items_center()
            .gap(space::S2)
            // The count opens every comment of the draft; what the last send came to otherwise.
            .when(!all.is_empty() && said.is_empty(), |d| {
                d.child(
                    Button::new("comments-all", count)
                        .variant(ButtonVariant::Ghost)
                        .small()
                        .menu(self.send_menu.is_some())
                        .on_click(cx.listener(|this, e: &ClickEvent, window, cx| {
                            let at = e.mouse_position();
                            this.open_all_menu(at, window, cx)
                        })),
                )
            })
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .text_scale(TextSize::Sm)
                    .text_color(theme.text_muted)
                    .child(OneLine::new(said)),
            )
            .when(!all.is_empty(), |d| {
                d.when(!self.others.is_empty(), |d| {
                    d.child(
                        IconButton::new(
                            "comments-send-other",
                            IconName::ChevronUp,
                            s::comments_send_other(),
                        )
                        .on_click(cx.listener(
                            |this, e: &ClickEvent, window, cx| {
                                let at = e.mouse_position();
                                this.open_send_menu(at, window, cx)
                            },
                        )),
                    )
                })
                .child(
                    Button::new("comments-send", s::comments_send())
                        .icon(IconName::ArrowUp)
                        .small()
                        .when(!editing, |b| b.primary())
                        .busy(going)
                        .on_click(cx.listener(|this, _, _, cx| this.send_here(cx))),
                )
            })
            .children(self.send_menu.as_ref().map(|menu| menu.render()));
        Some(
            div()
                .flex_none()
                .flex()
                .flex_col()
                .children(field)
                .when(barred, |d| d.child(bar))
                .into_any_element(),
        )
    }
}
