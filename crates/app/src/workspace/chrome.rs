//! The window's own buttons and the places that move it, per platform (AGENTS.md §10).
//!
//! - Windows: a1pa draws the buttons; the system acts on them, and on the places that move the
//!   window, through GPUI's window control areas.
//! - macOS: the system draws its traffic lights.
//! - Linux: GPUI's X11 and Wayland backends ignore window control areas. On X11 the window
//!   manager decorates the window: a1pa draws no buttons. On Wayland a1pa decorates it itself
//!   (`decorations_asked`): GNOME draws no decorations for anyone, and GPUI 0.2.2 then reports
//!   the server-side ones it asked for, which nobody draws. A window that decorates itself has
//!   a1pa's buttons, round as the desktop's, which act on a click; an empty place of its title
//!   bar moves it once pressed and moved a few pixels, maximizes it on a double click and opens
//!   the desktop's window menu on a right click; a thin frame around it holds its shadow and the
//!   edges that resize it (`frame`).

use alpaa_ui::{ActiveTheme, IconName, IconSize, Tooltip};
use gpui::{
    AnyElement, App, Context, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled, Window, WindowControlArea, WindowDecorations, div,
    prelude::FluentBuilder, svg,
};

use crate::strings as s;

/// The decorations the window asks for when it is built (`WindowOptions::window_decorations`).
pub(crate) fn decorations_asked() -> Option<WindowDecorations> {
    platform::decorations_asked()
}

/// A window's root in its frame: where the window decorates itself, a margin around it, outside
/// what it shows, holds its shadow and the edges that resize it; elsewhere the root as it is.
pub(crate) fn frame(window: &mut Window, cx: &App, root: AnyElement) -> AnyElement {
    platform::frame(window, cx, root)
}

/// The title bar's empty places, which move the window when dragged.
///
/// A press there must reach the system untouched: GPUI hands a press on a window control area
/// to the system only when no element kept it, and a focusable element under the pointer keeps
/// every press (it takes the focus and prevents the default), which the window's root is. So the
/// place hides what lies under it from the pointer (`occlude`); the controls drawn on it stay
/// above it and keep their own presses.
pub(crate) trait MovesWindow: InteractiveElement + Sized {
    fn moves_window(self) -> Self {
        platform::moves(self.window_control_area(WindowControlArea::Drag).occlude())
    }
}

impl<E: InteractiveElement> MovesWindow for E {}

/// Which of the window's buttons a1pa draws.
struct Drawn {
    minimize: bool,
    maximize: bool,
    close: bool,
}

/// Whether a1pa draws any of the window's buttons. Where it draws none, nothing follows the
/// title bar's last control, which then keeps a margin on the right as on the left.
pub(crate) fn buttons_drawn(window: &Window) -> bool {
    let drawn = platform::drawn(window);
    drawn.minimize || drawn.maximize || drawn.close
}

/// The window's buttons, where a1pa draws them (none: nothing, not even their row's margin). Any
/// window's title bar has them (the workspace's, the one shown while a run waits).
pub(crate) fn window_buttons<T: 'static>(
    window: &Window,
    cx: &mut Context<T>,
) -> Option<impl IntoElement + use<T>> {
    let drawn = platform::drawn(window);
    if !(drawn.minimize || drawn.maximize || drawn.close) {
        return None;
    }
    let theme = cx.theme();
    let (muted, text, hover) = (theme.text_muted, theme.text, theme.bg_hover);
    let (close, close_text) = (theme.close_hover, theme.close_hover_text);
    let button = move |id: &'static str,
                       area: WindowControlArea,
                       icon: IconName,
                       label: &'static str,
                       danger: bool| {
        // The desktop's own manner: a red close on Windows, a plain one on Linux.
        let (bg, fg) = if danger && platform::RED_CLOSE {
            (close, close_text)
        } else {
            (hover, text)
        };
        let button = platform::shape(div().id(id).group(id))
            .flex()
            .items_center()
            .justify_center()
            .window_control_area(area)
            // Its press goes to the system untouched, as the empty places' (`MovesWindow`).
            .occlude()
            .tooltip(Tooltip::text(label))
            .hover(move |d| d.bg(bg))
            // From the icon set, as every other icon (AGENTS.md §4), sized to the title.
            .child(
                svg()
                    .path(icon.path())
                    .size(IconSize::Sm.pixels())
                    .flex_none()
                    .text_color(muted)
                    .group_hover(id, move |d| d.text_color(fg)),
            );
        platform::on_press(button, area)
    };
    let row = platform::row(div().h_full().flex().items_center())
        .when(drawn.minimize, |d| {
            d.child(button(
                "win-min",
                WindowControlArea::Min,
                IconName::Minus,
                s::minimize(),
                false,
            ))
        })
        .when(drawn.maximize, |d| {
            d.child(button(
                "win-max",
                WindowControlArea::Max,
                IconName::Square,
                s::maximize(),
                false,
            ))
        })
        .when(drawn.close, |d| {
            d.child(button(
                "win-close",
                WindowControlArea::Close,
                IconName::X,
                s::close_window(),
                true,
            ))
        });
    Some(row)
}

#[cfg(windows)]
mod platform {
    use alpaa_ui::size;
    use gpui::{
        AnyElement, App, Div, Stateful, Styled, Window, WindowControlArea, WindowDecorations,
    };

    use super::Drawn;

    /// GPUI's own: the title bar is a1pa's, the frame and its edges the system's.
    pub(super) fn decorations_asked() -> Option<WindowDecorations> {
        None
    }

    /// The system draws the frame and resizes the window by it.
    pub(super) fn frame(_: &mut Window, _: &App, root: AnyElement) -> AnyElement {
        root
    }

    pub(super) const RED_CLOSE: bool = true;

    /// The system's caption buttons: as wide as its own, the title bar's height.
    pub(super) fn shape(button: Stateful<Div>) -> Stateful<Div> {
        button.w(size::WINDOW_BUTTON).h_full()
    }

    /// Side by side against the window's corner.
    pub(super) fn row(row: Div) -> Div {
        row
    }

    /// All three, but over the whole screen (F11), where the system presses no caption button
    /// and the screen has no window to move: none, F11 and the palette bring the window back.
    pub(super) fn drawn(window: &Window) -> Drawn {
        let framed = !window.is_fullscreen();
        Drawn {
            minimize: framed,
            maximize: framed,
            close: framed,
        }
    }

    /// The system moves the window through its control area.
    pub(super) fn moves<E>(element: E) -> E {
        element
    }

    /// The system presses the button through its control area.
    pub(super) fn on_press(button: Stateful<Div>, _: WindowControlArea) -> Stateful<Div> {
        button
    }
}

#[cfg(target_os = "macos")]
mod platform {
    use gpui::{AnyElement, App, Div, Stateful, Window, WindowControlArea, WindowDecorations};

    use super::Drawn;

    /// GPUI's own: the system draws the frame and its traffic lights.
    pub(super) fn decorations_asked() -> Option<WindowDecorations> {
        None
    }

    /// The system draws the frame and resizes the window by it.
    pub(super) fn frame(_: &mut Window, _: &App, root: AnyElement) -> AnyElement {
        root
    }

    /// Never drawn here (`drawn`).
    pub(super) const RED_CLOSE: bool = false;

    /// Never drawn here (`drawn`).
    pub(super) fn shape(button: Stateful<Div>) -> Stateful<Div> {
        button
    }

    /// Never drawn here (`drawn`).
    pub(super) fn row(row: Div) -> Div {
        row
    }

    /// The system draws its traffic lights.
    pub(super) fn drawn(_: &Window) -> Drawn {
        Drawn {
            minimize: false,
            maximize: false,
            close: false,
        }
    }

    /// The system moves the window by its title bar.
    pub(super) fn moves<E>(element: E) -> E {
        element
    }

    /// Never drawn here (`drawn`).
    pub(super) fn on_press(button: Stateful<Div>, _: WindowControlArea) -> Stateful<Div> {
        button
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
mod platform {
    use std::cell::Cell;

    use alpaa_ui::{ActiveTheme, radius, size, space};
    use gpui::{
        AnyElement, App, BoxShadow, CursorStyle, Decorations, Div, InteractiveElement, IntoElement,
        MouseButton, ParentElement, Pixels, Point, ResizeEdge, Stateful,
        StatefulInteractiveElement, Styled, Tiling, Window, WindowControlArea, WindowDecorations,
        div, point, prelude::FluentBuilder,
    };

    use super::Drawn;

    thread_local! {
        /// Where the left button went down on a place that moves the window, while it is held
        /// and the pointer has not gone past `MOVE_AFTER`. One pointer, on the UI thread; kept
        /// here rather than in the element, whose listeners are rebuilt each frame.
        static PRESSED: Cell<Option<Point<Pixels>>> = const { Cell::new(None) };
    }

    /// How far a press goes before it moves the window: a click's jitter stays a click.
    const MOVE_AFTER: Pixels = space::S1;

    /// The frame around a window that decorates itself, on each side not against a screen's
    /// side or another window: its shadow, and the edges that resize it.
    const INSET: Pixels = space::S3;

    /// On Wayland the window draws its own title bar: a compositor without server-side
    /// decorations (GNOME) would draw none. On X11 the window manager decorates it.
    pub(super) fn decorations_asked() -> Option<WindowDecorations> {
        (gpui::guess_compositor() == "Wayland").then_some(WindowDecorations::Client)
    }

    /// Each edge and corner: the side it resizes and the pointer it shows.
    const EDGES: [(ResizeEdge, CursorStyle); 8] = [
        (ResizeEdge::Top, CursorStyle::ResizeUpDown),
        (ResizeEdge::Bottom, CursorStyle::ResizeUpDown),
        (ResizeEdge::Left, CursorStyle::ResizeLeftRight),
        (ResizeEdge::Right, CursorStyle::ResizeLeftRight),
        (ResizeEdge::TopLeft, CursorStyle::ResizeUpLeftDownRight),
        (ResizeEdge::BottomRight, CursorStyle::ResizeUpLeftDownRight),
        (ResizeEdge::TopRight, CursorStyle::ResizeUpRightDownLeft),
        (ResizeEdge::BottomLeft, CursorStyle::ResizeUpRightDownLeft),
    ];

    /// Where the window decorates itself: the root inside a margin on its free sides (GPUI keeps
    /// the window's place inside it, `set_client_inset`), with a soft shadow, and the edges that
    /// resize the window in that margin, outside what the window shows. A side against a
    /// screen's side or another window (tiled, maximized) has neither.
    pub(super) fn frame(window: &mut Window, cx: &App, root: AnyElement) -> AnyElement {
        let Decorations::Client { tiling } = window.window_decorations() else {
            return root;
        };
        window.set_client_inset(INSET);
        let side = |held: bool| if held { Pixels::ZERO } else { INSET };
        let free = !(tiling.top && tiling.bottom && tiling.left && tiling.right);
        // One shadow, rebuilt each frame as every element is; within the margin (a blur under
        // its width), so none of it is cut by the window's edge.
        let shadow = BoxShadow {
            color: cx.theme().shadow,
            offset: point(Pixels::ZERO, Pixels::ZERO),
            blur_radius: space::S2,
            spread_radius: Pixels::ZERO,
        };
        div()
            .size_full()
            .relative()
            .pt(side(tiling.top))
            .pb(side(tiling.bottom))
            .pl(side(tiling.left))
            .pr(side(tiling.right))
            .child(
                div()
                    .size_full()
                    // The shadow's one-element list, built for this frame.
                    .when(free, |d| d.shadow(vec![shadow]))
                    .child(root),
            )
            .children(
                EDGES
                    .into_iter()
                    .filter(|&(edge, _)| !held(edge, tiling))
                    .flat_map(|(edge, cursor)| edge_places(edge, cursor)),
            )
            .into_any_element()
    }

    fn held(edge: ResizeEdge, t: Tiling) -> bool {
        match edge {
            ResizeEdge::Top => t.top,
            ResizeEdge::Bottom => t.bottom,
            ResizeEdge::Left => t.left,
            ResizeEdge::Right => t.right,
            ResizeEdge::TopLeft => t.top || t.left,
            ResizeEdge::TopRight => t.top || t.right,
            ResizeEdge::BottomLeft => t.bottom || t.left,
            ResizeEdge::BottomRight => t.bottom || t.right,
        }
    }

    /// The margin along an edge; at a corner, the margin along both of its edges, twice as far
    /// as the margin is wide, so a corner is easy to catch (drawn after the edges, it wins
    /// there). All in the margin, outside what the window shows; above what it borders, each
    /// keeps its presses (`occlude`).
    fn edge_places(edge: ResizeEdge, cursor: CursorStyle) -> Vec<AnyElement> {
        let place = || {
            div()
                .absolute()
                .occlude()
                .cursor(cursor)
                .on_mouse_down(MouseButton::Left, move |_, window, _| {
                    window.start_window_resize(edge)
                })
        };
        let reach = INSET * 2.;
        // One or two places per edge, built each frame as every element is.
        let places = match edge {
            ResizeEdge::Top => vec![place().top_0().left(INSET).right(INSET).h(INSET)],
            ResizeEdge::Bottom => vec![place().bottom_0().left(INSET).right(INSET).h(INSET)],
            ResizeEdge::Left => vec![place().left_0().top(INSET).bottom(INSET).w(INSET)],
            ResizeEdge::Right => vec![place().right_0().top(INSET).bottom(INSET).w(INSET)],
            ResizeEdge::TopLeft => vec![
                place().top_0().left_0().w(reach).h(INSET),
                place().top_0().left_0().w(INSET).h(reach),
            ],
            ResizeEdge::TopRight => vec![
                place().top_0().right_0().w(reach).h(INSET),
                place().top_0().right_0().w(INSET).h(reach),
            ],
            ResizeEdge::BottomLeft => vec![
                place().bottom_0().left_0().w(reach).h(INSET),
                place().bottom_0().left_0().w(INSET).h(reach),
            ],
            ResizeEdge::BottomRight => vec![
                place().bottom_0().right_0().w(reach).h(INSET),
                place().bottom_0().right_0().w(INSET).h(reach),
            ],
        };
        places
            .into_iter()
            .map(IntoElement::into_any_element)
            .collect()
    }

    /// The desktop's manner (GNOME's, which most follow): no red close.
    pub(super) const RED_CLOSE: bool = false;

    /// Round, a control's size, as the desktop's own window buttons.
    pub(super) fn shape(button: Stateful<Div>) -> Stateful<Div> {
        button.size(size::CONTROL_SM).rounded(radius::FULL)
    }

    /// Spaced a little, and off the window's corner.
    pub(super) fn row(row: Div) -> Div {
        row.gap(space::S1).pr(space::S2)
    }

    /// Whether the window draws its own title bar (no window manager decorates it).
    fn self_decorated(window: &Window) -> bool {
        matches!(window.window_decorations(), Decorations::Client { .. })
    }

    pub(super) fn drawn(window: &Window) -> Drawn {
        if !self_decorated(window) {
            return Drawn {
                minimize: false,
                maximize: false,
                close: false,
            };
        }
        // The compositor says which it offers.
        let offered = window.window_controls();
        Drawn {
            minimize: offered.minimize,
            maximize: offered.maximize,
            close: true,
        }
    }

    /// A press then a move past `MOVE_AFTER` starts the window's move, so a click on a control
    /// inside the place still lands; a double click maximizes
    /// or restores; a right click opens the desktop's window menu, where it offers one. A press
    /// a control kept (it prevents the default) is the control's. The press is forgotten when
    /// the button comes up or goes down anywhere else: a later drag that crosses the place
    /// never moves the window.
    pub(super) fn moves<E: InteractiveElement>(element: E) -> E {
        element
            .on_mouse_down(MouseButton::Left, |event, window, _| {
                if !self_decorated(window) || window.default_prevented() {
                    return;
                }
                if event.click_count == 2 {
                    PRESSED.set(None);
                    window.zoom_window();
                } else {
                    PRESSED.set(Some(event.position));
                }
            })
            .on_mouse_down(MouseButton::Right, |event, window, _| {
                if self_decorated(window)
                    && !window.default_prevented()
                    && window.window_controls().window_menu
                {
                    window.show_window_menu(event.position);
                }
            })
            .on_mouse_up(MouseButton::Left, |_, _, _| PRESSED.set(None))
            .on_mouse_up_out(MouseButton::Left, |_, _, _| PRESSED.set(None))
            .on_mouse_down_out(|_, _, _| PRESSED.set(None))
            .on_mouse_move(|event, window, _| {
                let Some(at) = PRESSED.get() else { return };
                if event.pressed_button != Some(MouseButton::Left) {
                    PRESSED.set(None);
                } else if (event.position.x - at.x).abs() > MOVE_AFTER
                    || (event.position.y - at.y).abs() > MOVE_AFTER
                {
                    PRESSED.set(None);
                    window.start_window_move();
                }
            })
    }

    /// GPUI acts on no control area here: the button acts on its click.
    pub(super) fn on_press(button: Stateful<Div>, area: WindowControlArea) -> Stateful<Div> {
        button.on_click(move |_, window, _| match area {
            WindowControlArea::Min => window.minimize_window(),
            WindowControlArea::Max => window.zoom_window(),
            // The last window gone, the run ends, and the app's quit hands the engine the drafts
            // (the window shown while a run waits ends that run the same way).
            WindowControlArea::Close => window.remove_window(),
            WindowControlArea::Drag => {}
        })
    }
}
