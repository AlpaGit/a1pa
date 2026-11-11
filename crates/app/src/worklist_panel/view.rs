//! What the panel shows: the list's switcher and its close button; the list's title, the line
//! that says where it stands, its one main action and its other actions' menu; its items; the
//! field that adds one. Without a list in the project: one sentence and its action.

use alpaa_engine::worklists::said;
use alpaa_ui::focus::{focus_ring, note_pointer};
use alpaa_ui::{
    ActiveTheme, Button, ButtonVariant, IconButton, IconName, IconSize, OneLine, ScrollArea,
    StyledExt, TextSize, Tooltip, floating, focus_visible, radius, size, space,
};
use gpui::{
    Context, Div, FocusHandle, InteractiveElement, IntoElement, MouseButton, ParentElement, Render,
    Stateful, StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder, svg,
};

use super::{Field, MenuKind, TOGGLE_KEYS, WorklistEvent, WorklistPanel};

impl WorklistPanel {
    /// A menu's trigger, a tab stop like a button; its tooltip shows while the menu is closed.
    fn trigger(
        &self,
        kind: MenuKind,
        id: &'static str,
        focus: &FocusHandle,
        tooltip: &'static str,
        window: &Window,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let theme = cx.theme();
        let open = self.menu_of(kind).is_some();
        let ring = focus_visible(cx) && focus.is_focused(window);
        div()
            .id(id)
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .gap(space::S1)
            .h(size::CONTROL_SM)
            .min_w(size::CONTROL_SM)
            .rounded(radius::SM)
            .text_color(theme.text_muted)
            .when(open, |d| d.bg(theme.bg_active).text_color(theme.text))
            .track_focus(focus)
            .cursor_pointer()
            .hover(|d| d.bg(theme.bg_hover).text_color(theme.text))
            .on_mouse_down(MouseButton::Left, |_, window, cx| {
                note_pointer(window, cx);
                window.prevent_default();
            })
            .on_click(cx.listener(move |this, _, window, cx| this.toggle_menu(kind, window, cx)))
            .when(!open, |d| d.tooltip(Tooltip::text(tooltip)))
            .when(ring, |d| d.child(focus_ring(radius::SM, cx)))
    }

    /// A menu under its trigger, while open.
    fn under(&self, kind: MenuKind, trigger: Stateful<Div>, right: bool) -> Div {
        div()
            .relative()
            .min_w_0()
            .flex()
            .child(trigger)
            .when_some(self.menu_of(kind), |d, menu| {
                d.child(
                    div()
                        .absolute()
                        .top_full()
                        .when(right, |d| d.right_0())
                        .when(!right, |d| d.left_0())
                        .child(floating(div().pt(space::S1).child(menu))),
                )
            })
    }

    fn render_head(&self, window: &Window, cx: &Context<Self>) -> Div {
        let theme = cx.theme();
        let title = self
            .list(cx)
            .map_or_else(|| said::title().to_string(), |l| l.title.clone());
        let switcher = self
            .trigger(
                MenuKind::Lists,
                "worklist-lists",
                &self.lists_trigger,
                said::title(),
                window,
                cx,
            )
            .flex_initial()
            .min_w_0()
            .px(space::S2)
            .text_scale(TextSize::Sm)
            .child(OneLine::new(title))
            .child(
                svg()
                    .path(IconName::ChevronDown.path())
                    .size(IconSize::Sm.pixels())
                    .flex_none()
                    .text_color(theme.text_faint),
            );
        div()
            .h(size::CONTROL_MD)
            .flex()
            .items_center()
            .gap(space::S1)
            .child(div().flex_1().min_w_0().flex().child(self.under(
                MenuKind::Lists,
                switcher,
                false,
            )))
            .child(
                IconButton::new("worklist-close", IconName::X, crate::strings::close())
                    .shortcut(TOGGLE_KEYS)
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(WorklistEvent::Close))),
            )
    }

    /// The project has no list yet: what to do next, in one sentence and its actions.
    fn render_empty(&self, cx: &Context<Self>) -> Div {
        let theme = cx.theme();
        div()
            .flex()
            .flex_col()
            .gap(space::S3)
            .child(
                div()
                    .text_scale(TextSize::Sm)
                    .text_color(theme.text_muted)
                    .child(said::empty()),
            )
            .child(
                div()
                    .flex()
                    .gap(space::S2)
                    .child(
                        Button::new("worklist-new", said::new_list())
                            .small()
                            .on_click(cx.listener(|this, _, window, cx| this.new_list(window, cx))),
                    )
                    .child(
                        Button::new("worklist-import", said::import())
                            .variant(ButtonVariant::Ghost)
                            .small()
                            .on_click(cx.listener(|this, _, _, cx| this.import(cx))),
                    ),
            )
    }

    /// Where the list stands, its main action, its other actions.
    fn render_summary(&self, window: &Window, cx: &Context<Self>) -> Option<Div> {
        let theme = cx.theme();
        let list = self.list(cx)?;
        let summary = said::summary(list);
        let state = match (list.running, list.coordinator.is_some()) {
            (true, _) => said::running(),
            (false, true) => said::paused(),
            (false, false) => "",
        };
        // Resumed once a1pa led it, or once some item went to a chat.
        let led = list.coordinator.is_some() || list.items.iter().any(|i| i.holder.is_some());
        let label = match (list.running, led) {
            (true, _) => said::pause(),
            (false, true) => said::resume(),
            (false, false) => said::run(),
        };
        // How many at once, after whether a1pa leads the work.
        let parallel = said::parallel().replace("{n}", &list.parallel.to_string());
        let line = match state {
            "" => parallel,
            state => format!("{state}, {parallel}"),
        };
        let has_items = list.items.iter().any(|i| !i.state.finished());
        let more = self
            .trigger(
                MenuKind::More,
                "worklist-more",
                &self.more_trigger,
                said::more(),
                window,
                cx,
            )
            .child(
                svg()
                    .path(IconName::MoreHorizontal.path())
                    .size(IconSize::Sm.pixels())
                    .text_color(theme.text_muted),
            );
        let field = self.field.as_ref().map(|(which, f)| (*which, f.clone()));
        Some(
            div()
                .flex()
                .flex_col()
                .gap(space::S2)
                .when_some(
                    field.clone().filter(|(w, _)| *w == Field::Title),
                    |d, (_, f)| d.child(f),
                )
                // The last handoff, the latest only: what the next chat reads first.
                .children(list.handoff.as_ref().map(|h| {
                    div()
                        .w_full()
                        .text_scale(TextSize::Xs)
                        .text_color(theme.text_faint)
                        .child(OneLine::new(
                            said::handoff_line().replace("{text}", h.text.trim()),
                        ))
                }))
                // The items by state, whole: it wraps rather than cut.
                .child(
                    div()
                        .w_full()
                        .text_scale(TextSize::Sm)
                        .text_color(theme.text_muted)
                        .child(if summary.is_empty() {
                            said::no_items().to_string()
                        } else {
                            summary
                        }),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(space::S2)
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_scale(TextSize::Xs)
                                .text_color(theme.text_faint)
                                .child(OneLine::new(line)),
                        )
                        .child(
                            Button::new("worklist-run", label)
                                .icon(if list.running {
                                    IconName::Pause
                                } else {
                                    IconName::Play
                                })
                                .small()
                                .variant(if list.running {
                                    ButtonVariant::Secondary
                                } else {
                                    ButtonVariant::Primary
                                })
                                .disabled(!has_items && !list.running)
                                .on_click(cx.listener(|this, _, _, cx| this.run(cx))),
                        )
                        .child(self.under(MenuKind::More, more, true)),
                )
                .when_some(field.filter(|(w, _)| *w == Field::Rules), |d, (_, f)| {
                    d.child(f)
                }),
        )
    }

    fn render_items(&self, window: &Window, cx: &Context<Self>) -> Option<gpui::AnyElement> {
        let list = self.list(cx)?;
        if list.items.is_empty() {
            return None;
        }
        // Allocated: the rows, once per frame (a list holds a few dozen items).
        let rows: Vec<gpui::AnyElement> = list
            .items
            .iter()
            .map(|i| self.item_row(list, i, window, cx))
            .collect();
        let inner = div()
            .flex()
            .flex_col()
            .gap(space::S1)
            .children(rows)
            .into_any_element();
        Some(
            ScrollArea::new("worklist-items")
                .child(self.items_keys(inner, cx))
                .into_any_element(),
        )
    }
}

impl Render for WorklistPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let cx: &Context<Self> = cx;
        let theme = cx.theme();
        let has_list = self.list(cx).is_some();
        div()
            .id("worklist-panel")
            // In a narrow window the panel lies over the conversation: a click or a scroll on it
            // must not reach the composer or the thread underneath.
            .occlude()
            .w(size::SIDE_PANEL)
            .h_full()
            .flex_none()
            .flex()
            .flex_col()
            .gap(space::S3)
            .px(space::S4)
            .pb(space::S4)
            .bg(theme.bg_sidebar)
            .child(self.render_head(window, cx))
            .when(!has_list, |d| d.child(self.render_empty(cx)))
            .children(self.render_summary(window, cx))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .children(self.render_items(window, cx)),
            )
            // Always there: with no list yet, the first item makes one.
            .child(
                div()
                    .rounded(radius::MD)
                    .bg(theme.bg_surface)
                    .px(space::S2)
                    .py(space::S2)
                    .child(self.add.clone()),
            )
            // At the pointer; opened from the keyboard, under the cursor's row.
            .children(
                self.item_menu
                    .as_ref()
                    .filter(|m| m.at_pointer())
                    .map(|m| m.render()),
            )
    }
}
