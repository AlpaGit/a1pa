//! The page drawn: the file's head (its name, its folder, its counts in their colors, how it
//! changed, a quiet button to open it, and one to close the page), then its lines, a virtualized
//! list that scrolls sideways for a long line, each line's comments under it; at the foot, the
//! field of a comment being written and the bar that sends the comments.

use alpaa_ui::Autoscroll;
use alpaa_ui::scrollbar::Scrollbars;
use alpaa_ui::{ActiveTheme, IconButton, IconName, OneLine, StyledExt, TextSize, size, space};
use gpui::{
    Context, IntoElement, ListHorizontalSizingBehavior, ParentElement, Render, Styled, Window, div,
    prelude::FluentBuilder, uniform_list,
};

use super::comments::Slot;
use super::{Body, DiffEvent, DiffView};
use crate::strings as s;

impl DiffView {
    fn render_head(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let theme = cx.theme();
        let Some(head) = &self.head else {
            return div().into_any_element();
        };
        // Shares of the texts made when the file was read: no copy per frame.
        let open = head.open.is_some();
        // Its words name the editor it opens in, else the system's app (made once per read).
        let open_label = head.open_label.clone();
        div()
            .flex_none()
            .flex()
            .flex_col()
            .gap(space::S1)
            .px(space::S6)
            .pt(space::S4)
            .pb(space::S3)
            .child(
                div()
                    .h(size::CONTROL_SM)
                    .flex()
                    .items_center()
                    .gap(space::S2)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .items_baseline()
                            .gap(space::S2)
                            .child(
                                div()
                                    .flex()
                                    .min_w_0()
                                    .text_scale(TextSize::Md)
                                    .text_color(theme.text)
                                    .child(OneLine::new(head.name.clone())),
                            )
                            // The folder gives way first, from its start: its end tells it apart.
                            .child(
                                div()
                                    .flex()
                                    .flex_1()
                                    .min_w_0()
                                    .text_scale(TextSize::Sm)
                                    .text_color(theme.text_faint)
                                    .child(OneLine::new(head.dir.clone()).keep_end()),
                            ),
                    )
                    .child(
                        div()
                            .flex_none()
                            .flex()
                            .items_center()
                            .gap(space::S2)
                            .text_scale(TextSize::Sm)
                            .children(
                                head.kind
                                    .map(|k| div().text_color(theme.text_muted).child(k)),
                            )
                            .child(
                                div()
                                    .flex()
                                    .gap(space::S1)
                                    // A share of the theme's font name.
                                    .font_family(theme.font_mono.clone())
                                    .children(
                                        head.added
                                            .clone()
                                            .map(|a| div().text_color(theme.success).child(a)),
                                    )
                                    .children(
                                        head.removed
                                            .clone()
                                            .map(|r| div().text_color(theme.danger).child(r)),
                                    ),
                            ),
                    )
                    .when(open, |d| {
                        d.child(
                            IconButton::new("diff-open", IconName::ExternalLink, open_label)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    // Read when clicked: the path stays the head's. Copied: the
                                    // opening owns the file and its repository.
                                    if let Some((path, root)) =
                                        this.head.as_ref().and_then(|h| h.open.clone())
                                    {
                                        this.model.update(cx, |m, cx| {
                                            let key = m.project_key();
                                            m.open_file(path, Some(root), key, cx);
                                        });
                                    }
                                })),
                        )
                    })
                    .child(
                        IconButton::new("diff-close", IconName::X, s::close())
                            .shortcut("escape")
                            .on_click(cx.listener(|_, _, _, cx| cx.emit(DiffEvent::Close))),
                    ),
            )
            .children(head.from.clone().map(|from| {
                div()
                    .flex()
                    .text_scale(TextSize::Sm)
                    .text_color(theme.text_muted)
                    .child(OneLine::new(from).keep_end())
            }))
            .into_any_element()
    }

    fn render_body(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        let theme = cx.theme();
        // A sentence in place of the lines, as a note among them reads.
        let sentence = |text: gpui::SharedString| {
            div()
                .px(space::S6)
                .h(TextSize::Sm.line_height())
                .flex()
                .items_center()
                .text_scale(TextSize::Sm)
                .text_color(theme.text_faint)
                .child(text)
                .into_any_element()
        };
        // A file with no lines to show still shows its comments, under its sentence.
        let with_comments =
            |this: &DiffView, said: gpui::AnyElement, cx: &mut Context<DiffView>| {
                // Built per frame: a few comments at most.
                let rows: Vec<gpui::AnyElement> = this
                    .slots
                    .iter()
                    .filter_map(|s| this.slot(*s, cx))
                    .collect();
                div()
                    .flex()
                    .flex_col()
                    .gap(space::S2)
                    .child(said)
                    .children(rows)
                    .into_any_element()
            };
        match &self.body {
            Body::Reading => div().into_any_element(),
            Body::Slow => sentence(s::diff_reading().into()),
            Body::Note(text) => {
                let said = sentence((*text).into());
                with_comments(self, said, cx)
            }
            // Git's words, whole.
            Body::Failed(text) => {
                let said = sentence(text.clone());
                with_comments(self, said, cx)
            }
            Body::Rows(drawn) => {
                // The widest row's slot: the list measures it alone.
                let widest = self
                    .slots
                    .iter()
                    .position(|s| *s == Slot::Row(drawn.widest));
                let list = uniform_list(
                    "git-diff",
                    self.slots.len(),
                    cx.processor(
                        |this: &mut DiffView, range: std::ops::Range<usize>, _, cx| {
                            // The rows in view, drawn from the texts made when they were read.
                            range
                                .filter_map(|k| this.slots.get(k).copied())
                                .filter_map(|slot| this.slot(slot, cx))
                                .collect::<Vec<_>>()
                        },
                    ),
                )
                .with_horizontal_sizing_behavior(ListHorizontalSizingBehavior::Unconstrained)
                .with_width_from_item(widest)
                // Shared: the keys and the wheel scroll the same list (a handle).
                .track_scroll(self.scroll.clone())
                .autoscroll(&self.scroll)
                .scrollbar("git-diff-bar", &self.scroll)
                .size_full()
                // The sides' room is each row's own: a list that scrolls sideways counts its
                // own padding twice (S3 at its foot is S6 drawn).
                .pb(space::S3);
                div()
                    .relative()
                    .size_full()
                    .child(list)
                    .child(self.wheel_taker(cx))
                    .into_any_element()
            }
        }
    }
}

impl Render for DiffView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let bg = cx.theme().bg_app;
        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(bg)
            .child(self.render_head(cx))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .child(self.render_body(cx)),
            )
            .children(self.render_foot(cx))
    }
}
