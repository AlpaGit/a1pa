//! A curve of the meter, drawn in quads: a column of the screen at a time, each as wide as the
//! line stays level. Not a path of GPUI's: 0.2.2 clears and resolves a texture of the window's
//! size, four samples a pixel, at every frame that holds one, and this curve is in every frame
//! the window draws. Nothing is allocated here: the scene keeps its own buffers.

use alpaa_engine::machine::meter::{KEPT, Of};
use alpaa_ui::{ActiveTheme, size};
use gpui::{
    App, Bounds, Element, ElementId, Entity, GlobalElementId, Hsla, InspectorElementId,
    IntoElement, LayoutId, Pixels, Style, Window, fill, linear_color_stop, linear_gradient, point,
    px, relative,
};

use super::{FRAMES, MachineMeter};

/// How much of the curve's color is under it: a very light fill, a little more once it is said.
const FILL: f32 = 0.10;
const FILL_PRESSED: f32 = 0.16;
/// The heights of the line are kept to a quarter of a pixel, which no eye tells: a machine at
/// rest then draws a few long level runs.
const FINE: f32 = 4.;

/// How many of the screen's pixels a sample moves the curve by, in a drawing `width` of them
/// wide: whole pixels, so that the curve slides as it is, and few enough samples fill it.
pub(super) fn step(width: u32) -> u32 {
    // Two samples are out of view, on either side.
    width.div_ceil(KEPT as u32 - 2).max(1)
}

/// In how many frames a sample slides in: about a pixel of the theme each, whatever the screen's.
/// More would draw the whole window again for what no one sees move.
fn hops(step: u32, scale: f32) -> u32 {
    // A few pixels: exact, and at least 1.
    ((step as f32 / scale).round() as u32).clamp(1, FRAMES.min(step))
}

/// Some columns of the drawing where the line is a segment, in the screen's pixels: from `y0`
/// at their left to `y1` at their right. Level over several columns, or one column.
// Copy: four numbers.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Run {
    pub x: u32,
    pub width: u32,
    pub y0: f32,
    pub y1: f32,
}

/// The line over `width` columns, from left to right. `at` gives the height of the sample taken
/// so many samples ago; the latest is `entered` pixels in, of the `step` it takes. Between two
/// samples the line bends without ever passing either (a monotone cubic). Where a sample is
/// missing there is no line.
pub(super) fn runs(
    width: u32,
    step: u32,
    entered: u32,
    at: impl Fn(usize) -> Option<f32>,
    mut out: impl FnMut(Run),
) {
    let line = |edge: u32| -> Option<f32> {
        // How many samples ago the line was here: exact, both are small whole numbers.
        let back = width + step - entered.min(step) - edge;
        let ago = (back / step) as usize;
        let t = (back % step) as f32 / step as f32;
        let new = at(ago)?;
        if t == 0. {
            return Some(fine(new));
        }
        let old = at(ago + 1)?;
        let newer = ago.checked_sub(1).and_then(&at);
        let mid = old - new;
        let from = tangent(newer.map(|n| new - n), mid);
        let to = tangent(at(ago + 2).map(|o| o - old), mid);
        let (t2, t3) = (t * t, t * t * t);
        let y = (2. * t3 - 3. * t2 + 1.) * new
            + (t3 - 2. * t2 + t) * from
            + (3. * t2 - 2. * t3) * old
            + (t3 - t2) * to;
        Some(fine(y))
    };
    let mut open: Option<Run> = None;
    let mut left = line(0);
    for x in 0..width {
        let right = line(x + 1);
        let column = left.zip(right).map(|(y0, y1)| Run {
            x,
            width: 1,
            y0,
            y1,
        });
        left = right;
        match (&mut open, column) {
            (Some(run), Some(c)) if run.y0 == run.y1 && c.y0 == run.y0 && c.y1 == run.y0 => {
                run.width += 1;
            }
            _ => {
                if let Some(run) = std::mem::replace(&mut open, column) {
                    out(run);
                }
            }
        }
    }
    if let Some(run) = open {
        out(run);
    }
}

fn fine(y: f32) -> f32 {
    (y * FINE).round() / FINE
}

/// The slope at a sample between the segments on its two sides (none on one: the other's): level
/// at a peak or a hollow, else their harmonic mean, so that the curve never passes a sample.
fn tangent(beside: Option<f32>, own: f32) -> f32 {
    match beside {
        None => own,
        Some(beside) if beside * own <= 0. => 0.,
        Some(beside) => 2. * beside * own / (beside + own),
    }
}

/// The drawing of one curve, as wide as its place.
pub(super) struct Curve {
    pub meter: Entity<MachineMeter>,
    pub of: Of,
}

impl IntoElement for Curve {
    type Element = Self;

    fn into_element(self) -> Self {
        self
    }
}

impl Element for Curve {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        style.size.height = size::SPARK.into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut Window,
        _: &mut App,
    ) {
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let scale = window.scale_factor();
        let place = Place::new(bounds, scale);
        let view = self.meter.read(cx);
        let step = step(place.width);
        view.hops.set(hops(step, scale));
        let theme = cx.theme();
        let colors = Colors {
            line: theme.signature_or(theme.text_faint),
            fill: match view.meter.pressed(self.of) {
                true => FILL_PRESSED,
                false => FILL,
            },
            ground: theme.bg_active,
        };
        let thick = f32::from(size::SPARK_LINE) * scale;
        // The line's middle stays half its thickness inside, at 0 and at 100 %.
        let room = place.height as f32 - thick;
        let at = |ago: usize| {
            let share = view.meter.ago(self.of, ago)?.fraction();
            Some(thick / 2. + (1. - share) * room)
        };
        let entered = view.entered(step);
        // One layer: its quads share an order, none is looked up against the others.
        window.paint_layer(bounds, |window| {
            // Where the line has been drawn up to: before it, and in a hole, the ground alone.
            let mut done = 0;
            runs(place.width, step, entered, at, |run| {
                place.ground(done, run.x, colors.ground, window);
                done = run.x + run.width;
                place.run(run, thick, &colors, window);
            });
            place.ground(done, place.width, colors.ground, window);
        });
    }
}

struct Colors {
    line: Hsla,
    /// The fill's share of the line's color.
    fill: f32,
    ground: Hsla,
}

/// The drawing's place on whole pixels of the screen.
struct Place {
    left: f32,
    top: f32,
    width: u32,
    height: u32,
    scale: f32,
}

impl Place {
    fn new(bounds: Bounds<Pixels>, scale: f32) -> Place {
        let whole = |p: Pixels| (f32::from(p) * scale).round();
        let (left, top) = (whole(bounds.left()), whole(bounds.top()));
        Place {
            left,
            top,
            // At least 0, a few hundred: a float keeps them exact, the cast too.
            width: (whole(bounds.right()) - left).max(0.) as u32,
            height: (whole(bounds.bottom()) - top).max(0.) as u32,
            scale,
        }
    }

    /// A box of the drawing, given in the screen's pixels.
    fn at(&self, x: u32, width: u32, top: f32, bottom: f32) -> Bounds<Pixels> {
        let k = 1. / self.scale;
        Bounds::new(
            point(px((self.left + x as f32) * k), px((self.top + top) * k)),
            gpui::size(px(width as f32 * k), px((bottom - top) * k)),
        )
    }

    /// The ground from column `from` to `to`, where there is no line: a hairline.
    fn ground(&self, from: u32, to: u32, color: Hsla, window: &mut Window) {
        if to > from {
            let bottom = self.height as f32;
            let line = f32::from(size::HAIRLINE) * self.scale;
            window.paint_quad(fill(
                self.at(from, to - from, (bottom - line).round(), bottom),
                color,
            ));
        }
    }

    /// The fill, then the line over it: its two edges are ramps as tall as they climb over the
    /// column and a pixel more, which is what an edge covers of the pixels it crosses.
    fn run(&self, run: Run, thick: f32, colors: &Colors, window: &mut Window) {
        let clear = Hsla {
            a: 0.,
            ..colors.line
        };
        let middle = (run.y0 + run.y1) / 2.;
        let climb = (run.y1 - run.y0).abs();
        window.paint_quad(fill(
            self.at(run.x, run.width, middle.round(), self.height as f32),
            colors.line.opacity(colors.fill),
        ));
        let half = thick / 2. * climb.hypot(1.);
        let ramp = (climb + 1.).min(half * 2.);
        let (top, bottom) = (middle - half, middle + half);
        let mut edge = |from: f32, to: f32, a: Hsla, b: Hsla| {
            window.paint_quad(fill(
                self.at(run.x, run.width, from, to),
                linear_gradient(180., linear_color_stop(a, 0.), linear_color_stop(b, 1.)),
            ));
        };
        edge(top - ramp / 2., top + ramp / 2., clear, colors.line);
        edge(bottom - ramp / 2., bottom + ramp / 2., colors.line, clear);
        if bottom - top > ramp {
            window.paint_quad(fill(
                self.at(run.x, run.width, top + ramp / 2., bottom - ramp / 2.),
                colors.line,
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn drawn(width: u32, step: u32, entered: u32, samples: &[Option<f32>]) -> Vec<Run> {
        let mut out = Vec::new();
        runs(
            width,
            step,
            entered,
            |ago| samples.get(ago).copied().flatten(),
            |r| out.push(r),
        );
        out
    }

    /// The samples kept fill a drawing of any width, by whole pixels.
    #[test]
    fn the_samples_kept_fill_any_width() {
        for width in 1..=900 {
            let step = step(width);
            assert!((width + step).div_ceil(step) < KEPT as u32, "{width}");
        }
        assert_eq!((step(72), step(104), step(212)), (2, 2, 4));
    }

    /// A sample slides by about a pixel of the theme at a time, on any screen.
    #[test]
    fn a_sample_slides_a_pixel_of_the_theme_at_a_time() {
        assert_eq!((hops(2, 1.), hops(3, 1.5), hops(4, 2.)), (2, 2, 2));
        assert_eq!((hops(1, 1.), hops(1, 2.), hops(8, 1.)), (1, 1, FRAMES));
    }

    /// A level line is one run, whatever slides; a missing sample leaves a hole.
    #[test]
    fn a_level_line_is_one_run_and_a_missing_sample_a_hole() {
        let level = [Some(5.); 12];
        for entered in 0..=3 {
            let runs = drawn(30, 3, entered, &level);
            assert_eq!(runs.len(), 1);
            assert_eq!((runs[0].x, runs[0].width), (0, 30));
        }
        let mut holed = level;
        holed[4] = None;
        let runs = drawn(30, 3, 3, &holed);
        // The sample 4 ago was 12 pixels from the right: no line from the one before to the next.
        let places: Vec<(u32, u32)> = runs.iter().map(|r| (r.x, r.width)).collect();
        assert_eq!(places, [(0, 15), (21, 9)]);
    }

    /// The line passes by every sample, never beyond the ones around it, and slides as it is.
    #[test]
    fn the_line_keeps_between_its_samples_and_slides_as_it_is() {
        let samples = [2., 18., 3., 3., 11., 19., 0., 7., 7., 7., 7., 7.].map(Some);
        let heights = |entered: u32| {
            let mut heights = Vec::new();
            for r in drawn(24, 4, entered, &samples) {
                heights.extend(std::iter::repeat_n((r.y0, r.y1), r.width as usize));
            }
            heights
        };
        let still = heights(4);
        assert_eq!(still.len(), 24);
        assert_eq!(still[23].1, 2.);
        assert_eq!(still[20].0, 18.);
        for (k, (y0, y1)) in still.iter().enumerate() {
            let ago = 5 - k / 4;
            let (a, b) = (samples[ago].unwrap(), samples[ago + 1].unwrap());
            for y in [y0, y1] {
                assert!(*y >= a.min(b) && *y <= a.max(b), "{y} at {k}");
            }
        }
        // A pixel less in: everything a pixel further right.
        assert_eq!(heights(3)[1..], still[..23]);
    }
}
