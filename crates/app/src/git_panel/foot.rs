//! The blocks over the actions at the panel's foot (what is left to do, what turns left heavy,
//! the project's scripts, an unusual commit, how the last sync ended), in one column that scrolls when the panel lacks
//! height, rather than cut a block in the middle or squeeze one to nothing. The column holds to
//! its bottom, the side of the actions: a block that unfolds grows upward and its head stays
//! under the pointer, until the user scrolls the column up. The column gives way first when the
//! panel lacks height (the actions and three changed files stay): a block is cut only at an
//! edge of the column, and that edge fades out while there is more past it. A block's own list
//! that scrolls keeps the wheel until it reaches its end in the wheel's way: the column does not
//! move under the pointer as well.

use alpaa_ui::Autoscroll;
use alpaa_ui::scrollbar::Scrollbars;
use alpaa_ui::{ActiveTheme, size, space};
use gpui::{
    App, Bounds, Context, InteractiveElement, IntoElement, ParentElement, ScrollHandle,
    ScrollWheelEvent, StatefulInteractiveElement, Styled, Window, canvas, div, fill, point, px,
};

use super::GitPanel;

/// The foot's scrolls: its column's, and each block's own list's.
#[derive(Default)]
pub(super) struct Scrolls {
    pub(super) foot: ScrollHandle,
    pub(super) unfinished: ScrollHandle,
    pub(super) heavy: ScrollHandle,
}

/// A block of the foot the keyboard reaches as one tab stop.
// Copy: a tag.
#[derive(Clone, Copy)]
pub(super) enum FootBlock {
    Unfinished,
    Heavy,
    /// How the last sync ended (its buttons): the column's last block.
    Synced,
}

impl GitPanel {
    /// The foot's blocks in their column; nothing while none shows.
    pub(super) fn render_foot(
        &self,
        window: &Window,
        cx: &Context<Self>,
    ) -> Option<gpui::AnyElement> {
        // Allocated: the blocks shown, five at most, once per frame.
        let blocks: Vec<gpui::AnyElement> = [
            self.render_unfinished(window, cx),
            self.render_heavy(window, cx),
            self.render_scripts(cx),
            self.render_unusual(cx),
            self.render_synced(cx),
        ]
        .into_iter()
        .flatten()
        .collect();
        if blocks.is_empty() {
            return None;
        }
        let foot = &self.scrolls.foot;
        // Held to its bottom while it was there at the last frame (or fits whole): what grows,
        // grows upward. A request the next layout takes, not a change of what is drawn.
        if foot.offset().y <= px(0.5) - foot.max_offset().height {
            foot.scroll_to_bottom();
        }
        let bg = cx.theme().bg_sidebar;
        // Shared: the fades read the column's scroll once it is laid out (a reference to its
        // state).
        let handle = foot.clone();
        // A fade over an edge of the column with more past it: from the panel's own ground at
        // that edge to nothing, painted once the column is laid out this frame (where it was
        // held to its bottom, or first grew past its room, the frame before knew nothing of it).
        let fades = canvas(
            |_, _, _| {},
            move |bounds, (), window, _| {
                let (y, most) = (handle.offset().y, handle.max_offset().height);
                // Never more than a quarter of the column: a low column keeps most of its room.
                let high = space::S6.min(bounds.size.height / 4.);
                let band = |top: gpui::Pixels| {
                    Bounds::new(
                        point(bounds.left(), top),
                        gpui::size(bounds.size.width, high),
                    )
                };
                // `angle` as CSS turns it: 180 fades downward from the top edge.
                let fade = |angle: f32| {
                    gpui::linear_gradient(
                        angle,
                        gpui::linear_color_stop(bg, 0.),
                        gpui::linear_color_stop(bg.opacity(0.), 1.),
                    )
                };
                if y < px(-0.5) {
                    window.paint_quad(fill(band(bounds.top()), fade(180.)));
                }
                if y > px(0.5) - most {
                    window.paint_quad(fill(band(bounds.bottom() - high), fade(0.)));
                }
            },
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full();
        Some(
            div()
                .relative()
                .flex()
                .flex_col()
                .min_h_0()
                .overflow_hidden()
                .child(
                    div()
                        .id("git-foot")
                        .track_scroll(foot)
                        .autoscroll(foot)
                        .scrollbar("git-foot-bar", foot)
                        .min_h_0()
                        .overflow_y_scroll()
                        .flex()
                        .flex_col()
                        .gap(space::S2)
                        // Each block at its own height: the column scrolls, no block shrinks.
                        .children(blocks.into_iter().map(|b| div().flex_none().child(b))),
                )
                // More above, or below: that edge of the column fades out.
                .child(fades)
                .into_any_element(),
        )
    }

    /// Row `k` of a block's own list (`list`), the cursor on it, in sight: the list scrolls so
    /// the row is in it (its top or bottom at the list's edge), and the column so the row is in
    /// it, clear of its fades. Both from the last layout's bounds, set before the next one (a
    /// list never laid out yet scrolls to the row by itself).
    pub(super) fn reveal_row(&self, list: &ScrollHandle, k: usize) {
        let (Some(row), view) = (list.bounds_for_item(k), list.bounds()) else {
            list.scroll_to_item(k);
            return;
        };
        let off = list.offset().y;
        let (top, bottom) = (row.top() + off, row.bottom() + off);
        let moved = match () {
            _ if top < view.top() => view.top() - top,
            _ if bottom > view.bottom() => view.bottom() - bottom,
            _ => px(0.),
        };
        if moved != px(0.) {
            // Clamped by the next layout, as the column below.
            list.set_offset(point(px(0.), off + moved));
        }
        let (top, bottom) = (top + moved, bottom + moved);
        let foot = &self.scrolls.foot;
        let shown = foot.bounds();
        let (first, last) = (shown.top() + space::S6, shown.bottom() - space::S6);
        let by = match () {
            _ if top < first => first - top,
            _ if bottom > last => last - bottom,
            _ => return,
        };
        // Clamped by the next layout when the column cannot go that far.
        foot.set_offset(point(px(0.), foot.offset().y + by));
    }

    /// The keyboard reached a block the column's scroll hides: its bottom, where its head is,
    /// comes into sight.
    pub(super) fn reveal_foot(&self, block: FootBlock, cx: &Context<Self>) {
        let m = self.model.read(cx);
        let unfinished = m.folder().is_some_and(|f| m.unfinished_in(&f).is_some());
        let foot = &self.scrolls.foot;
        let k = match block {
            FootBlock::Unfinished => 0,
            FootBlock::Heavy => usize::from(unfinished),
            // The last block, at the column's bottom.
            FootBlock::Synced => {
                foot.scroll_to_bottom();
                return;
            }
        };
        let Some(b) = foot.bounds_for_item(k) else {
            return;
        };
        let view = foot.bounds();
        // Its head clear of the fade at the column's bottom.
        let last = view.bottom() - space::S6;
        let bottom = b.bottom() + foot.offset().y;
        // Its head (`size::CONTROL_SM`) clear of the fade at the column's top too.
        if bottom > last || bottom < view.top() + space::S6 + size::CONTROL_SM {
            // Clamped by the next layout when the column cannot go that far.
            foot.set_offset(point(px(0.), last - b.bottom()));
        }
    }
}

/// The wheel over a block's own list (`handle`): while the list overflows, it moves alone, until
/// it is at its end in the wheel's way (the list moved first: it read this wheel already); then
/// the column goes on.
pub(super) fn own_wheel(
    handle: &ScrollHandle,
) -> impl Fn(&ScrollWheelEvent, &mut Window, &mut App) + 'static {
    // Shared: the handle reads the list's last layout (a reference to its state).
    let handle = handle.clone();
    move |e, window, cx| {
        let most = handle.max_offset().height;
        if most <= px(0.) {
            return;
        }
        let (y, dy) = (
            handle.offset().y,
            e.delta.pixel_delta(window.line_height()).y,
        );
        let at_end = (dy > px(0.) && y >= px(-0.5)) || (dy < px(0.) && y <= px(0.5) - most);
        if !at_end {
            cx.stop_propagation();
        }
    }
}
