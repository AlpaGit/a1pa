//! The pairing QR code, drawn (docs/MOBILE.md §4): encoded once per address, painted as runs of
//! dark modules on a light tile; and, in its place until a first click, a blurred one that
//! opens nothing (`phone_entry`).

use std::rc::Rc;

use gpui::{Bounds, Hsla, IntoElement, Styled, canvas, fill, point, px};

/// Modules of light margin around the code, as the standard asks (cameras expect it).
const QUIET: i32 = 4;

/// A QR code's dark modules, row by row, encoded once per address.
pub(crate) struct Modules {
    pub(crate) of: String,
    size: i32,
    /// Shared with each frame's paint closure, which must own what it paints (`Rc`: one
    /// thread; a copy per frame would cost more).
    dark: Rc<[bool]>,
}

impl Modules {
    pub(crate) fn encode(url: &str) -> Option<Modules> {
        let code = alpaa_engine::phone::Qr::encode(url)?;
        Some(Modules {
            // Owned: compared with the next view's address.
            of: url.to_string(),
            size: i32::try_from(code.size).ok()?,
            // Moved into the shared slice, kept until the address changes (never encoded in
            // `render`).
            dark: Rc::from(code.dark),
        })
    }
}

/// The code, painted as runs of dark modules on a light tile (light on any theme: cameras read
/// dark on light most surely).
pub(crate) fn painted(
    modules: &Modules,
    light: Hsla,
    dark: Hsla,
    corner: gpui::Pixels,
) -> impl IntoElement {
    let n = modules.size;
    // Shared into the paint closure, which outlives this frame's borrow of the page.
    let cells = Rc::clone(&modules.dark);
    canvas(
        |_, _, _| {},
        move |bounds: Bounds<gpui::Pixels>, _, window, _| {
            // The tile's own corners: a canvas paints past its element's rounding.
            window.paint_quad(fill(bounds, light).corner_radii(corner));
            // Every module the same whole number of the screen's pixels: sharp and even to a camera,
            // no light seam between two rows on a fractional scale; the code centered, what is left
            // over added to its quiet margin.
            let scale = window.scale_factor();
            let side = f32::from(bounds.size.width.min(bounds.size.height)) * scale;
            let m = (side / (n + 2 * QUIET) as f32).floor().max(1.);
            let pad = ((side - m * (n + 2 * QUIET) as f32) / 2.).floor().max(0.);
            let (ox, oy) = (
                (f32::from(bounds.origin.x) * scale).round() + pad,
                (f32::from(bounds.origin.y) * scale).round() + pad,
            );
            let edge = |o: f32, i: i32| px((o + m * i as f32).round() / scale);
            for y in 0..n {
                let row = &cells[(y * n) as usize..((y + 1) * n) as usize];
                let mut x = 0;
                while x < n {
                    if !row[x as usize] {
                        x += 1;
                        continue;
                    }
                    let start = x;
                    while x < n && row[x as usize] {
                        x += 1;
                    }
                    let at = point(edge(ox, start + QUIET), edge(oy, y + QUIET));
                    let end = point(edge(ox, x + QUIET), edge(oy, y + 1 + QUIET));
                    window.paint_quad(fill(Bounds::from_corners(at, end), dark));
                }
            }
        },
    )
    .size_full()
}

/// The shades of a code that opens nothing, blurred: what the foot shows in the code's place until
/// a first click (`phone_entry`). Its side in modules, and each module's darkness, quiet margin
/// included.
struct Blur {
    side: usize,
    shade: Vec<f32>,
}

/// Made once per process, on the first frame that shows it (a few thousand floats).
static BLUR: std::sync::LazyLock<Option<Blur>> = std::sync::LazyLock::new(|| {
    // As long as a real address, so the blur looks like the code it stands for.
    let code = Modules::encode(
        "http://192.168.1.20:24567/#v=1&k=aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa&t=aaaaaaaaaaaaaaaaaaaaaa",
    )?;
    let n = code.size as usize;
    let quiet = QUIET as usize;
    let side = n + 2 * quiet;
    // Allocated once: the modules with their margin, then two passes of a box blur, which come
    // close to a Gaussian one.
    let mut shade = vec![0f32; side * side];
    for y in 0..n {
        for x in 0..n {
            if code.dark[y * n + x] {
                shade[(y + quiet) * side + x + quiet] = 1.;
            }
        }
    }
    for _ in 0..2 {
        shade = box_blur(&shade, side, 2);
    }
    Some(Blur { side, shade })
});

/// Each value of the `side`-wide grid, averaged over the square `reach` around it.
fn box_blur(from: &[f32], side: usize, reach: usize) -> Vec<f32> {
    // A new grid: each value reads its neighbours as they were.
    let mut out = vec![0f32; from.len()];
    for y in 0..side {
        for x in 0..side {
            let (y0, y1) = (y.saturating_sub(reach), (y + reach).min(side - 1));
            let (x0, x1) = (x.saturating_sub(reach), (x + reach).min(side - 1));
            let mut sum = 0.;
            for yy in y0..=y1 {
                sum += from[yy * side + x0..=yy * side + x1].iter().sum::<f32>();
            }
            out[y * side + x] = sum / ((y1 - y0 + 1) * (x1 - x0 + 1)) as f32;
        }
    }
    out
}

/// A blurred code on a light tile: no camera reads it (it opens nothing anyway).
pub(crate) fn blurred(light: Hsla, dark: Hsla, corner: gpui::Pixels) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |bounds: Bounds<gpui::Pixels>, _, window, _| {
            window.paint_quad(fill(bounds, light).corner_radii(corner));
            let Some(blur) = BLUR.as_ref() else {
                return;
            };
            let side = f32::from(bounds.size.width.min(bounds.size.height));
            let m = side / blur.side as f32;
            // Shades in eight steps, painted as runs of one step along each row.
            let step = |v: f32| (v * 8.).round() as u8;
            for (y, row) in blur.shade.chunks(blur.side).enumerate() {
                let mut x = 0;
                while x < row.len() {
                    let level = step(row[x]);
                    let start = x;
                    while x < row.len() && step(row[x]) == level {
                        x += 1;
                    }
                    if level == 0 {
                        continue;
                    }
                    let at = point(
                        bounds.origin.x + px(m * start as f32),
                        bounds.origin.y + px(m * y as f32),
                    );
                    // A hair taller than a module: no light seam on a fractional scale.
                    let run = gpui::size(px(m * (x - start) as f32), px(m * 1.05));
                    // Opaque, between the tile's two neutrals: overlapping rows add nothing.
                    let tone = Hsla {
                        l: light.l + (dark.l - light.l) * f32::from(level) / 8. * 0.8,
                        ..dark
                    };
                    window.paint_quad(fill(Bounds::new(at, run), tone));
                }
            }
        },
    )
    .size_full()
}
