//! The settings' index in the conversation list's place, in a wide window: its top row ("Back"
//! to the conversation, the room that moves the window), then the sections (`SettingsNav`).
//! Escape closes the settings from it, as from the page.

use alpaa_ui::{ActiveTheme, Button, IconName, size, space};
use gpui::{Context, InteractiveElement, IntoElement, ParentElement, Styled, div};

use super::chrome::MovesWindow;
use super::{Page, Workspace};
use crate::strings as s;

impl Workspace {
    /// Whether the settings' index takes the list's place now.
    pub(super) fn settings_side(&self, window: &gpui::Window) -> bool {
        self.page == Page::Settings && crate::settings::wide(window)
    }

    pub(super) fn render_settings_side(&self, cx: &mut Context<Self>) -> impl IntoElement {
        // Copied: the one color it needs (`Hsla` is `Copy`).
        let bg = cx.theme().bg_sidebar;
        div()
            .id("settings-side")
            .key_context("Overlay")
            .w(size::SIDEBAR)
            .h_full()
            .flex_none()
            .flex()
            .flex_col()
            .bg(bg)
            .child(
                div()
                    .id("settings-side-top")
                    .h(size::TITLEBAR)
                    .flex_none()
                    .flex()
                    .items_center()
                    .px(space::S2)
                    .child(
                        Button::new("settings-side-back", s::settings_back())
                            .ghost()
                            .small()
                            .icon(IconName::ChevronLeft)
                            .shortcut("escape")
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.show(Page::Thread, window, cx)
                            })),
                    )
                    // Only the empty space drags the window, so the button gets its clicks.
                    .child(
                        div()
                            .id("settings-side-drag")
                            .flex_1()
                            .h_full()
                            .moves_window(),
                    ),
            )
            // A handle on the index's view (a count), drawn where it is placed.
            .child(self.settings_nav.clone())
    }
}
