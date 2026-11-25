//! What autoscroll does with the pointer: the speed for how far it is from where the middle
//! button went down, the whole pixels each frame moves, and when the mode ends. Pure: no window,
//! no clock (the time between two frames comes in). Its small types are copied (a byte or a
//! few floats, no heap): handed by value between the listeners, the frame step and the marker.

/// Around the origin, the pointer moves nothing (logical pixels, each way).
pub(crate) const DEAD_ZONE: f32 = 16.;
/// How fast past the dead zone: the speed grows with the square of the distance past it, so a
/// pointer just outside it crawls (3 px a second 4 px out, 80 px a second 20 px out) and one at a
/// window's edge crosses a long conversation in a few seconds (32,000 px a second 400 px out).
const GAIN: f32 = 0.2;
/// The fastest it goes, in logical pixels a second (reached 490 px past the dead zone).
const TOP_SPEED: f32 = 48_000.;
/// A frame later than this (a stall) moves as far as this one would: the view never jumps.
const LONGEST_FRAME: f32 = 0.05;

/// Pixels a second toward the area's end (negative: toward its start), for a pointer `dy`
/// logical pixels below the origin (above it when negative).
pub(crate) fn speed(dy: f32) -> f32 {
    let past = dy.abs() - DEAD_ZONE;
    if past <= 0. {
        return 0.;
    }
    (GAIN * past * past).min(TOP_SPEED).copysign(dy)
}

/// How fast a drag past an area's edge scrolls it: past the edge by `past` logical pixels
/// (negative above the top), the speed grows with the distance and then with its square, so a
/// pointer just out reads along (120 px a second 10 px out) and one far out runs (6,000 px a
/// second 150 px out). No dead zone: the edge is where it starts.
const EDGE_GAIN: f32 = 10.;
const EDGE_SQUARE: f32 = 0.2;

pub(crate) fn edge_speed(past: f32) -> f32 {
    let d = past.abs();
    (EDGE_GAIN * d + EDGE_SQUARE * d * d)
        .min(TOP_SPEED)
        .copysign(past)
}

/// The way the pointer points, for the cursor and the marker: nowhere inside the dead zone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Heading {
    Still,
    Up,
    Down,
}

pub(crate) fn heading(dy: f32) -> Heading {
    match speed(dy) {
        v if v > 0. => Heading::Down,
        v if v < 0. => Heading::Up,
        _ => Heading::Still,
    }
}

/// The distance travelled frame after frame: whole device pixels only, so the text never sits
/// between two (it is drawn on whole pixels, the boxes around it would not be), what is left of
/// a frame carried to the next.
#[derive(Debug, Default)]
pub(crate) struct Travel {
    carry: f32,
}

impl Travel {
    /// Logical pixels to move toward the end (negative: toward the start) for a frame `dt`
    /// seconds after the last one, the pointer `dy` below the origin, `scale` device pixels to a
    /// logical one.
    pub(crate) fn step(&mut self, dy: f32, dt: f32, scale: f32) -> f32 {
        self.advance(speed(dy), dt, scale)
    }

    /// The same at `v` logical pixels a second (negative: toward the start).
    pub(crate) fn advance(&mut self, v: f32, dt: f32, scale: f32) -> f32 {
        if v == 0. || scale <= 0. {
            self.carry = 0.;
            return 0.;
        }
        let want = self.carry + v * dt.clamp(0., LONGEST_FRAME);
        let device = want * scale;
        // A hair over: a frame worth exactly two device pixels is not cut down to one by the
        // rounding of the product.
        let whole = (device + 1e-3_f32.copysign(device)).trunc() / scale;
        self.carry = want - whole;
        whole
    }
}

/// How the mode is held.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Mode {
    /// The middle button still down; `away`: the pointer left the dead zone since the press.
    Held { away: bool },
    /// Let go before leaving the dead zone (a quick click): on until the next press, key or
    /// turn of the wheel.
    Free,
}

/// What reaches autoscroll while it runs.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Input {
    /// The pointer, this far from the origin.
    Moved { dx: f32, dy: f32 },
    /// A button let go.
    Released { middle: bool },
    /// Any button pressed.
    Pressed,
    /// A key pressed.
    Key { escape: bool },
    /// A turn of the wheel.
    Wheel,
}

/// What an input does: whether autoscroll ends, and whether the input stops there (nothing else
/// in the window hears it).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Answer {
    pub(crate) ends: bool,
    pub(crate) kept: bool,
}

const GOES_ON: Answer = Answer {
    ends: false,
    kept: false,
};

impl Mode {
    pub(crate) fn hear(&mut self, input: Input) -> Answer {
        match input {
            // The pointer drives the scroll alone: nothing under it lights up or opens a card.
            Input::Moved { dx, dy } => {
                if let Mode::Held { away } = self
                    && dx.hypot(dy) > DEAD_ZONE
                {
                    *away = true;
                }
                Answer {
                    ends: false,
                    kept: true,
                }
            }
            // The press's own release is heard by what heard the press (a text resets its click).
            Input::Released { middle: true } => match *self {
                Mode::Held { away: false } => {
                    *self = Mode::Free;
                    GOES_ON
                }
                Mode::Held { away: true } => Answer {
                    ends: true,
                    kept: false,
                },
                Mode::Free => GOES_ON,
            },
            Input::Released { middle: false } => GOES_ON,
            // The click that ends it clicks nothing.
            Input::Pressed => Answer {
                ends: true,
                kept: true,
            },
            // Escape ends it and goes no further (it would stop a reply); any other key is typed.
            Input::Key { escape } => Answer {
                ends: true,
                kept: escape,
            },
            // The wheel ends it and scrolls as it always does.
            Input::Wheel => Answer {
                ends: true,
                kept: false,
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_quick_click_keeps_the_mode_until_the_next_press() {
        let mut mode = Mode::Held { away: false };
        // A small wobble inside the dead zone, then the button let go.
        mode.hear(Input::Moved { dx: 6., dy: -9. });
        assert_eq!(mode.hear(Input::Released { middle: true }), GOES_ON);
        assert_eq!(mode, Mode::Free);
        // Moving far, then a click anywhere: it ends, and the click goes nowhere.
        mode.hear(Input::Moved { dx: 0., dy: 300. });
        assert_eq!(mode, Mode::Free);
        assert_eq!(
            mode.hear(Input::Pressed),
            Answer {
                ends: true,
                kept: true
            }
        );
    }

    #[test]
    fn a_press_dragged_past_the_dead_zone_ends_on_release() {
        let mut mode = Mode::Held { away: false };
        mode.hear(Input::Moved { dx: 12., dy: 12. });
        assert_eq!(mode, Mode::Held { away: true });
        // Back near the origin: it was dragged all the same.
        mode.hear(Input::Moved { dx: 0., dy: 2. });
        assert_eq!(
            mode.hear(Input::Released { middle: true }),
            Answer {
                ends: true,
                kept: false
            }
        );
        // Another button let go while held changes nothing.
        let mut held = Mode::Held { away: true };
        assert_eq!(held.hear(Input::Released { middle: false }), GOES_ON);
    }

    #[test]
    fn keys_and_the_wheel_end_it_and_only_escape_stops_there() {
        for mut mode in [Mode::Held { away: false }, Mode::Free] {
            assert_eq!(
                mode.hear(Input::Key { escape: true }),
                Answer {
                    ends: true,
                    kept: true
                }
            );
            assert_eq!(
                mode.hear(Input::Key { escape: false }),
                Answer {
                    ends: true,
                    kept: false
                }
            );
            assert_eq!(
                mode.hear(Input::Wheel),
                Answer {
                    ends: true,
                    kept: false
                }
            );
        }
    }

    #[test]
    fn speed_is_still_in_the_dead_zone_then_grows_faster_than_the_distance() {
        assert_eq!(speed(0.), 0.);
        assert_eq!(speed(-DEAD_ZONE), 0.);
        assert_eq!(heading(10.), Heading::Still);
        // Below the origin: toward the end; above: toward the start, as fast.
        assert!(speed(40.) > 0.);
        assert_eq!(speed(-40.), -speed(40.));
        assert_eq!(heading(-40.), Heading::Up);
        // Slow near the zone, twice as far past it four times as fast.
        assert!(speed(DEAD_ZONE + 4.) < 5.);
        assert!((speed(DEAD_ZONE + 200.) / speed(DEAD_ZONE + 100.) - 4.).abs() < 0.01);
        // A window's edge crosses a long conversation in a few seconds, and never faster than
        // the top speed.
        assert!(speed(DEAD_ZONE + 400.) * 4. > 100_000.);
        assert_eq!(speed(5_000.), TOP_SPEED);
    }

    #[test]
    fn past_an_edge_it_reads_along_close_and_runs_far() {
        // On the edge nothing moves; below the bottom toward the end, above the top toward the
        // start, as fast.
        assert_eq!(edge_speed(0.), 0.);
        assert!(edge_speed(10.) > 0.);
        assert_eq!(edge_speed(-10.), -edge_speed(10.));
        // A few lines a second just out, thousands of pixels a second far out, never past the
        // top speed.
        assert!((100. ..200.).contains(&edge_speed(10.)));
        assert!(edge_speed(150.) > 5_000.);
        assert_eq!(edge_speed(-10_000.), -TOP_SPEED);
    }

    #[test]
    fn travel_moves_whole_device_pixels_and_carries_the_rest() {
        let mut travel = Travel::default();
        // 80 px a second at 60 frames a second and a scale of 1.5: 2 device pixels a frame.
        let dy = DEAD_ZONE + 20.;
        let frame = 1. / 60.;
        let mut moved = 0.;
        for _ in 0..60 {
            let step = travel.step(dy, frame, 1.5);
            let device = step * 1.5;
            assert!((device - device.round()).abs() < 1e-3, "{step}");
            assert!(device.round() == 2., "{step}");
            moved += step;
        }
        // A second's worth, within a device pixel.
        assert!((moved - speed(dy)).abs() <= 1. / 1.5, "{moved}");
        // Back in the dead zone: nothing moves, nothing is carried.
        assert_eq!(travel.step(3., frame, 1.5), 0.);
        // A stall moves as far as one long frame, never the whole wait.
        assert!(travel.step(-dy, 2., 1.) >= -speed(dy).abs() * LONGEST_FRAME - 1.);
    }
}
