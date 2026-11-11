//! The foot of the list: "Connect your phone" while no phone is paired (`phone_entry`),
//! "Import conversations", always (it opens the choice of the conversations to import,
//! `import_open`), Analytics and Usage (`side_spend`), then Settings, with a small phone icon
//! beside it once a phone is paired. Each row hides with a right click ("Hide", Undo in the
//! notice); the palette shows them again, and what they open stays in the palette and the
//! settings.

use alpaa_engine::config::ENTRY_PHONE;
use alpaa_ui::{
    ActiveTheme, Icon, IconButton, IconName, IconSize, StyledExt, TextSize, radius, size, space,
};
use gpui::{
    App, Context, InteractiveElement, IntoElement, MouseButton, ParentElement,
    StatefulInteractiveElement, Styled, div, prelude::FluentBuilder,
};

use super::{Page, Workspace};
use crate::strings as s;

impl Workspace {
    /// A quiet row of the foot on one line: an icon and its words, brighter under the pointer.
    fn foot_line(
        &self,
        id: &'static str,
        icon: IconName,
        words: &'static str,
        cx: &App,
    ) -> gpui::Stateful<gpui::Div> {
        let theme = cx.theme();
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
            .text_color(theme.text_muted)
            .hover(|d| d.bg(theme.bg_hover).text_color(theme.text))
            .child(Icon::new(icon).size(IconSize::Md).color(theme.text_muted))
            .child(words)
    }

    /// "Connect your phone" on one line, in a short window: a click opens the phone's page, where
    /// the code shows.
    pub(super) fn render_phone_line(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        div()
            .flex_none()
            .px(space::S3)
            .child(
                self.foot_line(
                    "phone-entry",
                    IconName::Smartphone,
                    s::phone_entry_title(),
                    cx,
                )
                .on_mouse_down(
                    MouseButton::Right,
                    self.entry_menu_listener(ENTRY_PHONE, cx),
                )
                .on_click(cx.listener(|this, _, window, cx| this.show(Page::Phone, window, cx))),
            )
            .into_any_element()
    }

    /// The import row has its place whenever the list is open: it never hides, not even on the
    /// user's gesture (their choice), and an import done keeps it (another conversation may be
    /// wanted later).
    fn import_row_wanted(&self) -> bool {
        self.list_open()
    }

    pub(super) fn render_side_foot(&self, cx: &mut Context<Self>) -> gpui::Div {
        let theme = cx.theme().clone();
        // Always there, so one quiet line, like Settings under it: where conversations come from
        // shows on hover.
        let import = self.import_row_wanted().then(|| {
            div().flex_none().px(space::S3).child(
                self.foot_line("import-entry", IconName::Download, s::import_title(), cx)
                    .tooltip(alpaa_ui::Tooltip::text(
                        alpaa_engine::import::said::pick_sources(),
                    ))
                    .on_click(cx.listener(|this, _, window, cx| this.open_import(window, cx))),
            )
        });
        let phones = self.model.read(cx).phones.phones.len();
        let icon = self.phone_foot(cx).icon.then(|| {
            // The tooltip's words: a fixed text for one, the count put in for more (a few bytes,
            // once per frame while phones are paired).
            let label: gpui::SharedString = match phones {
                1 => s::phones_linked_one().into(),
                n => s::phones_linked_many()
                    .replace("{n}", &n.to_string())
                    .into(),
            };
            div()
                .id("phone-icon")
                .on_mouse_down(
                    MouseButton::Right,
                    self.entry_menu_listener(ENTRY_PHONE, cx),
                )
                .child(
                    IconButton::new("open-phones", IconName::Smartphone, label).on_click(
                        cx.listener(|this, _, window, cx| this.show(Page::Phone, window, cx)),
                    ),
                )
        });
        div()
            .flex_none()
            .flex()
            .flex_col()
            // The phone's first: when its card or row goes, nothing under the pointer moves.
            .children(self.render_phone_asking(cx))
            .children(self.render_phone_row(cx))
            .children(import)
            // The Analytics and Usage pages, right above Settings (`side_spend`).
            .child(self.render_spend_buttons(cx))
            .child(
                div()
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_between()
                    .px(space::S3)
                    .h(size::SIDEBAR_FOOT)
                    .child(
                        div()
                            .id("open-settings")
                            .flex()
                            .items_center()
                            .gap(space::S2)
                            .h(size::CONTROL_MD)
                            .px(space::S2)
                            .rounded(radius::MD)
                            .cursor_pointer()
                            .text_scale(TextSize::Md)
                            .text_color(theme.text_muted)
                            .hover(|d| d.bg(theme.bg_hover).text_color(theme.text))
                            .child(
                                Icon::new(IconName::Settings)
                                    .size(IconSize::Md)
                                    .color(theme.text_muted),
                            )
                            .child(s::settings())
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.show(Page::Settings, window, cx)
                            })),
                    )
                    .when_some(icon, |d, icon| d.child(icon)),
            )
    }
}
