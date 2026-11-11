//! The foot's buttons of the Analytics and Usage pages, right above Settings and in its style:
//! an icon of the set and the page's name, always there. The page open is marked as the open
//! conversation is in the list: its button on the active background, its name in the text's
//! color, the signature's mark at the list's edge (nothing when there is none). A second click
//! gives the conversation back.

use alpaa_ui::{ActiveTheme, Icon, IconName, IconSize, StyledExt, TextSize, radius, size, space};
use gpui::{
    Context, InteractiveElement, IntoElement, ParentElement, StatefulInteractiveElement, Styled,
    div, prelude::FluentBuilder,
};

use super::{Page, Workspace};

impl Workspace {
    /// Analytics, then Usage.
    pub(super) fn render_spend_buttons(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex_none()
            .flex()
            .flex_col()
            .child(self.page_button(
                "open-analytics",
                IconName::ChartColumn,
                alpaa_engine::tally::said::title(),
                Page::Analytics,
                cx,
            ))
            .child(self.page_button(
                "open-usage",
                IconName::Gauge,
                alpaa_engine::usage::said::title(),
                Page::Usage,
                cx,
            ))
    }

    fn page_button(
        &self,
        id: &'static str,
        icon: IconName,
        label: &'static str,
        page: Page,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        // The colors it uses, copied out of the theme (the hover's closure keeps its own).
        let (signature, text, muted, active, hover) = {
            let t = cx.theme();
            (t.signature, t.text, t.text_muted, t.bg_active, t.bg_hover)
        };
        let open = self.page == page;
        let mark = (open && !signature.is_transparent()).then(|| {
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
                        .bg(signature),
                )
        });
        div()
            .flex_none()
            .relative()
            .px(space::S3)
            .children(mark)
            .child(
                div()
                    .id(id)
                    .flex()
                    .items_center()
                    .gap(space::S2)
                    .h(size::CONTROL_MD)
                    .px(space::S2)
                    .rounded(radius::MD)
                    .cursor_pointer()
                    .text_scale(TextSize::Md)
                    .text_color(if open { text } else { muted })
                    .when(open, |d| d.bg(active))
                    .hover(move |d| d.bg(hover).text_color(text))
                    .child(Icon::new(icon).size(IconSize::Md).color(if open {
                        text
                    } else {
                        muted
                    }))
                    .child(label)
                    .on_click(cx.listener(move |this, _, window, cx| this.show(page, window, cx))),
            )
    }
}
