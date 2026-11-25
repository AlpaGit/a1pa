//! The bar itself, around the element of its area (`.scrollbar(id, &handle)`): laid out as that
//! element alone (no room taken, so nothing moves when the bar shows or widens), it draws the
//! element, then the bar over its right edge, from the area's own bounds; its hitboxes come after
//! the content's, so the bar is over it. The wrapper passes the builder's calls on to the element,
//! so it may come anywhere in a chain after `.id(...)`. Its state lives from frame to frame in the
//! element's state; it works only while something happens (a fade, a held press), never at rest.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::{
    AnyElement, App, Bounds, Corners, DispatchPhase, Element, ElementId, GlobalElementId, Hitbox,
    HitboxBehavior, InspectorElementId, InteractiveElement, Interactivity, IntoElement, LayoutId,
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement, Pixels,
    StatefulInteractiveElement, StyleRefinement, Styled, Task, Window, fill, point, px, size,
};

use super::geometry::{self, Part, Thumb};
use super::{Place, Scrolled};
use crate::theme::{ActiveTheme, motion, size as sizes, space};

/// After a move of the view the pointer did not make over it (the keys, a page), the bar stays
/// this long, then fades.
const SHOWN_AFTER_MOVE: Duration = Duration::from_millis(1000);
/// A press held in the gutter pages again after this, then at every `REPEAT_EVERY`, as long as
/// the thumb has not reached the pointer.
const REPEAT_AFTER: Duration = Duration::from_millis(300);
const REPEAT_EVERY: Duration = Duration::from_millis(50);

/// An element that scrolls gets its bar.
pub trait Scrollbars: IntoElement {
    /// The bar of the area `source` moves, over this element's right edge. `id` tells it apart
    /// from the other bars under the same parent: its state (a drag, a fade) is its own.
    fn scrollbar<S: Scrolled + Clone>(
        self,
        id: impl Into<ElementId>,
        source: &S,
    ) -> Barred<Self, S> {
        Barred {
            id: id.into(),
            inner: self,
            // Shared: a handle on the area's scroll state (an `Rc`, or a weak view), for this
            // drawing's listeners.
            source: source.clone(),
            clear: false,
        }
    }
}

impl<E: IntoElement> Scrollbars for E {}

/// An element and its bar, while it is built.
pub struct Barred<E, S> {
    id: ElementId,
    inner: E,
    source: S,
    clear: bool,
}

impl<E, S> Barred<E, S> {
    /// The bar stands clear of a split's handle at the area's right edge (half of it lies over
    /// the area, drawn above it): away from the window's edge, it moves left by that half. At
    /// the window's edge every bar stands clear of the system's resize border (`clear_of`).
    pub fn clear_of_handles(mut self) -> Self {
        self.clear = true;
        self
    }
}

impl<E: Styled, S> Styled for Barred<E, S> {
    fn style(&mut self) -> &mut StyleRefinement {
        self.inner.style()
    }
}

impl<E: ParentElement, S> ParentElement for Barred<E, S> {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.inner.extend(elements);
    }
}

impl<E: InteractiveElement, S> InteractiveElement for Barred<E, S> {
    fn interactivity(&mut self) -> &mut Interactivity {
        self.inner.interactivity()
    }
}

impl<E: StatefulInteractiveElement, S> StatefulInteractiveElement for Barred<E, S> {}

impl<E: IntoElement, S: Scrolled + Clone> IntoElement for Barred<E, S> {
    type Element = Scrollbar<S>;

    fn into_element(self) -> Scrollbar<S> {
        Scrollbar {
            id: self.id,
            inner: self.inner.into_any_element(),
            source: self.source,
            clear: self.clear,
        }
    }
}

/// An element and its bar, drawn.
pub struct Scrollbar<S> {
    id: ElementId,
    inner: AnyElement,
    source: S,
    clear: bool,
}

/// A value easing from where it was to 0 or 1 (shown, wide). Copied: a few numbers.
#[derive(Clone, Copy, Default)]
struct Fade {
    on: bool,
    from: f32,
    since: Option<Instant>,
}

impl Fade {
    fn set(&mut self, on: bool, now: Instant, length: Duration, still: bool) {
        if self.on != on {
            self.from = self.value(now, length, still).0;
            self.on = on;
            self.since = Some(now);
        }
    }

    /// Where it is, and whether it still moves.
    fn value(&self, now: Instant, length: Duration, still: bool) -> (f32, bool) {
        let to = if self.on { 1. } else { 0. };
        let Some(since) = self.since.filter(|_| !still) else {
            return (to, false);
        };
        let t = now.saturating_duration_since(since).as_secs_f32() / length.as_secs_f32();
        if t >= 1. {
            return (to, false);
        }
        (self.from + (to - self.from) * motion::ease_out(t), true)
    }
}

/// A press held in the gutter: the way it pages, the pointer's height in the window, and when
/// it pages next. Copied: a few numbers.
#[derive(Clone, Copy)]
struct Repeat {
    after: bool,
    y: Pixels,
    next: Instant,
    /// Which press it is: the steps of an earlier one, still waiting for their frame, stop.
    press: u64,
    /// The window had the focus at the press: losing it lets the press go (a window a script
    /// drives without the focus keeps it).
    focused: bool,
}

/// What a bar keeps between frames.
#[derive(Default)]
struct Bar {
    /// The pointer over the area, and over the bar itself.
    hovered: bool,
    over: bool,
    /// The thumb held, this far below its start.
    grab: Option<f32>,
    repeat: Option<Repeat>,
    /// The view's offset at the last frame, and when it last moved on the user's account.
    offset: Option<f32>,
    moved_at: Option<Instant>,
    /// Counts the presses held in the gutter (`Repeat::press`).
    presses: u64,
    /// What the held press acts on (`Scrolled::key`): another area under the same bar (another
    /// conversation shown) lets it go.
    key: u64,
    /// The redraw asked for to fade it once a move is old enough, and its timer.
    hide_at: Option<Instant>,
    _hide: Option<Task<()>>,
    shown: Fade,
    wide: Fade,
}

impl Bar {
    fn held(&self) -> bool {
        self.grab.is_some() || self.repeat.is_some()
    }
}

pub struct Prepainted {
    /// Shared with this frame's listeners and frame steps (one thread).
    bar: Rc<RefCell<Bar>>,
    place: Place,
    /// Where the bar runs: the area's right edge, or clear of what lies over it (a split's
    /// handle, the window's resize border); and the thumb's room from that edge.
    track: Bounds<Pixels>,
    margin: Pixels,
    thumb: Thumb,
    area: Hitbox,
    strip: Hitbox,
}

impl<S: Scrolled + Clone> IntoElement for Scrollbar<S> {
    type Element = Self;

    fn into_element(self) -> Self {
        self
    }
}

impl<S: Scrolled + Clone> Element for Scrollbar<S> {
    type RequestLayoutState = ();
    type PrepaintState = Option<Prepainted>;

    fn id(&self) -> Option<ElementId> {
        // A name or a number, shared (no copy of its text).
        Some(self.id.clone())
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        // Laid out as the element alone.
        (self.inner.request_layout(window, cx), ())
    }

    fn prepaint(
        &mut self,
        id: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> Option<Prepainted> {
        self.inner.prepaint(window, cx);
        let id = id?;
        let bar = window.with_element_state(id, |kept: Option<Rc<RefCell<Bar>>>, _| {
            // Allocated once for the bar's life (kept while it is drawn): its state, shared
            // with the listeners of each frame.
            let bar = kept.unwrap_or_default();
            (Rc::clone(&bar), bar)
        });
        let geometry = self.source.place(cx).and_then(|place| {
            let thumb = geometry::thumb(place.span, f32::from(place.bounds.size.height))?;
            Some((place, thumb))
        });
        // Nothing to scroll any more (the content shrank, the area went), or another area under
        // the bar: a press held is let go.
        let gone = geometry.is_none() || bar.borrow().key != self.source.key();
        if gone && bar.borrow().held() {
            let grabbed = {
                let mut b = bar.borrow_mut();
                b.repeat = None;
                b.grab.take().is_some()
            };
            if grabbed {
                self.source.held(false, window, cx);
            }
        }
        let (place, thumb) = geometry?;
        let b = place.bounds;
        let inset = clear_of(b, self.clear, window);
        let track = Bounds::new(
            b.origin,
            size((b.size.width - inset).max(px(0.)), b.size.height),
        );
        // Against what it stands clear of, the thumb takes no room of its own.
        let margin = if inset > px(0.) { px(0.) } else { space::S1 };
        // Out of the content's way at rest: only the edge wakes it (as wide as the thumb and its
        // margin); on it, a target the pointer takes easily (AGENTS.md §4), over the content,
        // which does not move.
        let width = if bar.borrow().over || bar.borrow().held() {
            sizes::HIT_MIN
        } else {
            space::S2
        };
        let strip = Bounds::new(
            point(track.right() - width, b.top()),
            size(width.min(track.size.width), b.size.height),
        );
        Some(Prepainted {
            bar,
            place,
            track,
            margin,
            thumb,
            area: window.insert_hitbox(b, HitboxBehavior::Normal),
            // What lies under the bar takes no press nor hover, but the wheel still turns it.
            strip: window.insert_hitbox(strip, HitboxBehavior::BlockMouseExceptScroll),
        })
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        prepainted: &mut Option<Prepainted>,
        window: &mut Window,
        cx: &mut App,
    ) {
        self.inner.paint(window, cx);
        let Some(p) = prepainted.as_ref() else {
            return;
        };
        let now = Instant::now();
        // Copied out of the theme (a flag and two colours), which `cx` lends meanwhile.
        let (still, rest, hot_color) = {
            let theme = cx.theme();
            (
                theme.reduce_motion,
                theme.scrollbar_thumb,
                theme.scrollbar_thumb_hover,
            )
        };
        let (shown, wide, hot) = {
            let mut bar = p.bar.borrow_mut();
            bar.over = p.strip.is_hovered(window);
            bar.hovered = bar.over || p.area.is_hovered(window);
            let offset = p.place.span.offset;
            if bar.offset.is_some_and(|o| o != offset) && !p.place.on_its_own {
                bar.moved_at = Some(now);
            }
            bar.offset = Some(offset);
            let fresh = bar
                .moved_at
                .is_some_and(|at| now.saturating_duration_since(at) < SHOWN_AFTER_MOVE);
            let hot = bar.over || bar.held();
            let on = bar.hovered || hot || fresh;
            bar.shown.set(on, now, motion::SLOW, still);
            bar.wide.set(hot, now, motion::FAST, still);
            // Shown by a move alone: one redraw once it is old enough, to fade it then.
            if fresh
                && !bar.hovered
                && !hot
                && bar.hide_at.is_none_or(|at| at <= now)
                && let Some(due) = bar.moved_at.map(|at| at + SHOWN_AFTER_MOVE)
            {
                bar.hide_at = Some(due);
                bar._hide = Some(refresh_at(due - now, window, cx));
            }
            let shown = bar.shown.value(now, motion::SLOW, still);
            let wide = bar.wide.value(now, motion::FAST, still);
            if shown.1 || wide.1 {
                window.request_animation_frame();
            }
            (shown.0, wide.0, hot)
        };
        if shown > 0. {
            let w = sizes::SCROLLBAR + (sizes::SCROLLBAR_WIDE - sizes::SCROLLBAR) * wide;
            let b = p.track;
            let at = Bounds::new(
                point(b.right() - p.margin - w, b.top() + px(p.thumb.start)),
                size(w, px(p.thumb.len)),
            );
            let color = if hot { hot_color } else { rest };
            window.paint_quad(fill(at, color.opacity(shown)).corner_radii(Corners::all(w / 2.)));
        }
        self.listen(p, window);
    }
}

impl<S: Scrolled + Clone> Scrollbar<S> {
    /// This frame's listeners: the pointer over the area and the bar, a press on the bar, the
    /// thumb dragged, the press let go.
    fn listen(&self, p: &Prepainted, window: &mut Window) {
        // Shared by the moves' listener: the bar's state, the area's handle, the hitboxes (an id
        // and bounds each, no heap).
        let (bar, source, area, strip) = (
            Rc::clone(&p.bar),
            self.source.clone(),
            p.area.clone(),
            p.strip.clone(),
        );
        window.on_mouse_event(move |e: &MouseMoveEvent, phase, window, cx| {
            if phase != DispatchPhase::Capture {
                return;
            }
            let over = strip.is_hovered(window);
            let hovered = over || area.is_hovered(window);
            let held = e.pressed_button == Some(MouseButton::Left);
            let (grab, ended) = {
                let mut b = bar.borrow_mut();
                if let Some(r) = b.repeat.as_mut() {
                    r.y = e.position.y;
                }
                // The button let go out of the window: no release came.
                let ended = !held && b.held();
                if ended {
                    b.grab = None;
                    b.repeat = None;
                }
                if b.hovered != hovered || b.over != over || ended {
                    b.hovered = hovered;
                    b.over = over;
                    window.refresh();
                }
                (b.grab.filter(|_| held), ended)
            };
            if ended {
                source.held(false, window, cx);
            }
            if let Some(grab) = grab {
                drag_to(&source, e.position.y, grab, window, cx);
            }
        });
        // Shared again, for the press.
        let (pressed, press_source, press_strip) =
            (Rc::clone(&p.bar), self.source.clone(), p.strip.clone());
        window.on_mouse_event(move |e: &MouseDownEvent, phase, window, cx| {
            if phase != DispatchPhase::Bubble
                || e.button != MouseButton::Left
                || !press_strip.is_hovered(window)
            {
                return;
            }
            cx.stop_propagation();
            press(&pressed, &press_source, e, window, cx);
        });
        if !p.bar.borrow().held() {
            return;
        }
        // Shared again, for the release, only while a press is held.
        let (released, release_source) = (Rc::clone(&p.bar), self.source.clone());
        window.on_mouse_event(move |e: &MouseUpEvent, phase, window, cx| {
            if phase != DispatchPhase::Capture || e.button != MouseButton::Left {
                return;
            }
            let grabbed = {
                let mut b = released.borrow_mut();
                if !b.held() {
                    return;
                }
                b.repeat = None;
                b.grab.take().is_some()
            };
            if grabbed {
                release_source.held(false, window, cx);
            }
            window.refresh();
        });
    }
}

/// How far the bar stands from the area's right edge: at the window's edge, clear of the
/// system's resize border there (about 8 px inside the window, where the pointer resizes the
/// window and the app hears nothing), unless the window is maximized or on the whole screen;
/// elsewhere, when asked (`clear_of_handles`), clear of the half of a split's handle that lies
/// over the area.
fn clear_of(area: Bounds<Pixels>, handles: bool, window: &Window) -> Pixels {
    if area.right() >= window.viewport_size().width - px(1.) {
        if window.is_maximized() || window.is_fullscreen() {
            px(0.)
        } else {
            space::S2
        }
    } else if handles {
        sizes::HIT_MIN / 2.
    } else {
        px(0.)
    }
}

/// A press on the bar: on the thumb, it is taken; with Shift, the thumb comes under the pointer
/// and is taken there; elsewhere in the gutter, a page toward the pointer, then more while held.
fn press<S: Scrolled + Clone>(
    bar: &Rc<RefCell<Bar>>,
    source: &S,
    e: &MouseDownEvent,
    window: &mut Window,
    cx: &mut App,
) {
    let Some((place, thumb)) = geometry_of(source, cx) else {
        return;
    };
    bar.borrow_mut().key = source.key();
    let y = f32::from(e.position.y - place.bounds.top());
    match (geometry::part(thumb, y), e.modifiers.shift) {
        (Part::Thumb, _) => take(bar, source, y - thumb.start, e.position.y, window, cx),
        (_, true) => take(bar, source, thumb.len / 2., e.position.y, window, cx),
        (side, false) => {
            let after = side == Part::After;
            source.page(after, window, cx);
            let press = {
                let mut b = bar.borrow_mut();
                b.presses += 1;
                b.repeat = Some(Repeat {
                    after,
                    y: e.position.y,
                    next: Instant::now() + REPEAT_AFTER,
                    press: b.presses,
                    focused: window.is_window_active(),
                });
                b.presses
            };
            // Shared with the frame steps while the press is held (a box a frame, only then).
            let (bar, source) = (Rc::clone(bar), source.clone());
            window.on_next_frame(move |window, cx| repeat(bar, source, press, window, cx));
        }
    }
    window.refresh();
}

/// The thumb taken `grab` below its start, and brought under the pointer at `y`.
fn take<S: Scrolled>(
    bar: &Rc<RefCell<Bar>>,
    source: &S,
    grab: f32,
    y: Pixels,
    window: &mut Window,
    cx: &mut App,
) {
    bar.borrow_mut().grab = Some(grab);
    source.held(true, window, cx);
    drag_to(source, y, grab, window, cx);
}

/// The area and its thumb as they stand.
fn geometry_of<S: Scrolled>(source: &S, cx: &App) -> Option<(Place, Thumb)> {
    let place = source.place(cx)?;
    let thumb = geometry::thumb(place.span, f32::from(place.bounds.size.height))?;
    Some((place, thumb))
}

/// The thumb, held `grab` below its start, follows the pointer at `y` (window coordinates).
fn drag_to<S: Scrolled>(source: &S, y: Pixels, grab: f32, window: &mut Window, cx: &mut App) {
    let Some((place, thumb)) = geometry_of(source, cx) else {
        return;
    };
    let track = f32::from(place.bounds.size.height);
    let start = f32::from(y - place.bounds.top()) - grab;
    let offset = geometry::offset_at(place.span, track, thumb.len, start);
    if offset != place.span.offset {
        source.go_to(offset, window, cx);
    }
}

/// A frame's step while a press is held in the gutter: another page when it is due and the
/// thumb has not reached the pointer yet; the next step, until the press is let go.
fn repeat<S: Scrolled + Clone>(
    bar: Rc<RefCell<Bar>>,
    source: S,
    press: u64,
    window: &mut Window,
    cx: &mut App,
) {
    let Some(r) = bar.borrow().repeat.filter(|r| r.press == press) else {
        return;
    };
    // The area gone (or another one shown) or the focus lost: the press goes.
    let geometry = geometry_of(&source, cx);
    if geometry.is_none() || (r.focused && !window.is_window_active()) {
        bar.borrow_mut().repeat = None;
        window.refresh();
        return;
    }
    let now = Instant::now();
    if r.next <= now
        && let Some((place, thumb)) = geometry
    {
        let y = f32::from(r.y - place.bounds.top());
        if geometry::pages_on(thumb, y, r.after) {
            source.page(r.after, window, cx);
        }
        if let Some(r) = bar.borrow_mut().repeat.as_mut() {
            r.next = now + REPEAT_EVERY;
        }
    }
    window.on_next_frame(move |window, cx| repeat(bar, source, press, window, cx));
}

/// A redraw of the window after `wait`, so that a bar shown by a move fades then.
fn refresh_at(wait: Duration, window: &Window, cx: &mut App) -> Task<()> {
    let handle = window.window_handle();
    cx.spawn(async move |cx| {
        cx.background_executor().timer(wait).await;
        handle.update(cx, |_, window, _| window.refresh()).ok();
    })
}
