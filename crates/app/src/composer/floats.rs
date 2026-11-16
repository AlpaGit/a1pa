//! What floats over the composer's card, one at a time in practice: the model list and panel, the
//! mode menu, the `/` commands, the drafts put aside, the history, the messages to go to, and what the "+" button opens. Each is
//! anchored to the card's top (over the folder chip too, when it shows), so none ever covers
//! what is being written.

use alpaa_ui::{floating_above, space};
use gpui::{
    AnyElement, Context, InteractiveElement, IntoElement, ParentElement, Pixels, Styled, Window,
    div,
};

use super::Composer;

/// `child` floating above where it is laid out, `lift` above it, its bottom left there; the
/// notice keeps out of it while it has room (`crate::clear`).
pub(super) fn float(child: impl IntoElement, lift: Pixels) -> AnyElement {
    div()
        .absolute()
        .top(lift)
        .left_0()
        .child(floating_above(
            div()
                .relative()
                .child(child)
                .child(crate::clear::keep_clear(true)),
        ))
        .into_any_element()
}

/// `child` floating as `float` does, a small gap apart from where it is laid out.
pub(super) fn above(child: impl IntoElement, lift: Pixels) -> AnyElement {
    float(div().pb(space::S2).child(child), lift)
}

impl Composer {
    /// What floats over the card now; `slash_list` is the `/` commands' list, read once by
    /// `render` (it names the composer's key context too).
    pub(super) fn card_floats(
        &mut self,
        slash_list: Option<AnyElement>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let lift = self.float_lift(window);
        // Allocated: the floats of this frame, handed to the card as its children; one at a
        // time in practice, so the vector stays tiny.
        let mut out = Vec::new();
        if self.picker_open {
            out.push(float(
                div()
                    .id("picker")
                    .pb(space::S2)
                    .on_mouse_down_out(cx.listener(|this, _, window, cx| {
                        // A click on its filter's context menu stays inside.
                        if !alpaa_ui::context_menu_open() {
                            this.close_model_menus(window, cx)
                        }
                    }))
                    .child(self.render_picker(window, cx)),
                lift,
            ));
        }
        // A connector head's menu: after the list, so drawn over it (never inside its float:
        // a deferred element can't hold another).
        out.extend(self.rotation_menu.as_ref().map(|m| m.render()));
        out.extend(
            self.render_panel(window, cx)
                .map(|panel| float(panel, lift)),
        );
        // From the plan's line, the menu opens above its chevron (`render_plan`).
        if !self.plan_menu_open() {
            out.extend(
                self.render_mode_menu(window, cx)
                    .map(|menu| float(menu, lift)),
            );
        }
        out.extend(
            self.render_subagents(window, cx)
                .map(|menu| float(menu, lift)),
        );
        out.extend(
            self.render_dictation_offer(cx)
                .map(|offer| above(offer, lift)),
        );
        out.extend(slash_list.map(|list| above(list, lift)));
        if let Some(menu) = self.render_stash(cx) {
            out.push(float(
                div()
                    .id("stash")
                    .pb(space::S2)
                    .on_mouse_down_out(cx.listener(|this, _, _, cx| this.close_stash(cx)))
                    .child(menu),
                lift,
            ));
        }
        if let Some(menu) = self.render_recall(window, cx) {
            out.push(float(
                div()
                    .id("recall")
                    .pb(space::S2)
                    .on_mouse_down_out(cx.listener(|this, _, window, cx| {
                        // A click on its filter's context menu stays inside.
                        if !alpaa_ui::context_menu_open() {
                            this.close_recall(window, cx)
                        }
                    }))
                    .child(menu),
                lift,
            ));
        }
        if let Some(menu) = self.render_goto(window, cx) {
            out.push(float(
                div()
                    .id("goto")
                    .pb(space::S2)
                    .on_mouse_down_out(cx.listener(|this, _, window, cx| {
                        // A click on its filter's context menu stays inside.
                        if !alpaa_ui::context_menu_open() {
                            this.close_goto(window, cx)
                        }
                    }))
                    .child(menu),
                lift,
            ));
        }
        self.adds_floats(&mut out, window, cx);
        out
    }
}
