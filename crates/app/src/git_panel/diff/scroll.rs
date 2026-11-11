//! Moving through a file's lines: the wheel and the touchpad by the pixel, a notch gliding as in
//! the thread (`thread::wheel`), a sideways turn left to the list (a long line); the keys by a
//! line, a page, to either end, and sideways.

use std::time::Instant;

use alpaa_ui::{ActiveTheme, TextSize, space};
use gpui::{
    Context, DispatchPhase, Hitbox, HitboxBehavior, IntoElement, Pixels, Point, ScrollHandle,
    ScrollWheelEvent, Styled, Window, canvas, point, px,
};

use super::DiffView;
use crate::thread::{Glide, TOUCHPAD_GAP, wheel_step};

/// How far Left and Right move the lines sideways: a few characters.
const SIDEWAYS: Pixels = space::S16;

impl DiffView {
    /// The list's own scroll (a handle shared with it).
    fn base(&self) -> ScrollHandle {
        self.scroll.0.borrow().base_handle.clone()
    }

    /// How far the lines are scrolled down (negative or zero).
    pub(super) fn offset_y(&self) -> Pixels {
        self.base().offset().y
    }

    /// The lines from their top, at their left.
    pub(super) fn scroll_home(&self) {
        self.base().set_offset(Point::default());
    }

    /// Moves the lines `dx` right and `dy` down (negative: the other way), never past an end.
    fn scroll_by(&mut self, dx: Pixels, dy: Pixels, cx: &mut Context<Self>) {
        let base = self.base();
        let (at, max) = (base.offset(), base.max_offset());
        let to = point(
            (at.x - dx).clamp(-max.width, px(0.)),
            (at.y - dy).clamp(-max.height, px(0.)),
        );
        if to != at {
            base.set_offset(to);
            cx.notify();
        }
    }

    /// Page Up and Page Down: most of a view at a time.
    pub fn page(&mut self, up: bool, cx: &mut Context<Self>) {
        self.glide = None;
        let page = self.base().bounds().size.height * 0.9;
        self.scroll_by(px(0.), if up { -page } else { page }, cx);
    }

    /// Up and Down: a line at a time.
    pub fn line(&mut self, up: bool, cx: &mut Context<Self>) {
        self.glide = None;
        let line = TextSize::Sm.line_height();
        self.scroll_by(px(0.), if up { -line } else { line }, cx);
    }

    /// Left and Right: a long line read sideways.
    pub fn sideways(&mut self, left: bool, cx: &mut Context<Self>) {
        self.scroll_by(if left { -SIDEWAYS } else { SIDEWAYS }, px(0.), cx);
    }

    /// Home and End: the first lines, or the last.
    pub fn jump(&mut self, end: bool, cx: &mut Context<Self>) {
        self.glide = None;
        let base = self.base();
        let x = base.offset().x;
        base.set_offset(point(
            x,
            if end {
                -base.max_offset().height
            } else {
                px(0.)
            },
        ));
        cx.notify();
    }

    /// Takes the wheel over the lines before the list does (it jumps a whole notch at once): a
    /// hitbox the size of the lines, and a listener of the capture phase that keeps the turns it
    /// uses. A sideways turn goes on to the list.
    pub(super) fn wheel_taker(&self, cx: &Context<Self>) -> impl IntoElement {
        let this = cx.entity().downgrade();
        canvas(
            |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
            move |_, hitbox: Hitbox, window, _| {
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

    /// A turn of the wheel: a precise step moves the lines now, a notch glides (at once under
    /// "reduce motion"). Whether the turn was kept (not a sideways one), and whether a glide
    /// starts.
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
            // The wheel turned up (positive) moves the lines down.
            self.scroll_by(px(0.), -(distance + left), cx);
            return (true, false);
        }
        match self.glide.as_mut() {
            Some(glide) => {
                glide.add(distance, now);
                (true, false)
            }
            None => {
                self.glide = Some(Glide::new(distance, now));
                (true, true)
            }
        }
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
        self.scroll_by(px(0.), -step, cx);
        !over
    }
}

/// The glide's next step, at the start of the next frame (never from `render`), and the one after
/// it until the glide is over.
fn glide_next(this: gpui::WeakEntity<DiffView>, window: &mut Window) {
    window.on_next_frame(move |window, cx| {
        let goes_on = this
            .update(cx, |this, cx| this.glide_frame(cx))
            .unwrap_or(false);
        if goes_on {
            glide_next(this, window);
        }
    });
}
