//! A button of the foot's row that opens a page (Analytics, Usage, the phone, Settings): an icon
//! of the set, its name in its tooltip. The page open is marked: its icon on, as a toggle that is
//! on. A second click gives the conversation back.

use alpaa_ui::{IconButton, IconName};
use gpui::{Context, IntoElement, SharedString};

use super::{Page, Workspace};

impl Workspace {
    pub(super) fn page_button(
        &self,
        id: &'static str,
        icon: IconName,
        label: SharedString,
        page: Page,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        IconButton::new(id, icon, label)
            .hint_beside(true)
            .selected(self.page == page)
            .on_click(cx.listener(move |this, _, window, cx| this.show(page, window, cx)))
    }
}
