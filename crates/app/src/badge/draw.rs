//! The badge's pictures, drawn for the system at the size it asks: shapes measured on a grid of 32
//! units, each pixel filled by how much of it a shape covers (from its signed distance to the
//! shape's edge), so the edges stay smooth at every size and no picture is kept in the program.
//! A disc in the badge's tone holds its count, written in strokes (the digits' own, below); a dark
//! rim, the logo's tile, keeps it apart from the logo under it and from a light taskbar alike.

use super::{Badge, Tone};

/// The three inks of the badge, as red, green and blue from 0 to 1.
pub(super) struct Inks {
    /// The rim and the count: the logo's tile.
    pub dark: [f32; 3],
    /// The disc of what ended unseen: the logo's strokes.
    pub light: [f32; 3],
    /// The disc of what waits for the user: the warning's color, as on the list's rows.
    pub warning: [f32; 3],
}

/// A point of the grid.
type P = (f32, f32);

/// The glyph after the 9 of "9+".
const PLUS: u8 = 10;

/// The badge `badge`, `side` pixels square: the system's 32-bit pixels (`0xAARRGGBB`), rows from
/// the top, alpha not premultiplied: GDI's `DrawIconEx` and WIC's `CreateBitmapFromHICON` both
/// read an icon's colors so (measured on 2026-11-18: red 255 at alpha 128 comes out 128 over
/// black, and WIC calls it `Bgra32`), whatever an example of the documentation stores.
pub(super) fn badge(badge: Badge, side: u32, inks: &Inks) -> Vec<u32> {
    // Pixels per unit of the grid.
    let scale = side as f32 / 32.0;
    let fill = match badge.tone {
        Tone::Waiting => inks.warning,
        Tone::Finished => inks.light,
    };
    let (strokes, half) = figure(badge.figure);
    // Allocated: the picture handed to the system, made once per badge for the process.
    let mut out = Vec::with_capacity((side * side) as usize);
    for y in 0..side {
        for x in 0..side {
            let p = ((x as f32 + 0.5) / scale, (y as f32 + 0.5) / scale);
            let disc = (p.0 - 16.0).hypot(p.1 - 16.0);
            let count = strokes
                .iter()
                .map(|&(a, b)| segment(p, a, b))
                .fold(f32::INFINITY, f32::min)
                - half;
            let mut px = Pixel::default();
            px.over(cover(disc - 16.0, scale), inks.dark);
            px.over(cover(disc - 14.0, scale), fill);
            px.over(cover(count, scale), inks.dark);
            out.push(px.packed());
        }
    }
    out
}

/// The strokes of `figure` on the grid, as segments, centered on the disc, and their half width:
/// one digit, or past 9 a smaller "9+".
fn figure(figure: u8) -> (Vec<(P, P)>, f32) {
    // Allocated: a few dozen segments, made once per badge drawn.
    let mut strokes = Vec::new();
    if figure < Badge::MOST {
        // One glyph of 10 by 16 units, its middle on the disc's.
        glyph(figure, (11.0, 8.0), 1.0, &mut strokes);
        (strokes, 1.75)
    } else {
        // A 9 three quarters as tall, then the plus, the pair centered.
        glyph(9, (8.25, 10.0), 0.75, &mut strokes);
        glyph(PLUS, (16.5, 10.0), 0.75, &mut strokes);
        (strokes, 1.5)
    }
}

/// The strokes of glyph `g` (a digit, or `PLUS`) drawn in a box of 10 by 16 units, its corner at
/// `at` and its size times `k`, added to `out` as segments.
fn glyph(g: u8, at: P, k: f32, out: &mut Vec<(P, P)>) {
    // Allocated: each path's points, reused from one path to the next.
    let mut path: Vec<P> = Vec::with_capacity(32);
    let mut done = |path: &mut Vec<P>| {
        let placed = |p: P| (at.0 + p.0 * k, at.1 + p.1 * k);
        out.extend(path.windows(2).map(|w| (placed(w[0]), placed(w[1]))));
        path.clear();
    };
    match g {
        0 => {
            arc(&mut path, (5.0, 5.0), (5.0, 5.0), 180.0, 360.0);
            arc(&mut path, (5.0, 11.0), (5.0, 5.0), 0.0, 180.0);
            path.push((0.0, 5.0));
        }
        1 => path.extend([(1.5, 3.5), (5.5, 0.0), (5.5, 16.0)]),
        2 => {
            arc(&mut path, (5.0, 5.0), (5.0, 5.0), 200.0, 390.0);
            path.extend([(0.0, 16.0), (10.0, 16.0)]);
        }
        3 => {
            arc(&mut path, (5.0, 3.9), (4.5, 4.1), 200.0, 450.0);
            arc(&mut path, (5.0, 12.0), (5.0, 4.0), 270.0, 520.0);
        }
        4 => path.extend([(7.5, 16.0), (7.5, 0.0), (0.0, 11.0), (10.0, 11.0)]),
        5 => {
            path.extend([(9.5, 0.0), (1.5, 0.0), (0.9, 7.7)]);
            arc(&mut path, (5.0, 10.75), (5.0, 5.25), 215.0, 520.0);
        }
        6 => {
            arc(&mut path, (5.0, 11.0), (5.0, 5.0), 0.0, 360.0);
            done(&mut path);
            arc(&mut path, (11.0, 11.0), (11.0, 11.0), 180.0, 245.0);
        }
        7 => path.extend([(0.0, 0.0), (10.0, 0.0), (3.5, 16.0)]),
        8 => {
            arc(&mut path, (5.0, 3.9), (4.2, 4.1), 0.0, 360.0);
            done(&mut path);
            arc(&mut path, (5.0, 12.0), (5.0, 4.0), 0.0, 360.0);
        }
        9 => {
            arc(&mut path, (5.0, 5.0), (5.0, 5.0), 0.0, 360.0);
            done(&mut path);
            arc(&mut path, (-1.0, 5.0), (11.0, 11.0), 0.0, 65.0);
        }
        _ => {
            path.extend([(5.0, 4.0), (5.0, 12.0)]);
            done(&mut path);
            path.extend([(1.0, 8.0), (9.0, 8.0)]);
        }
    }
    done(&mut path);
}

/// The points of an arc of the ellipse centered on `c` with radii `r`, from `from` to `to`
/// degrees (0 to the right, 90 down), added to `path`.
fn arc(path: &mut Vec<P>, c: P, r: P, from: f32, to: f32) {
    // Steps of 15 degrees at most: smooth at every size the badge is drawn.
    let steps = ((to - from).abs() / 15.0).ceil().max(1.0);
    for k in 0..=(steps as u32) {
        let a = (from + (to - from) * k as f32 / steps).to_radians();
        path.push((c.0 + r.0 * a.cos(), c.1 + r.1 * a.sin()));
    }
}

/// How much of a pixel a shape covers, from its signed distance in units of the grid.
fn cover(distance: f32, scale: f32) -> f32 {
    (0.5 - distance * scale).clamp(0.0, 1.0)
}

/// The distance from `p` to the segment from `a` to `b`.
fn segment(p: P, a: P, b: P) -> f32 {
    let (pa, ba) = ((p.0 - a.0, p.1 - a.1), (b.0 - a.0, b.1 - a.1));
    let h = ((pa.0 * ba.0 + pa.1 * ba.1) / (ba.0 * ba.0 + ba.1 * ba.1)).clamp(0.0, 1.0);
    (pa.0 - ba.0 * h).hypot(pa.1 - ba.1 * h)
}

/// A pixel being painted: its color and its opacity, not premultiplied.
#[derive(Default)]
struct Pixel {
    rgb: [f32; 3],
    alpha: f32,
}

impl Pixel {
    /// `ink` laid over it, covering `a` of it.
    fn over(&mut self, a: f32, ink: [f32; 3]) {
        let alpha = a + self.alpha * (1.0 - a);
        if alpha <= 0.0 {
            return;
        }
        for (c, i) in self.rgb.iter_mut().zip(ink) {
            *c = (i * a + *c * self.alpha * (1.0 - a)) / alpha;
        }
        self.alpha = alpha;
    }

    fn packed(&self) -> u32 {
        // In range by the clamp: 0 to 255.
        let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u32;
        byte(self.alpha) << 24
            | byte(self.rgb[0]) << 16
            | byte(self.rgb[1]) << 8
            | byte(self.rgb[2])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const INKS: Inks = Inks {
        dark: [0.0, 0.0, 0.0],
        light: [1.0, 1.0, 1.0],
        warning: [1.0, 0.5, 0.0],
    };

    /// The pixel at grid point `p` (in units of 32) of `badge` drawn `side` pixels square.
    fn at(badge: Badge, side: u32, p: P) -> u32 {
        let px = super::badge(badge, side, &INKS);
        let k = side as f32 / 32.0;
        px[(p.1 * k) as usize * side as usize + (p.0 * k) as usize]
    }

    #[test]
    fn the_count_reads_dark_on_a_disc_of_its_tone_inside_a_dark_rim() {
        let waiting = Badge {
            tone: Tone::Waiting,
            figure: 1,
        };
        let finished = Badge {
            tone: Tone::Finished,
            figure: 4,
        };
        for side in [16, 24, 48] {
            // The disc above the count, in its tone.
            assert_eq!(at(waiting, side, (16.0, 5.0)), 0xffff_8000);
            assert_eq!(at(finished, side, (16.0, 5.0)), 0xffff_ffff);
            // The stems of the 1 and the 4, dark.
            assert_eq!(at(waiting, side, (16.5, 16.0)), 0xff00_0000);
            assert_eq!(at(finished, side, (18.5, 12.0)), 0xff00_0000);
            // The rim under the disc, dark; a corner of the square, clear.
            let rim = at(waiting, side, (16.0, 31.0));
            assert_eq!(rim & 0xff_ffff, 0);
            assert!(rim >> 24 > 0xf0, "{rim:#x}");
            assert_eq!(at(finished, side, (0.5, 0.5)) >> 24, 0);
        }
    }
}
