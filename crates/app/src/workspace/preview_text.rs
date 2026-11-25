//! A text file opened whole (a file of the draft, a file of a sent message): it covers the
//! window as an image opened whole does, its name above its words, drawn as a code block (they
//! are selected and copied as a reply's), at the reading width. It takes the focus while it
//! shows and gives it back; Escape or its button closes it. A click inside never closes it: the
//! words are selected there.

use alpaa_ui::Autoscroll;
use alpaa_ui::scrollbar::Scrollbars;
use alpaa_ui::{ActiveTheme, IconButton, IconName, Markdown, OneLine, StyledExt, TextSize};
use alpaa_ui::{size, space};
use gpui::{
    AppContext, Context, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, div, prelude::FluentBuilder,
};

use super::Workspace;
use crate::actions::{Dismiss, PageDown, PageUp};
use crate::model::TextPreview;
use crate::strings as s;

/// What is drawn of a file at most: its first bytes up to a line end. A file past it is said
/// in a line under its words (its other lines are counted); laying out more would hold the
/// window up for a preview.
const DRAWN: usize = 256 * 1024;

impl Workspace {
    pub(super) fn render_text_preview(
        &mut self,
        shown: TextPreview,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let theme = cx.theme().clone();
        let md = match &self.preview.text {
            Some((seq, md)) if *seq == shown.seq => md.clone(),
            _ => {
                let (source, more) = code_block(&shown.text);
                let md = cx.new(|_| Markdown::new(source));
                // Shared: the overlay keeps the rendering while this preview shows.
                self.preview.text = Some((shown.seq, md.clone()));
                self.preview.more = more;
                // A new file opens at its top.
                self.preview.scroll.set_offset(gpui::Point::default());
                md
            }
        };
        let more = self.preview.more;
        div()
            .id("preview")
            .key_context("Overlay Preview")
            .track_focus(&self.preview.focus)
            .on_action(cx.listener(|this, _: &Dismiss, window, cx| this.close_preview(window, cx)))
            // The keys that page the thread page the words while they cover it.
            .on_action(cx.listener(|this, _: &PageUp, _, cx| this.page_preview(true, cx)))
            .on_action(cx.listener(|this, _: &PageDown, _, cx| this.page_preview(false, cx)))
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            // Nothing under it takes the pointer (a tooltip, a hover) while it shows.
            .occlude()
            .bg(theme.bg_app)
            .flex()
            .flex_col()
            .items_center()
            .pt(space::S12)
            .px(space::S6)
            .pb(space::S6)
            .child(
                div()
                    .flex()
                    .w_full()
                    .max_w(size::READING_WIDTH)
                    .pb(space::S3)
                    .text_scale(TextSize::Md)
                    .text_color(theme.text_muted)
                    .child(OneLine::new(shown.name)),
            )
            .child(
                div()
                    .id("preview-text")
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .max_w(size::READING_WIDTH)
                    .overflow_y_scroll()
                    .track_scroll(&self.preview.scroll)
                    .autoscroll(&self.preview.scroll)
                    .scrollbar("preview-text-bar", &self.preview.scroll)
                    .child(md)
                    .when_some(more, |d, n| {
                        d.child(
                            div()
                                .pt(space::S2)
                                .text_scale(TextSize::Sm)
                                .text_color(theme.text_faint)
                                .child(match n {
                                    1 => s::preview_more_line().to_string(),
                                    // Allocated: the line, with its count.
                                    n => s::preview_more_lines().replace("{n}", &n.to_string()),
                                }),
                        )
                    }),
            )
            .child(
                div().absolute().top(space::S3).right(space::S3).child(
                    IconButton::new("preview-close", IconName::X, s::preview_close())
                        .shortcut("escape")
                        .on_click(
                            cx.listener(|this, _, window, cx| this.close_preview(window, cx)),
                        ),
                ),
            )
            .into_any_element()
    }
}

impl Workspace {
    /// The text file opened whole moved by a page of its view, up or down, within its words.
    fn page_preview(&mut self, up: bool, cx: &mut Context<Self>) {
        let scroll = &self.preview.scroll;
        let page = scroll.bounds().size.height * 0.9;
        let max = scroll.max_offset().height;
        let y = scroll.offset().y + if up { page } else { -page };
        scroll.set_offset(gpui::point(scroll.offset().x, y.clamp(-max, gpui::px(0.))));
        cx.notify();
    }
}

/// The file's words as a code block (a fence longer than any run of backticks in them; its name
/// above says what it is), at most `DRAWN` bytes of them, and how many lines are left out.
/// Allocated: the block's source, once per preview.
fn code_block(text: &str) -> (String, Option<usize>) {
    let (drawn, more) = if text.len() > DRAWN {
        let cut = text[..text.floor_char_boundary(DRAWN)]
            .rfind('\n')
            .unwrap_or_else(|| text.floor_char_boundary(DRAWN));
        let left = text[cut..].trim_start_matches('\n').lines().count();
        (&text[..cut], Some(left))
    } else {
        (text, None)
    };
    let run = drawn.split(|c| c != '`').map(str::len).max().unwrap_or(0);
    let fence = "`".repeat(run.max(2) + 1);
    // A file saved with Windows line ends is drawn by its lines, not with a mark at each end.
    (
        format!("{fence}\n{}\n{fence}", drawn.replace("\r\n", "\n")),
        more,
    )
}
