//! The marker where the middle button went down: a small round surface that floats over
//! everything, a chevron for each way the area can still go (the way it goes in the text's own
//! color), a dot at the origin. Nothing in it moves: a way the area cannot go keeps its place,
//! empty.
//!
//! Painted by hand rather than built of elements, so that drawing it at every frame while
//! autoscroll runs allocates nothing: its shadow comes as an array, its icons as static paths,
//! and its paint reads what it shows from the running autoscroll instead of capturing it.

use gpui::{
    AnyElement, App, Bounds, Corners, IntoElement, ParentElement, Pixels, Point, SharedString,
    Styled, TransformationMatrix, Window, anchored, canvas, deferred, fill, point,
};

use super::Room;
use super::motion::Heading;
use crate::IconName;
use crate::theme::{ActiveTheme, size};

/// Over popovers and menus (drawn at 1).
const OVER_FLOATING: usize = 2;

/// The marker at `origin` (window coordinates), for the autoscroll that runs in the window.
pub(super) fn marker(origin: Point<Pixels>) -> AnyElement {
    let half = size::CONTROL_MD / 2.;
    deferred(
        anchored()
            .position(point(origin.x - half, origin.y - half))
            .snap_to_window()
            .child(
                canvas(|_, window, cx| super::drive::look(window, cx), paint)
                    .size(size::CONTROL_MD),
            ),
    )
    .with_priority(OVER_FLOATING)
    .into_any_element()
}

fn paint(bounds: Bounds<Pixels>, look: Option<(Room, Heading)>, window: &mut Window, cx: &mut App) {
    let Some((room, heading)) = look else {
        return;
    };
    let theme = cx.theme();
    let round = Corners::all(bounds.size.width / 2.);
    window.paint_shadows(bounds, round, &theme.floating_shadows());
    window.paint_quad(fill(bounds, theme.bg_raised).corner_radii(round));
    // A column centred in the circle: a chevron, the dot, a chevron.
    let icon = size::ICON_XS;
    let dot = size::DOT_SM;
    let x = bounds.center().x;
    let top = bounds.top() + (bounds.size.height - (icon * 2. + dot)) / 2.;
    let dot_at = Bounds::new(point(x - dot / 2., top + icon), gpui::size(dot, dot));
    window.paint_quad(fill(dot_at, theme.text_muted).corner_radii(Corners::all(dot / 2.)));
    let chevrons = [
        (IconName::ChevronUp, room.up, heading == Heading::Up, top),
        (
            IconName::ChevronDown,
            room.down,
            heading == Heading::Down,
            top + icon + dot,
        ),
    ];
    for (name, shown, toward, y) in chevrons {
        if !shown {
            continue;
        }
        let at = Bounds::new(point(x - icon / 2., y), gpui::size(icon, icon));
        let color = if toward { theme.text } else { theme.text_muted };
        // The icon set is built in (crates/ui/assets, every icon checked by the sweep): a
        // failure to draw one would only leave its chevron out, as GPUI's own svg element does.
        window
            .paint_svg(
                at,
                SharedString::new_static(name.path()),
                TransformationMatrix::unit(),
                color,
                cx,
            )
            .ok();
    }
}
