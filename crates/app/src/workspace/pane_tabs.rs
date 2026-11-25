//! The panes as quiet tabs, when they lack room side by side (`panes`): each its title and the
//! state the list shows of its conversation, the active one marked, a click on another makes it
//! the active one; none is closed by the lack of room.

use alpaa_ui::autoscroll::MiddleClick;
use alpaa_ui::{
    ActiveTheme, IconButton, IconName, OneLine, StyledExt, TextSize, radius, size, space,
};
use gpui::{
    Context, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder,
};

use super::Workspace;
use crate::model::Model;
use crate::strings as s;

impl Workspace {
    /// The panes as quiet tabs (no room side by side): each its title and the state the list
    /// shows of its conversation (waiting on the user, at work, ended unseen), the active one
    /// marked; a click makes another the active one; its close button on hover and, for the
    /// active one, on the keyboard's focus.
    pub(super) fn render_tabs(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (text, muted, active_bg, hover_bg) = {
            let theme = cx.theme();
            (
                theme.text,
                theme.text_muted,
                theme.bg_active,
                theme.bg_hover,
            )
        };
        // The keyboard's focus in the pane shown: its close button shows, as on hover.
        let keyed = alpaa_ui::focus_visible(cx)
            && self
                .panes
                .iter()
                .find(|p| p.key == self.composer_key)
                .is_some_and(|p| p.has_focus(window, cx));
        let mut row = div()
            .flex_none()
            .h(size::CONTROL_MD)
            .px(space::S4)
            .flex()
            .items_center()
            .gap(space::S1);
        for (k, p) in self.panes.iter().enumerate() {
            let key = p.key;
            // The tab's title, place and its conversation's state, read for this frame.
            let (title, on, waits, busy, unseen) = {
                let model = self.model.read(cx);
                let conv = model.pane_conv(key);
                let thread = conv.and_then(|id| model.threads.get(id));
                (
                    pane_title(model, key),
                    k == model.panes.active(),
                    // What calls the user there, counted as on its row (`attention`): an
                    // approval or a question first, else a goal, else a failure to act on.
                    conv.and_then(|id| model.meta(id)).and_then(|m| {
                        let n = super::attention::of_conversation(model, m);
                        let said = if thread.is_some_and(|t| t.asks.waits())
                            || alpaa_engine::questions::waits_for_user(m)
                        {
                            s::mark_waiting()
                        } else if alpaa_engine::goal::waits_for_user(m.goal.as_ref()) {
                            alpaa_engine::goal::said::goal_waits_you()
                        } else {
                            s::mark_failure()
                        };
                        (n > 0).then_some(super::side_marks::Waits::Calls(n, said))
                    }),
                    thread.is_some_and(|t| t.at_work()),
                    conv.and_then(|id| model.seen.worst(std::iter::once(id)))
                        .map(|(_, how)| how),
                )
            };
            let mark = self.row_mark(&p.tab_group, waits, busy, unseen, cx);
            row = row.child(
                div()
                    .id(("pane-tab", key))
                    // Shared: the tab's name, made once.
                    .group(p.tab_group.clone())
                    .flex_1()
                    .min_w_0()
                    .max_w(size::MENU_WIDTH)
                    .h(size::CONTROL_SM)
                    .pl(space::S3)
                    .pr(space::S1)
                    .flex()
                    .items_center()
                    .gap(space::S1)
                    .rounded(radius::SM)
                    .cursor_pointer()
                    .text_scale(TextSize::Sm)
                    .text_color(if on { text } else { muted })
                    .when(on, |d| d.bg(active_bg))
                    .hover(|d| d.bg(hover_bg).text_color(text))
                    .child(div().flex_1().min_w_0().child(OneLine::new(title)))
                    .children(mark)
                    .child(
                        IconButton::new(("pane-tab-close", key), IconName::X, s::pane_close())
                            .size(alpaa_ui::ButtonSize::Sm)
                            .shortcut(crate::actions::CLOSE_PANE_KEYS)
                            .tab_stop(false)
                            // Shared: the tab's name, made once.
                            .reveal_on_hover(p.tab_group.clone())
                            .revealed(on && keyed)
                            .on_click(cx.listener(move |this, _, window, cx| {
                                cx.stop_propagation();
                                this.close_pane_key(key, window, cx)
                            })),
                    )
                    .on_click(cx.listener(move |this, _, window, cx| {
                        if let Some(k) = this.model.read(cx).panes.index_of(key) {
                            this.focus_pane(k, window, cx)
                        }
                    }))
                    // A middle click closes it, as a tab does.
                    .on_middle_click(
                        ("pane-tab", key),
                        cx.listener(move |this, _, window, cx| {
                            this.close_pane_key(key, window, cx)
                        }),
                    ),
            );
        }
        row
    }
}

/// The title a pane says: its conversation's, or the untitled one's.
pub(super) fn pane_title(model: &Model, key: u64) -> SharedString {
    let title = model
        .pane_conv(key)
        .and_then(|id| model.meta(id))
        .map(|m| m.title.as_str())
        .filter(|t| !t.is_empty())
        .unwrap_or(s::untitled());
    // Allocated: the line's own text, once a frame for a handful of panes.
    SharedString::from(title.to_string())
}
