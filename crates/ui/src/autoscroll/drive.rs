//! Autoscroll while it runs: one at a time for the app, stepped at the start of each frame of
//! its window, and heard before anything else of the window (the root's `layer`). A drag past an
//! area's edge (`edge`) is stepped by the same frames, and the element a middle press went down
//! on is noted for its click (`click`).
//!
//! Its own work allocates nothing per frame or per event: the listeners, the frame step and the
//! marker's paint are plain functions (they capture nothing, so the boxes GPUI puts them in hold
//! no memory), and the state lives in a global. What a frame costs GPUI itself (the window drawn
//! again, its list of frame callbacks taken and grown again) is the cost of any frame.

use std::time::Instant;

use gpui::{
    AnyWindowHandle, App, BorrowAppContext, CursorStyle, DispatchPhase, ElementId, Global,
    IntoElement, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement, Pixels,
    Point, ScrollWheelEvent, Styled, Window, canvas, div, px,
};

use super::edge::{Edge, EdgeStep};
use super::motion::{Heading, Input, Mode, Travel, heading};
use super::{Room, Scroller};

/// Autoscroll for the whole app (one pointer, one at a time).
#[derive(Default)]
pub(super) struct Autoscroll {
    state: State,
    /// A drag past an area's edge, which scrolls it (`edge`).
    pub(super) edge: Option<Edge>,
    /// The element the last middle press went down on and where, for its click (`click`): none
    /// once the press ended autoscroll or the pointer left the dead zone around it.
    pub(super) clicked: Option<(ElementId, Point<Pixels>)>,
    /// The windows where a step waits for the next frame, never twice the same: the press that
    /// starts it in a window where one waits already leaves it to that one. Allocated at the
    /// first press, for a window or two, and its room kept (a step taken out, then put back).
    waiting: Vec<AnyWindowHandle>,
}

impl Global for Autoscroll {}

#[derive(Default)]
enum State {
    #[default]
    Idle,
    /// It runs.
    Running(Run),
    /// The press that ended it went nowhere; its release goes nowhere either.
    Swallowing(MouseButton),
}

/// An autoscroll that runs.
struct Run {
    scroller: Box<dyn Scroller>,
    window: AnyWindowHandle,
    /// Where the middle button went down, and where the pointer is (window coordinates).
    origin: Point<Pixels>,
    pointer: Point<Pixels>,
    mode: Mode,
    travel: Travel,
    /// The ways the area can still go, as the marker shows them.
    room: Room,
    /// When the last frame stepped.
    stepped: Instant,
    /// The window had the focus when it began: losing it ends the mode (a window a script drives
    /// without the focus keeps it).
    had_focus: bool,
}

impl Run {
    fn heading(&self) -> Heading {
        heading(f32::from(self.pointer.y - self.origin.y))
    }

    /// The cursor: the way it goes, else the ways it can go.
    fn cursor(&self) -> CursorStyle {
        match (self.heading(), self.room.up, self.room.down) {
            (Heading::Up, ..) | (Heading::Still, true, false) => CursorStyle::ResizeUp,
            (Heading::Down, ..) | (Heading::Still, false, true) => CursorStyle::ResizeDown,
            (Heading::Still, ..) => CursorStyle::ResizeUpDown,
        }
    }
}

/// Keys end autoscroll before any action hears them (Escape goes no further).
pub(crate) fn init(cx: &mut App) {
    cx.set_global(Autoscroll::default());
    // Detached on purpose: the interceptor lives as long as the app.
    cx.intercept_keystrokes(|event, window, cx| {
        if !runs_in(window, cx) {
            return;
        }
        let escape = event.keystroke.key == "escape";
        if hear(Input::Key { escape }, None, window, cx) {
            cx.stop_propagation();
        }
    })
    .detach();
}

/// Starts it (`super::start` checked the area can move).
pub(super) fn begin(
    scroller: Box<dyn Scroller>,
    room: Room,
    at: Point<Pixels>,
    window: &mut Window,
    cx: &mut App,
) {
    let here = window.window_handle();
    let run = Run {
        scroller,
        window: here,
        origin: at,
        pointer: at,
        mode: Mode::Held { away: false },
        travel: Travel::default(),
        room,
        stepped: Instant::now(),
        had_focus: window.is_window_active(),
    };
    let (before, wait) = cx.update_default_global(|a: &mut Autoscroll, _| {
        let before = std::mem::replace(&mut a.state, State::Running(run));
        (before, a.wait_in(here))
    });
    if let State::Running(before) = before {
        before.scroller.ended(window, cx);
    }
    if wait {
        window.on_next_frame(step);
    }
    window.refresh();
}

/// The autoscroll that runs in this window, if one does.
fn running_in<'a>(window: &Window, cx: &'a App) -> Option<&'a Run> {
    match &cx.try_global::<Autoscroll>()?.state {
        State::Running(run) if run.window == window.window_handle() => Some(run),
        _ => None,
    }
}

/// Whether autoscroll runs in this window.
fn runs_in(window: &Window, cx: &App) -> bool {
    running_in(window, cx).is_some()
}

/// What the marker shows: the ways the area can go, and the way it goes.
pub(super) fn look(window: &Window, cx: &App) -> Option<(Room, Heading)> {
    running_in(window, cx).map(|run| (run.room, run.heading()))
}

/// An input heard while it runs: ends it or not; true when the input stops there. `pressed`:
/// the button of a press, swallowed with its release when the press ends it.
fn hear(input: Input, pressed: Option<MouseButton>, window: &mut Window, cx: &mut App) -> bool {
    let answer = cx.update_global(|a: &mut Autoscroll, _| match &mut a.state {
        State::Running(run) => Some(run.mode.hear(input)),
        _ => None,
    });
    let Some(answer) = answer else {
        return false;
    };
    if answer.ends {
        end(pressed.filter(|_| answer.kept), window, cx);
    }
    answer.kept
}

/// Ends it where it runs in this window, nothing swallowed (a click its press began).
pub(super) fn stop(window: &mut Window, cx: &mut App) {
    if runs_in(window, cx) {
        end(None, window, cx);
    }
}

/// Ends it: the area keeps its place; `swallow`, the button whose press ended it. The press it
/// began with is no click any more.
fn end(swallow: Option<MouseButton>, window: &mut Window, cx: &mut App) {
    let next = swallow.map_or(State::Idle, State::Swallowing);
    let before = cx.update_global(|a: &mut Autoscroll, _| {
        a.clicked = None;
        std::mem::replace(&mut a.state, next)
    });
    if let State::Running(run) = before {
        run.scroller.ended(window, cx);
        window.refresh();
    }
}

/// What a frame's step leaves to do.
enum After {
    /// Step again at the next frame.
    Again,
    /// It ends (the window lost the focus, the area is gone).
    End,
    /// Nothing: it ended already, or another window steps it.
    Stop,
}

impl Autoscroll {
    /// A step is to wait for the next frame of `here`: false when one waits there already.
    pub(super) fn wait_in(&mut self, here: AnyWindowHandle) -> bool {
        if self.waiting.contains(&here) {
            return false;
        }
        self.waiting.push(here);
        true
    }

    fn step(&mut self, here: AnyWindowHandle, window: &mut Window, cx: &mut App) -> After {
        let State::Running(run) = &mut self.state else {
            return After::Stop;
        };
        if run.window != here {
            return After::Stop;
        }
        if run.had_focus && !window.is_window_active() {
            return After::End;
        }
        let now = Instant::now();
        let dt = now.saturating_duration_since(run.stepped).as_secs_f32();
        run.stepped = now;
        let dy = f32::from(run.pointer.y - run.origin.y);
        let by = run.travel.step(dy, dt, window.scale_factor());
        // The area moves toward its start when the pointer is above the origin.
        match run.scroller.scroll(px(-by), window, cx) {
            Some(room) => {
                if room != run.room {
                    run.room = room;
                    window.refresh();
                }
                After::Again
            }
            None => After::End,
        }
    }
}

/// The step of a frame, at its start (never from `render`), and the next one while either runs.
pub(super) fn step(window: &mut Window, cx: &mut App) {
    if !cx.has_global::<Autoscroll>() {
        return;
    }
    let here = window.window_handle();
    let (middle, edge) = cx.update_global(|a: &mut Autoscroll, cx| {
        if let Some(at) = a.waiting.iter().position(|w| *w == here) {
            a.waiting.swap_remove(at);
        }
        let middle = a.step(here, window, cx);
        let edge = super::edge::step(a, here, window, cx);
        if matches!(middle, After::Again) || matches!(edge, EdgeStep::Again(_)) {
            a.wait_in(here);
        }
        (middle, edge)
    });
    if matches!(middle, After::Again) || matches!(edge, EdgeStep::Again(_)) {
        window.on_next_frame(step);
    }
    if matches!(middle, After::End) {
        end(None, window, cx);
    }
    match edge {
        EdgeStep::End => super::edge::end(window, cx),
        // The area moved under a pointer that did not: the drag goes on at it, as if it had.
        EdgeStep::Again(Some((follow, at))) => follow(at, window, cx),
        EdgeStep::Again(None) | EdgeStep::Stop => {}
    }
}

fn on_down(event: &MouseDownEvent, phase: DispatchPhase, window: &mut Window, cx: &mut App) {
    if phase != DispatchPhase::Capture {
        return;
    }
    super::edge::heard_press(window, cx);
    // A new middle press: the element it lands on notes itself for its click, after this.
    if event.button == MouseButton::Middle {
        cx.update_global(|a: &mut Autoscroll, _| a.clicked = None);
    }
    if runs_in(window, cx) && hear(Input::Pressed, Some(event.button), window, cx) {
        cx.stop_propagation();
    }
}

fn on_up(event: &MouseUpEvent, phase: DispatchPhase, window: &mut Window, cx: &mut App) {
    if phase != DispatchPhase::Capture {
        return;
    }
    // The left button let go: a drag past an edge ends, and so does a reply's selection, even
    // one whose reply is no longer drawn (its own listener went with it).
    if event.button == MouseButton::Left {
        super::edge::end_in(window, cx);
        crate::markdown::let_go_drag(window, cx);
    }
    let swallowed = cx
        .try_global::<Autoscroll>()
        .is_some_and(|a| matches!(a.state, State::Swallowing(button) if button == event.button));
    if swallowed {
        cx.update_global(|a: &mut Autoscroll, _| a.state = State::Idle);
        cx.stop_propagation();
        return;
    }
    let middle = event.button == MouseButton::Middle;
    if runs_in(window, cx) && hear(Input::Released { middle }, None, window, cx) {
        cx.stop_propagation();
    }
}

fn on_move(event: &MouseMoveEvent, phase: DispatchPhase, window: &mut Window, cx: &mut App) {
    if phase != DispatchPhase::Capture {
        return;
    }
    // A middle press dragged past the dead zone is no click, whether autoscroll runs or not.
    let dragged = cx.try_global::<Autoscroll>().is_some_and(|a| {
        a.clicked.as_ref().is_some_and(|(_, at)| {
            let off = event.position - *at;
            f32::from(off.x).hypot(f32::from(off.y)) > super::motion::DEAD_ZONE
        })
    });
    if dragged {
        cx.update_global(|a: &mut Autoscroll, _| a.clicked = None);
    }
    // A reply's selection whose button was let go out of the window (no release came).
    if event.pressed_button != Some(MouseButton::Left) {
        crate::markdown::let_go_drag(window, cx);
    }
    super::edge::moved(event, window, cx);
    if !runs_in(window, cx) {
        return;
    }
    // The pointer noted, and whether the cursor or the marker turn with it (a move inside the
    // dead zone scrolls nothing, so no frame would show them otherwise).
    let moved = cx.update_global(|a: &mut Autoscroll, _| match &mut a.state {
        State::Running(run) => {
            let was = (run.heading(), run.cursor());
            run.pointer = event.position;
            let off = event.position - run.origin;
            let input = Input::Moved {
                dx: f32::from(off.x),
                dy: f32::from(off.y),
            };
            Some((input, (run.heading(), run.cursor()) != was))
        }
        _ => None,
    });
    let Some((input, turned)) = moved else {
        return;
    };
    if turned {
        window.refresh();
    }
    if hear(input, None, window, cx) {
        cx.stop_propagation();
    }
}

fn on_wheel(_: &ScrollWheelEvent, phase: DispatchPhase, window: &mut Window, cx: &mut App) {
    if phase == DispatchPhase::Capture
        && runs_in(window, cx)
        && hear(Input::Wheel, None, window, cx)
    {
        cx.stop_propagation();
    }
}

/// Hears the pointer before anything else of the window, sets the cursor and draws the marker
/// while autoscroll runs there. Laid down first in the window's root, so that its listeners come
/// first (the marker is drawn last, over everything, all the same).
pub fn layer(window: &Window, cx: &App) -> impl IntoElement {
    let marker = running_in(window, cx).map(|run| super::marker::marker(run.origin));
    div()
        .absolute()
        .top_0()
        .left_0()
        .size_0()
        .children(marker)
        .child(
            canvas(
                |_, _, _| {},
                |_, _, window, cx| {
                    window.on_mouse_event(on_down);
                    window.on_mouse_event(on_up);
                    window.on_mouse_event(on_move);
                    window.on_mouse_event(on_wheel);
                    if let Some(cursor) = running_in(window, cx).map(Run::cursor) {
                        window.set_window_cursor_style(cursor);
                    }
                },
            )
            .size_0(),
        )
}
