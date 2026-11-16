//! The window's first state when the a1pa already running on its data folder does not answer
//! yet (frozen, or letting the folder go): shown at once, calm, while the window knocks on
//! another thread (`alpaa_engine::host::Knocking`). Then it becomes the workspace (this window
//! hosts) or closes (the running window came to the front). Never two engines on one folder.

use alpaa_ui::{ActiveTheme, StyledExt, TextSize, size, space};
use gpui::{Context, InteractiveElement, IntoElement, ParentElement, Render, Styled, Window, div};

use crate::strings as s;
use crate::workspace::MovesWindow;

#[derive(Default)]
pub struct Joining {
    pub bench: bool,
}

impl Render for Joining {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (bg, muted) = (cx.theme().bg_app, cx.theme().text_muted);
        // A title bar of its own: the window moves and closes like any other while it waits.
        let bar = div()
            .h(size::TITLEBAR)
            .w_full()
            .flex_none()
            .flex()
            .child(div().id("joining-drag").flex_1().h_full().moves_window())
            .children(crate::workspace::window_buttons(window, cx));
        let content = div()
            .size_full()
            .flex()
            .flex_col()
            .bg(bg)
            .child(bar)
            .child(
                div()
                    .flex_1()
                    .flex()
                    .items_center()
                    .justify_center()
                    // The bar's height again below, so the line sits in the window's middle.
                    .pb(size::TITLEBAR)
                    .px(space::S4)
                    .text_scale(TextSize::Md)
                    .text_color(muted)
                    .child(
                        div()
                            .w(size::PALETTE_WIDTH)
                            .max_w_full()
                            .child(if self.bench {
                                alpaa_engine::bench::said::transfer_wait()
                            } else {
                                s::joining_running()
                            }),
                    ),
            )
            .into_any_element();
        // Where the window decorates itself, a frame around it holds its shadow and its edges.
        crate::workspace::frame(window, cx, content)
    }
}
