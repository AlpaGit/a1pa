//! What the notice must leave clear, measured where it is drawn: the thread's cards with their
//! actions, what floats over the composer, the side question. Each lays a probe over itself
//! (`keep_clear`) that notes its bounds as the frame is laid out; the notice, placed in the next
//! frame (`workspace::notice_view`), keeps out of them, and a frame whose spots changed (a card
//! came, a float closed) is followed by one more, so the notice is never a frame late for long.
//! The window is one: its spots are the app's.

use gpui::{App, Bounds, Global, IntoElement, Pixels, Styled, Window, canvas};

/// A place the notice keeps out of: a few numbers, copied as a value.
#[derive(Clone, Copy, PartialEq)]
pub(crate) struct Spot {
    pub bounds: Bounds<Pixels>,
    /// Drawn over the notice (a float, a dialog): the notice never covers it either way, and
    /// keeps out of it only when there is room.
    pub over: bool,
}

/// What a frame measured: the spots, the conversation's area, where the notice floats, and the
/// notice as it was drawn (its place and size); none of them when the frame did not draw them.
#[derive(Default, PartialEq)]
pub(crate) struct Measured {
    pub spots: Vec<Spot>,
    pub area: Option<Bounds<Pixels>>,
    pub notice: Option<Bounds<Pixels>>,
}

/// What the frame being drawn measures, complete once it is drawn, and what the frame before it
/// measured, to tell whether anything moved.
#[derive(Default)]
struct Clear {
    now: Measured,
    last: Measured,
}

impl Global for Clear {}

/// A probe drawing nothing, its corner set (an absolute child laid out after its siblings would
/// start where they end); `note` reads its bounds as the frame lays it out. A canvas a frame, its
/// two closures boxed by GPUI: nothing cheaper reads where an element was laid out.
fn probe(note: impl FnOnce(Bounds<Pixels>, &mut Window, &mut App) + 'static) -> impl IntoElement {
    canvas(note, |_, _, _, _| {})
        .absolute()
        .top_0()
        .left_0()
        .size_full()
}

/// Over its parent: the parent is a spot to keep clear; `over`: it is drawn over the notice.
pub(crate) fn keep_clear(over: bool) -> impl IntoElement {
    probe(move |bounds, _, cx| {
        cx.default_global::<Clear>()
            .now
            .spots
            .push(Spot { bounds, over })
    })
}

/// The first thing the window lays down in a frame (zero sized): what the frame before measured
/// is kept to compare, and this one measures afresh. Never from `render`, which changes nothing.
pub(crate) fn begin() -> impl IntoElement {
    canvas(
        |_, _, cx| {
            let clear = cx.default_global::<Clear>();
            // Swapped, then emptied: the two lists keep their room from frame to frame.
            std::mem::swap(&mut clear.now.spots, &mut clear.last.spots);
            clear.now.spots.clear();
            clear.last.area = clear.now.area.take();
            clear.last.notice = clear.now.notice.take();
        },
        |_, _, _, _| {},
    )
    .absolute()
}

/// Over the conversation's area; `watch`: a notice is up, and a frame whose measures differ from
/// the one before is followed by one more, so the notice is never a frame late for long (the
/// check boxed once a frame, while a notice is up).
pub(crate) fn measure_area(watch: bool) -> impl IntoElement {
    probe(move |bounds, window, cx| {
        cx.default_global::<Clear>().now.area = Some(bounds);
        if watch {
            window.on_next_frame(|window, cx| {
                let clear = cx.default_global::<Clear>();
                if clear.now != clear.last {
                    window.refresh();
                }
            });
        }
    })
}

/// Over the notice, floating.
pub(crate) fn measure_notice() -> impl IntoElement {
    probe(|bounds, _, cx| cx.default_global::<Clear>().now.notice = Some(bounds))
}

/// What the last frame drawn measured, for `render` to place the notice by; none before the
/// first frame.
pub(crate) fn measured(cx: &App) -> Option<&Measured> {
    cx.try_global::<Clear>().map(|c| &c.now)
}

/// Whether `at` is on the notice as last drawn: a press there is the notice's, not one beside a
/// dialog that closes on a press outside it.
pub(crate) fn on_notice(at: gpui::Point<Pixels>, cx: &App) -> bool {
    measured(cx)
        .and_then(|m| m.notice)
        .is_some_and(|b| b.contains(&at))
}
