//! A conversation dragged from the list to the panes (`panes`): at a side of their area where
//! another pane fits, it opens beside; on a pane, it takes its place. The places show only while
//! one is dragged, and say what a drop does once it is over them. And a split, dragged.

use alpaa_engine::panes::Edge;
use alpaa_ui::{ActiveTheme, OneLine, StyledExt, TextSize, radius, size, space};
use gpui::{
    AnyElement, Context, InteractiveElement, IntoElement, ParentElement, Render, SharedString,
    Styled, WeakEntity, Window, div, prelude::FluentBuilder, relative,
};

use super::Workspace;
use crate::strings as s;

/// A conversation dragged from the list: dropped at a side of the panes' area it opens beside,
/// dropped on a pane it takes its place. Drawn under the pointer as a small chip of its title.
#[derive(Clone)]
pub(crate) struct DraggedConversation {
    pub id: String,
    pub title: SharedString,
}

impl Render for DraggedConversation {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        div()
            .w(size::MENU_WIDTH)
            .h(size::CONTROL_SM)
            .px(space::S3)
            .flex()
            .items_center()
            .rounded(radius::MD)
            .bg(theme.bg_raised)
            .shadow(theme.floating_shadow())
            .text_scale(TextSize::Sm)
            .text_color(theme.text)
            .child(OneLine::new(self.title.clone()))
    }
}

/// A split dragged: the columns' (`columns`) or the rows'. Nothing is drawn under the pointer.
#[derive(Clone, Copy)]
pub(super) struct DraggedSplit {
    pub(super) columns: bool,
}

impl Render for DraggedSplit {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        gpui::Empty
    }
}

impl Workspace {
    /// Whether a conversation from the list is being dragged now: the drop places show.
    pub(super) fn conv_dragged(&self) -> bool {
        self.conv_drag
            .as_ref()
            .is_some_and(|d| d.upgrade().is_some())
    }

    /// A conversation from the list starts being dragged: the drop places show while its chip
    /// lives (the drag's own view, dropped with it).
    pub(super) fn drag_started(
        &mut self,
        chip: WeakEntity<DraggedConversation>,
        cx: &mut Context<Self>,
    ) {
        self.conv_drag = Some(chip);
        cx.notify();
    }

    /// The sides of the panes' area where another pane fits, while a conversation is dragged:
    /// dropped there, it opens beside, on that side. One pane: left and right; two: top and
    /// bottom; three: left and right of the one alone on its row; four: none (a drop on a pane
    /// takes its place).
    pub(super) fn drop_sides(
        &self,
        n: usize,
        wide_top: bool,
        y: f32,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        // The row a side runs along: its top and its height, in shares of the area.
        let (top, tall) = match n {
            3 if wide_top => (0., y),
            3 => (y, 1. - y),
            _ => (0., 1.),
        };
        let edges: &[Edge] = match n {
            1 | 3 => &[Edge::Left, Edge::Right],
            2 => &[Edge::Top, Edge::Bottom],
            _ => &[],
        };
        // Allocated: two bands at most, while a conversation is dragged.
        edges
            .iter()
            .map(|&edge| {
                let id = match edge {
                    Edge::Top => "drop-top",
                    Edge::Bottom => "drop-bottom",
                    Edge::Left => "drop-left",
                    Edge::Right => "drop-right",
                };
                let band = div().id(id).absolute().map(|d| match edge {
                    Edge::Top => d.top_0().left_0().w_full().h(relative(0.25)),
                    Edge::Bottom => d.bottom_0().left_0().w_full().h(relative(0.25)),
                    Edge::Left => d
                        .top(relative(top))
                        .h(relative(tall))
                        .left_0()
                        .w(relative(0.25)),
                    Edge::Right => d
                        .top(relative(top))
                        .h(relative(tall))
                        .right_0()
                        .w(relative(0.25)),
                });
                self.drop_place(band, s::drop_beside(), cx)
                    .on_drop(
                        cx.listener(move |this, d: &DraggedConversation, window, cx| {
                            this.conv_drag = None;
                            this.open_beside(&d.id, Some(edge), window, cx)
                        }),
                    )
                    .into_any_element()
            })
            .collect()
    }

    /// The middle of pane `key`, while a conversation is dragged: dropped there, it takes the
    /// pane's place.
    pub(super) fn drop_here(&self, key: u64, cx: &mut Context<Self>) -> impl IntoElement {
        let band = div()
            .id(("drop-pane", key))
            .absolute()
            .top(relative(0.25))
            .bottom(relative(0.25))
            .left(relative(0.25))
            .right(relative(0.25));
        self.drop_place(band, s::drop_here(), cx)
            .on_drop(
                cx.listener(move |this, d: &DraggedConversation, window, cx| {
                    this.conv_drag = None;
                    if let Some(k) = this.model.read(cx).panes.index_of(key) {
                        this.put_in_pane(k, &d.id, window, cx)
                    }
                }),
            )
    }

    /// A place a dragged conversation lands: nothing at rest, a raised surface and its words while
    /// the conversation is over it.
    pub(super) fn drop_place(
        &self,
        band: gpui::Stateful<gpui::Div>,
        words: &'static str,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let theme = cx.theme();
        // Set in from the edges it lies along, as a floating surface is.
        band.m(space::S2)
            .flex()
            .items_center()
            .justify_center()
            .rounded(radius::LG)
            .bg(theme.bg_raised)
            .shadow(theme.floating_shadow())
            .text_scale(TextSize::Sm)
            .text_color(theme.text)
            // Unseen until the conversation is over it; it takes the drop all the same.
            .opacity(0.)
            .drag_over::<DraggedConversation>(|s, _, _, _| s.opacity(1.))
            .child(words)
    }
}
