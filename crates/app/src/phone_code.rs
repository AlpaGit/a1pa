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
