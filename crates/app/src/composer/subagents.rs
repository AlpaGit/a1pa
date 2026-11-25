//! The simultaneous work controls, opened from the Agent menu or the palette.

use alpaa_engine::subchats::limits::said;
use alpaa_ui::Autoscroll;
use alpaa_ui::{Popover, StyledExt, TextSize, size, space};
use gpui::{
    AnyElement, AppContext, Context, Entity, FocusHandle, InteractiveElement, IntoElement,
    ParentElement, StatefulInteractiveElement, Styled, Subscription, Window, div,
};

use super::Composer;
use crate::subagent_limits::{Dismiss, Editor};

pub(super) struct Open {
    id: String,
    editor: Entity<Editor>,
    restore: Option<FocusHandle>,
    _sub: Subscription,
}

impl Composer {
    pub fn show_subagents(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // Owned: the opened controls stay tied to this conversation as the user navigates.
        let Some(id) = self.draft_of.clone() else {
            return;
        };
        self.close_mode_menu(window, cx);
        self.close_model_menus(window, cx);
        self.close_adds(window, cx);
        let restore = window.focused(cx);
        // Shared: the editor uses the same engine and conversations as its composer.
        let model = self.model.clone();
        // Owned: the editor keeps its target independently from the popover's guard.
        let target = id.clone();
        let editor = cx.new(|cx| Editor::new(model, Some(target), window, cx));
        let sub = cx.subscribe_in(
            &editor,
            window,
            |this: &mut Self, _, _: &Dismiss, window, cx| this.close_subagents(window, cx),
        );
        editor.read(cx).focus(window, cx);
        self.subagent_limits = Some(Open {
            id,
            editor,
            restore,
            _sub: sub,
        });
        cx.notify();
    }

    pub(super) fn close_subagents(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(open) = self.subagent_limits.take() {
            if let Some(focus) = open.restore {
                window.focus(&focus);
            }
            cx.notify();
        }
    }

    pub(super) fn render_subagents(
        &mut self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let open = self.subagent_limits.as_ref()?;
        if self.draft_of.as_deref() != Some(open.id.as_str()) {
            self.subagent_limits = None;
            return None;
        }
        // Shared: the popover renders the editor retained by the composer.
        let editor = open.editor.clone();
        let scroll = editor.update(cx, |editor, _| editor.scrolling());
        let mut pop = Popover::new().width(size::PICKER_WIDTH);
        if let Some(room) = self.room_over(window) {
            pop = pop.max_height(room);
        }
        Some(
            div()
                .id("subagent-controls")
                .key_context("Overlay")
                .on_action(
                    cx.listener(|this, _: &crate::actions::Dismiss, window, cx| {
                        this.close_subagents(window, cx)
                    }),
                )
                .on_mouse_down_out(
                    cx.listener(|this, _, window, cx| this.close_subagents(window, cx)),
                )
                .child(
                    pop.child(
                        div()
                            .id("subagent-scroll")
                            .flex()
                            .flex_col()
                            .flex_shrink()
                            .min_h_0()
                            .overflow_y_scroll()
                            .track_scroll(&scroll)
                            .autoscroll(&scroll)
                            .p(space::S3)
                            .gap(space::S3)
                            .child(
                                div()
                                    .flex_none()
                                    .text_scale(TextSize::Md)
                                    .child(said::settings()),
                            )
                            .child(div().flex_none().child(editor)),
                    ),
                )
                .into_any_element(),
        )
    }
}
