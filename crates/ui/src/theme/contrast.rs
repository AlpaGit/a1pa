//! Contrast between colors, as WCAG measures it, for the tests of the built-in palettes (the
//! engine's own measure, `alpaa_engine::palette::contrast`, holds the palettes it makes).

use gpui::{Hsla, Rgba};

/// WCAG relative luminance of a color, taken as opaque.
pub fn luminance(color: Hsla) -> f32 {
    let rgba = color.to_rgb();
    let channel = |c: f32| {
        if c <= 0.03928 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * channel(rgba.r) + 0.7152 * channel(rgba.g) + 0.0722 * channel(rgba.b)
}

/// WCAG contrast ratio of two opaque colors, from 1 to 21.
pub fn contrast(a: Hsla, b: Hsla) -> f32 {
    let (la, lb) = (luminance(a), luminance(b));
    (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
}

/// `over` drawn on the opaque `base`, as the screen shows it.
pub fn on(base: Hsla, over: Hsla) -> Hsla {
    let (b, o) = (base.to_rgb(), over.to_rgb());
    let mix = |b: f32, o: f32| b * (1.0 - over.a) + o * over.a;
    Rgba {
        r: mix(b.r, o.r),
        g: mix(b.g, o.g),
        b: mix(b.b, o.b),
        a: 1.0,
    }
    .into()
}
