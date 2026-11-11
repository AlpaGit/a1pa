//! Contrast between colors, as WCAG measures it, and colors moved just enough to read: the
//! engine's one measure (a palette of one's own, `own`, and the signature fitted to a palette).

use super::Rgba;

/// WCAG relative luminance of a color, taken as opaque.
pub fn luminance(color: Rgba) -> f32 {
    let channel = |c: u8| {
        let c = c as f32 / 255.0;
        if c <= 0.03928 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * channel(color.red()) + 0.7152 * channel(color.green()) + 0.0722 * channel(color.blue())
}

/// WCAG contrast ratio of two opaque colors, from 1 to 21.
pub fn contrast(a: Rgba, b: Rgba) -> f32 {
    ratio(luminance(a), luminance(b))
}

fn ratio(a: f32, b: f32) -> f32 {
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// A color by its hue, saturation and lightness, each from 0 to 1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hsl {
    pub h: f32,
    pub s: f32,
    pub l: f32,
}

impl Hsl {
    pub fn of(color: Rgba) -> Hsl {
        let (r, g, b) = (
            color.red() as f32 / 255.0,
            color.green() as f32 / 255.0,
            color.blue() as f32 / 255.0,
        );
        let (max, min) = (r.max(g).max(b), r.min(g).min(b));
        let l = (max + min) / 2.0;
        if max == min {
            return Hsl { h: 0.0, s: 0.0, l };
        }
        let d = max - min;
        let s = if l > 0.5 {
            d / (2.0 - max - min)
        } else {
            d / (max + min)
        };
        let h = if max == r {
            (g - b) / d + if g < b { 6.0 } else { 0.0 }
        } else if max == g {
            (b - r) / d + 2.0
        } else {
            (r - g) / d + 4.0
        };
        Hsl { h: h / 6.0, s, l }
    }

    /// The opaque color, each channel rounded to its byte.
    pub fn rgba(self) -> Rgba {
        let Hsl { h, s, l } = self;
        let byte = |c: f32| (c.clamp(0.0, 1.0) * 255.0).round() as u8;
        if s == 0.0 {
            let v = byte(l);
            return Rgba(u32::from_be_bytes([v, v, v, 0xff]));
        }
        let q = if l < 0.5 {
            l * (1.0 + s)
        } else {
            l + s - l * s
        };
        let p = 2.0 * l - q;
        let channel = |t: f32| {
            let t = t.rem_euclid(1.0);
            if t < 1.0 / 6.0 {
                p + (q - p) * 6.0 * t
            } else if t < 0.5 {
                q
            } else if t < 2.0 / 3.0 {
                p + (q - p) * (2.0 / 3.0 - t) * 6.0
            } else {
                p
            }
        };
        Rgba(u32::from_be_bytes([
            byte(channel(h + 1.0 / 3.0)),
            byte(channel(h)),
            byte(channel(h - 1.0 / 3.0)),
            0xff,
        ]))
    }
}

/// `color` with its lightness moved, towards white (`lighter`) or black, until it reads at
/// `ratio` at least on each of `against` (opaque); its hue and saturation kept. White or black
/// when no lightness reaches it.
pub fn readable(color: Rgba, against: &[Rgba], ratio_at_least: f32, lighter: bool) -> Rgba {
    // The surfaces' luminances, measured once for every step below: a few numbers.
    let under: Vec<f32> = against.iter().map(|c| luminance(*c)).collect();
    let reads = |c: Rgba| {
        let l = luminance(c);
        under.iter().all(|u| ratio(l, *u) >= ratio_at_least)
    };
    let mut hsl = Hsl::of(Rgba(color.0 | 0xff));
    let mut c = hsl.rgba();
    // Steps of half a percent of lightness: two hundred at most, a few in the common case.
    while !reads(c) {
        let l = if lighter {
            hsl.l + 0.005
        } else {
            hsl.l - 0.005
        };
        if !(0.0..=1.0).contains(&l) {
            return Hsl {
                l: if lighter { 1.0 } else { 0.0 },
                ..hsl
            }
            .rgba();
        }
        hsl.l = l;
        c = hsl.rgba();
    }
    c
}

/// Whether a palette on this background is dark: where white text reads better than black.
pub fn is_dark(background: Rgba) -> bool {
    luminance(background) < 0.179
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The measures WCAG gives: black on white at 21, a color on itself at 1, and the
    /// lightness of a color moved without its hue.
    #[test]
    fn contrast_reads_as_wcag_measures_it() {
        let (black, white) = (Rgba(0x000000ff), Rgba(0xffffffff));
        assert!((contrast(black, white) - 21.0).abs() < 0.01);
        assert!((contrast(Rgba(0x767676ff), white) - 4.54).abs() < 0.01);
        let blue = Rgba(0x346bf1ff);
        let moved = readable(blue, &[Rgba(0x0a0a0aff)], 7.0, true);
        assert!(contrast(moved, Rgba(0x0a0a0aff)) >= 7.0);
        assert!(
            (Hsl::of(moved).h - Hsl::of(blue).h).abs() < 0.01,
            "its hue kept"
        );
        assert_eq!(
            Hsl::of(blue).rgba(),
            blue,
            "a color goes through its lightness unchanged"
        );
        assert!(is_dark(Rgba(0x2e3440ff)) && !is_dark(Rgba(0xfdf6e3ff)));
    }
}
