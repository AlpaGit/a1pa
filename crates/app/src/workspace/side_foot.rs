//! The foot of the list: one row of icons, their names in their tooltips (AGENTS.md §4: an icon
//! without a label has one): Import (it opens the choice of the conversations to import,
//! `import_open`, and never hides), Analytics and Usage (`side_spend`), the phone (its page, where
//! the code shows; hidden with a right click, "Hide" with Undo, the palette shows it again), then
//! Settings at the row's end. A page open marks its icon as the open conversation is marked in
//! the list. Above the row, the machine's processors and memory (`crate::meter`, hidden the same
//! way), and over them the card of a phone waiting for the user's answer.

use alpaa_engine::config::{ENTRY_MACHINE, ENTRY_PHONE};
use alpaa_ui::{IconButton, IconName, size, space};
use gpui::{
    Context, InteractiveElement, MouseButton, ParentElement, SharedString, Styled, div,
    prelude::FluentBuilder,
};

use super::{Page, Workspace};
use crate::strings as s;

impl Workspace {
    pub(super) fn render_side_foot(&self, cx: &mut Context<Self>) -> gpui::Div {
        let phones = self.model.read(cx).phones.phones.len();
        let phone = self.phone_foot(cx).icon.then(|| {
            // The tooltip's words: a fixed text, the count put in for more (a few bytes, once per
            // frame the foot is drawn).
            let label: SharedString = match phones {
                0 => s::phone_entry_title().into(),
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
                .child(self.page_button(
                    "open-phones",
                    IconName::Smartphone,
                    label,
                    Page::Phone,
                    cx,
                ))
        });
        let import = IconButton::new("import-entry", IconName::Download, s::import_title())
            .hint_beside(true)
            .on_click(cx.listener(|this, _, window, cx| this.open_import(window, cx)));
        div()
            .flex_none()
            .flex()
            .flex_col()
            .children(self.render_phone_asking(cx))
            .when(self.meter_kept(cx), |d| {
                d.child(
                    div()
                        .id("machine-row")
                        .on_mouse_down(
                            MouseButton::Right,
                            self.entry_menu_listener(ENTRY_MACHINE, cx),
                        )
                        // Shared: the meter's entity, drawn here.
                        .child(self.meter.clone()),
                )
            })
            .child(
                div()
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap(space::S1)
                    .px(space::S3)
                    .h(size::SIDEBAR_FOOT)
                    .child(import)
                    .child(self.page_button(
                        "open-analytics",
                        IconName::ChartColumn,
                        alpaa_engine::tally::said::title().into(),
                        Page::Analytics,
                        cx,
                    ))
                    .child(self.page_button(
                        "open-usage",
                        IconName::Gauge,
                        alpaa_engine::usage::said::title().into(),
                        Page::Usage,
                        cx,
                    ))
                    .when_some(phone, |d, phone| d.child(phone))
                    .child(div().flex_1())
                    .child(self.page_button(
                        "open-settings",
                        IconName::Settings,
                        s::settings().into(),
                        Page::Settings,
                        cx,
                    )),
            )
    }
}
