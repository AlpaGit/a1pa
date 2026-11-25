//! The wheel and the touchpad over the thread: the view moves by the pixel, never from message to
//! message. A touchpad's precise steps move it as they come; a wheel's notch glides there in about
//! 120 ms, fast first and slow at the end, and a notch turned while it glides goes on from where
//! the view is (at once under "reduce motion"). Down to the end, the list follows it again.
//!
//! Under Wayland, GPUI hands a wheel's notch over as pixels when the compositor says them: it
//! moves at once, as a touchpad's step.
//!
//! The thread takes the wheel before the list does (GPUI's list jumps a whole notch at once, and
//! counts from where it was last painted): `on_wheel` is called in the capture phase, over the
//! thread only, and keeps the turns it uses; a sideways turn goes on to what scrolls sideways (a
//! wide block of code).

use std::time::{Duration, Instant};

use gpui::{
    Context, DispatchPhase, Hitbox, HitboxBehavior, IntoElement, ListOffset, MouseButton,
    MouseMoveEvent, Pixels, ScrollDelta, ScrollWheelEvent, Styled, Window, canvas, px,
};

use alpaa_ui::ActiveTheme;

use super::{PREFETCH, ThreadView};

/// How long a notch glides.
const GLIDE: Duration = Duration::from_millis(120);
/// What a line of the wheel moves: the measure GPUI's lists use.
const LINE: Pixels = px(20.);
/// A step of a whole number of lines this soon after a touchpad's small step is the touchpad's
/// (Windows counts its steps in lines too), not a wheel's notch.
pub(crate) const TOUCHPAD_GAP: Duration = Duration::from_millis(50);

/// How far a turn of the wheel moves the view (positive: up, toward older messages), and whether
/// it is a wheel's notch (it glides) rather than a precise step (it moves at once). None for a
/// sideways turn. A notch is a whole number of lines; a touchpad sends pixels, or (Windows) a
/// fraction of a line at a time.
pub(crate) fn wheel_step(delta: ScrollDelta) -> Option<(Pixels, bool)> {
    match delta {
        ScrollDelta::Pixels(p) => (p.y != px(0.) && p.y.abs() >= p.x.abs()).then_some((p.y, false)),
        ScrollDelta::Lines(l) => {
            if l.y == 0. || l.x.abs() > l.y.abs() {
                return None;
            }
            let lines = l.y.abs();
            let notch = lines >= 1. && (lines - lines.round()).abs() < 0.01;
            Some((LINE * l.y, notch))
        }
    }
}

/// Where a move of the view goes.
#[derive(Debug, PartialEq)]
pub(super) enum Moved {
    /// Nowhere: at the top going up, or nothing above the end that fits.
    Stay,
    /// This far up (down when negative).
    By(Pixels),
    /// To the end, which the list follows again.
    End,
}

/// Where a move `dy` up (down when negative) takes the view, `above` from the top of the rows
/// measured and with `below` of them under it (None: their end is not laid out yet, far down).
/// Down to the end, the list follows it again, except at a window's end: reached, never
/// followed. Nothing that fits ever moves.
pub(super) fn moved(dy: Pixels, above: Pixels, below: Option<Pixels>, windowed: bool) -> Moved {
    if dy > px(0.) {
        return if above > px(0.5) {
            Moved::By(dy.min(above))
        } else {
            Moved::Stay
        };
    }
    match below {
        Some(below) if -dy >= below - px(0.5) => {
            if windowed {
                Moved::By(-below)
            } else {
                Moved::End
            }
        }
        _ if dy == px(0.) => Moved::Stay,
        _ => Moved::By(dy),
    }
}

/// Where the view stands among its rows.
pub(super) struct Reach {
    /// The list sticks to its end (GPUI then holds no top of its own).
    following: bool,
    /// How far the view's top is below the top of the rows measured.
    all: Pixels,
    /// The furthest the view's top goes.
    end: Pixels,
    /// How far it can go up.
    pub(super) above: Pixels,
    /// How far the rows go on under it; None: their end is not laid out yet, far down.
    pub(super) below: Option<Pixels>,
}

/// The glide's next step, at the start of the next frame (never from `render`), and the one after
/// it until the glide is over.
fn glide_next(this: gpui::WeakEntity<ThreadView>, window: &mut Window) {
    window.on_next_frame(move |window, cx| {
        let goes_on = this
            .update(cx, |this, cx| this.glide_frame(cx))
            .unwrap_or(false);
        if goes_on {
            glide_next(this, window);
        }
    });
}

/// How far along a glide is after `elapsed`, eased out: from 0 to 1, most of the way early.
fn eased(elapsed: Duration) -> f32 {
    let t = (elapsed.as_secs_f32() / GLIDE.as_secs_f32()).clamp(0., 1.);
    1. - (1. - t).powi(3)
}

/// A notch gliding to its place: how far in all, how far it went already, and since when.
#[derive(Debug)]
pub(crate) struct Glide {
    total: Pixels,
    done: Pixels,
    since: Instant,
}

impl Glide {
    pub(crate) fn new(distance: Pixels, now: Instant) -> Self {
        Glide {
            total: distance,
            done: px(0.),
            since: now,
        }
    }

    /// A notch more while it glides: what is left goes on with it, from now. One turned the other
    /// way drops what was left.
    pub(crate) fn add(&mut self, distance: Pixels, now: Instant) {
        let left = self.total - self.done;
        self.total = if left.signum() == distance.signum() {
            left + distance
        } else {
            distance
        };
        self.done = px(0.);
        self.since = now;
    }

    /// What the glide still has to go.
    pub(crate) fn left(&self) -> Pixels {
        self.total - self.done
    }

    /// The move for the frame drawn at `now`, and whether the glide is over.
    pub(crate) fn step(&mut self, now: Instant) -> (Pixels, bool) {
        let elapsed = now.saturating_duration_since(self.since);
        let over = elapsed >= GLIDE;
        let at = if over {
            self.total
        } else {
            self.total * eased(elapsed)
        };
        let step = at - self.done;
        self.done = at;
        (step, over)
    }
}

impl ThreadView {
    /// Takes the wheel over the thread, before the list: a hitbox the size of the thread, and a
    /// listener of the capture phase that keeps the turns it uses. A reply's selection dragged
    /// past the thread's top or bottom scrolls it too (`alpaa_ui::autoscroll::drag_at`).
    pub(super) fn wheel_taker(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let this = cx.entity().downgrade();
        canvas(
            |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
            move |_, hitbox: Hitbox, window, _| {
                // A second weak handle, for the drag's listener.
                let dragged = this.clone();
                let area = hitbox.bounds;
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                    let out = !(area.top()..=area.bottom()).contains(&event.position.y);
                    if phase != DispatchPhase::Bubble
                        || !out
                        || event.pressed_button != Some(MouseButton::Left)
                    {
                        return;
                    }
                    if let Some(reply) = alpaa_ui::markdown::dragged_selection(cx) {
                        ThreadView::drag_at_edge(
                            &dragged,
                            &reply,
                            area,
                            event.position,
                            window,
                            cx,
                        );
                    }
                });
                window.on_mouse_event(move |event: &ScrollWheelEvent, phase, window, cx| {
                    if phase != DispatchPhase::Capture || !hitbox.should_handle_scroll(window) {
                        return;
                    }
                    let Some(this) = this.upgrade() else {
                        return;
                    };
                    let (kept, glides) = this.update(cx, |this, cx| this.on_wheel(event, cx));
                    if kept {
                        cx.stop_propagation();
                    } else {
                        // Sideways: what scrolls sideways takes it, and so does the list's own
                        // listener, which puts the view back where it was last painted. Where
                        // the thread had it is set again once the turn is dispatched.
                        // Shared (`ListState` holds an `Rc`): the deferred call sets it back.
                        let list = this.read(cx).list.clone();
                        let top = list.logical_scroll_top();
                        window.defer(cx, move |_, _| list.scroll_to(top));
                    }
                    if glides {
                        glide_next(this.downgrade(), window);
                    }
                });
            },
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full()
    }

    /// A turn of the wheel over the thread: a precise step moves the view now (with what a glide
    /// still had to go), a notch glides (at once under "reduce motion"). Whether the thread kept
    /// the turn (not a sideways one, left to what scrolls sideways), and whether a glide starts.
    fn on_wheel(&mut self, event: &ScrollWheelEvent, cx: &mut Context<Self>) -> (bool, bool) {
        let Some((distance, whole)) = wheel_step(event.delta) else {
            return (false, false);
        };
        let now = Instant::now();
        // A touchpad's step of a whole number of lines, among its small ones, is no notch.
        let notch = whole
            && self
                .last_wheel
                .is_none_or(|(at, was)| was || now.duration_since(at) >= TOUCHPAD_GAP);
        self.last_wheel = Some((now, notch));
        if !notch || cx.theme().reduce_motion {
            let left = self.glide.take().map_or(px(0.), |g| g.left());
            self.scroll_view(distance + left, true, cx);
            return (true, false);
        }
        let starts = match self.glide.as_mut() {
            Some(glide) => {
                glide.add(distance, now);
                false
            }
            None => {
                self.glide = Some(Glide::new(distance, now));
                true
            }
        };
        (true, starts)
    }

    /// The glide's move for the frame about to be drawn; true while it goes on.
    fn glide_frame(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(glide) = self.glide.as_mut() else {
            return false;
        };
        let (step, over) = glide.step(Instant::now());
        if over {
            self.glide = None;
        }
        self.scroll_view(step, over, cx);
        !over
    }

    /// Moves the view `dy` (positive: up, toward older messages), by the pixel: never past the
    /// top, never past the end, which the list follows again once reached. `settled`: the move
    /// ends here (the place is kept, once the user stops).
    pub(super) fn scroll_view(&mut self, dy: Pixels, settled: bool, cx: &mut Context<Self>) {
        let Reach {
            following,
            all,
            end,
            above,
            below,
        } = self.reach();
        match moved(dy, above, below, self.windowed(cx)) {
            Moved::Stay => {
                // Nothing moved: only the pages above, asked for from the top.
                if dy > px(0.) && self.list.logical_scroll_top().item_ix < PREFETCH {
                    self.model
                        .update(cx, |m, _| m.load_older(self.id.as_deref()));
                }
                return;
            }
            // From the end, the view's top made a position first.
            Moved::By(by) if following => self.list.scroll_by(end - by - all),
            Moved::By(by) => self.list.scroll_by(-by),
            Moved::End => self.list.scroll_to(ListOffset {
                item_ix: self.rows.len(),
                offset_in_item: px(0.),
            }),
        }
        self.after_scroll(dy > px(0.), settled, cx);
        cx.notify();
    }

    /// How far the view can go from where it is (the wheel's, and autoscroll's).
    pub(super) fn reach(&self) -> Reach {
        let viewport = self.list.viewport_bounds();
        let following = self.following_end();
        // The list holds no top of its own while it follows: all of its rows, less the view.
        let all = -self.list.scroll_px_offset_for_scrollbar().y;
        let end = all + self.list_top() - viewport.size.height;
        let (above, below) = if following {
            (end, Some(px(0.)))
        } else {
            // How far the rows go on under the view, once their end is measured.
            let below = self
                .rows
                .len()
                .checked_sub(1)
                .and_then(|last| self.row_bounds(last))
                .map(|b| (b.bottom() - viewport.bottom()).max(px(0.)));
            (all, below)
        };
        Reach {
            following,
            all,
            end,
            above,
            below,
        }
    }

    /// What follows a move of the user's: the pages above asked for near the top (and below a
    /// window's end), the end followed again or let go, and the place kept once they stop.
    pub(super) fn after_scroll(&mut self, up: bool, settled: bool, cx: &mut Context<Self>) {
        // Scrolled: the offer to quote would float apart from its text.
        alpaa_ui::markdown::select::hide_offer(cx);
        let count = self.list.item_count();
        let first = self.list.logical_scroll_top().item_ix.min(count);
        if up && count > 0 && first < PREFETCH {
            self.model
                .update(cx, |m, _| m.load_older(self.id.as_deref()));
        }
        let windowed = self.windowed(cx);
        if !up && windowed && count > 0 && first + PREFETCH >= count {
            self.model
                .update(cx, |m, _| m.load_newer(self.id.as_deref()));
        }
        self.set_following(self.following_end() && !windowed, cx);
        if settled {
            self.keep_place_soon(cx);
        }
    }

    /// The view moves on its own from here (a page, the end, a message brought into view): a
    /// glide still going would carry it away.
    pub(super) fn stop_glide(&mut self) {
        self.glide = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::point;

    #[test]
    fn a_notch_glides_and_a_touchpad_moves_as_it_comes() {
        // A notch of three lines, up: it glides.
        assert_eq!(
            wheel_step(ScrollDelta::Lines(point(0., 3.))),
            Some((px(60.), true))
        );
        // A touchpad on Windows: a fraction of a line, down, moved at once.
        assert_eq!(
            wheel_step(ScrollDelta::Lines(point(0., -0.3))),
            Some((px(-6.), false))
        );
        // A touchpad elsewhere: pixels, as they come.
        assert_eq!(
            wheel_step(ScrollDelta::Pixels(point(px(1.), px(-7.5)))),
            Some((px(-7.5), false))
        );
        // Sideways: left to what scrolls sideways.
        assert_eq!(wheel_step(ScrollDelta::Lines(point(3., 0.))), None);
        assert_eq!(
            wheel_step(ScrollDelta::Pixels(point(px(-9.), px(2.)))),
            None
        );

        let t0 = Instant::now();
        let ms = |n| t0 + Duration::from_millis(n);
        let mut glide = Glide::new(px(60.), t0);
        // Most of the way early, never past it, all of it at the end.
        let (first, over) = glide.step(ms(40));
        assert!(!over && first > px(30.) && first < px(60.), "{first:?}");
        let (second, _) = glide.step(ms(80));
        assert!(second > px(0.) && second < first, "slower at the end");
        let (last, over) = glide.step(ms(200));
        assert!(over);
        assert!((first + second + last - px(60.)).abs() < px(0.01));
    }

    #[test]
    fn what_fits_never_moves_and_the_end_is_followed_again() {
        // A short conversation, or a turn whose reply fits: nothing above the end, nothing under.
        assert_eq!(moved(px(60.), px(0.), Some(px(0.)), false), Moved::Stay);
        assert_eq!(moved(px(-60.), px(0.), Some(px(0.)), false), Moved::End);
        // A few pixels above: the move stops there.
        assert_eq!(
            moved(px(60.), px(4.), Some(px(0.)), false),
            Moved::By(px(4.))
        );
        // Reading higher up: by the pixel, and down to the end, which is followed again.
        assert_eq!(
            moved(px(6.), px(900.), Some(px(300.)), false),
            Moved::By(px(6.))
        );
        assert_eq!(
            moved(px(-60.), px(900.), Some(px(300.)), false),
            Moved::By(px(-60.))
        );
        assert_eq!(moved(px(-60.), px(900.), Some(px(40.)), false), Moved::End);
        // Its end not laid out yet: far under the view.
        assert_eq!(moved(px(-60.), px(900.), None, false), Moved::By(px(-60.)));
        // A window's end: reached, never followed.
        assert_eq!(
            moved(px(-60.), px(900.), Some(px(40.)), true),
            Moved::By(px(-40.))
        );
    }

    #[test]
    fn a_notch_more_goes_on_from_where_the_glide_is() {
        let t0 = Instant::now();
        let ms = |n| t0 + Duration::from_millis(n);
        let mut glide = Glide::new(px(60.), t0);
        let (went, _) = glide.step(ms(60));
        // Turned again the same way: what was left, and the new notch.
        glide.add(px(60.), ms(60));
        let (rest, over) = glide.step(ms(300));
        assert!(over);
        assert!((went + rest - px(120.)).abs() < px(0.01));
        // Turned the other way: what was left is dropped.
        let mut glide = Glide::new(px(60.), t0);
        let (_, _) = glide.step(ms(20));
        glide.add(px(-60.), ms(20));
        let (back, _) = glide.step(ms(300));
        assert!((back + px(60.)).abs() < px(0.01));
    }
}
