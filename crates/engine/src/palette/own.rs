//! A palette made from two colors of the user's, a background and an accent ("Personnalisé" in
//! the settings), for the window, which paints it through its theme, and the terminal, through
//! its roles (the phone keeps the built-in ones). It keeps the promises of the built-in
//! palettes: the text at 7:1 at least on every surface (as it is, hovered, selected), the muted
//! and the faint text at 4.5:1 there and a step of 1.5 apart from each other and from the text;
//! the accent at 4.5:1 (a link is text in it) with its own text at 4.5:1 on it; the states at
//! 4.5:1 on every surface, the colors of code on the code's background and the window's (as the
//! built-in ones); the focus ring at 3:1; the first step of a quantity at 2:1.
//!
//! The surfaces and the overlays sit as far from the background, in contrast, as the built-in
//! palette's sit from its own, drawn closer together only where the three levels of text need
//! the room; the background is kept as given wherever they then fit (most common dark and
//! light backgrounds do, `a_common_background_is_kept_as_given`), and moved to the nearest
//! lightness, darker or lighter, where they fit (a background near the middle), which
//! `Own::moved` says.

use super::contrast::{Hsl, contrast, is_dark, readable};
use super::{Code, DARK, LIGHT, Palette, Rgba};

/// The two colors a theme of one's own starts from, before the user gives any: a deep
/// blue-gray background and a light blue accent, as `0xrrggbb`.
pub const FIRST: (u32, u32) = (0x1e1e2e, 0x89b4fa);

/// The step between the three levels of text.
const APART: f32 = 1.5;

/// How much of the built-in steps between surfaces is kept, tried in turn: all of them, then
/// closer and closer, never flat.
const SQUEEZES: [f32; 5] = [1.0, 0.8, 0.6, 0.45, 0.3];

/// A palette of one's own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Own {
    pub dark: bool,
    pub palette: Palette,
    /// The background had to move for the text to read: `palette.bg_app` is not the color given.
    pub moved: bool,
}

/// The palette of `background` and `accent` (each `0xrrggbb`); the one made last is kept, so
/// that the views that read it again (the signature's swatches) find it at once.
pub fn own(background: u32, accent: u32) -> Own {
    static LAST: std::sync::Mutex<Option<((u32, u32), Own)>> = std::sync::Mutex::new(None);
    let asked = (background & 0xff_ffff, accent & 0xff_ffff);
    if let Ok(last) = LAST.lock()
        && let Some((colors, own)) = *last
        && colors == asked
    {
        return own;
    }
    let made = make(asked.0, asked.1);
    if let Ok(mut last) = LAST.lock() {
        *last = Some((asked, made));
    }
    made
}

fn make(background: u32, accent: u32) -> Own {
    let given = Rgba((background << 8) | 0xff);
    let accent = Rgba((accent << 8) | 0xff);
    // The palette on `bg`, dark or light as `bg` is, if its text fits.
    let fits = |bg: Rgba| {
        let dark = is_dark(bg);
        let base = if dark { &DARK } else { &LIGHT };
        SQUEEZES
            .iter()
            .find_map(|squeeze| attempt(bg, accent, dark, base, *squeeze))
            .map(|palette| (dark, palette))
    };
    if let Some((dark, palette)) = fits(given) {
        return Own {
            dark,
            palette,
            moved: false,
        };
    }
    // The nearest lightness where it fits, a step of one percent at a time, the side the
    // background leans to first at a like distance: a hundred steps each way at most.
    let leans_dark = is_dark(given);
    let hsl = Hsl::of(given);
    for k in 1..=100 {
        let d = k as f32 * 0.01;
        for step in if leans_dark { [-d, d] } else { [d, -d] } {
            let l = hsl.l + step;
            if !(0.0..=1.0).contains(&l) {
                continue;
            }
            if let Some((dark, palette)) = fits(Hsl { l, ..hsl }.rgba()) {
                return Own {
                    dark,
                    palette,
                    moved: true,
                };
            }
        }
    }
    // Not reached (pure black or white leaves the three levels room to spare): said, and the
    // built-in palette of the same appearance drawn instead.
    tracing::warn!("a theme of one's own did not fit its text: the built-in palette is drawn");
    Own {
        dark: leans_dark,
        palette: if leans_dark { DARK } else { LIGHT },
        moved: true,
    }
}

/// The palette on `bg`, with `squeeze` of the built-in steps, if its three levels of text fit.
fn attempt(bg: Rgba, accent: Rgba, dark: bool, base: &Palette, squeeze: f32) -> Option<Palette> {
    let lighter = dark;
    let hsl = Hsl::of(bg);
    // Away from the background by the built-in step of `of` from its own, squeezed: a little
    // less saturated, as the built-in steps are neutral.
    let quiet = Hsl {
        s: hsl.s * 0.8,
        ..hsl
    }
    .rgba();
    let away = |of: Rgba, towards_light: bool| {
        let step = contrast(of, base.bg_app).powf(squeeze);
        readable(quiet, &[bg], step, towards_light)
    };
    let sidebar = away(base.bg_sidebar, lighter);
    let surface = away(base.bg_surface, lighter);
    let code = away(base.code_bg, lighter);
    // Raised above the page: lighter in both appearances (white on white stays white).
    let raised = if dark {
        away(base.bg_raised, true)
    } else {
        readable(quiet, &[bg], 1.04_f32.powf(squeeze), true)
    };
    let fade = |overlay: Rgba| {
        let alpha = (overlay.alpha() as f32 * squeeze).round() as u32;
        Rgba((overlay.0 & !0xff) | alpha)
    };
    let (hover, active, pressed) = (
        fade(base.bg_hover),
        fade(base.bg_active),
        fade(base.bg_pressed),
    );
    // Every surface as text meets it: as it is, under the pointer, selected.
    let mut surfaces = [bg; 15];
    for (k, s) in [bg, sidebar, surface, raised, code].into_iter().enumerate() {
        surfaces[3 * k] = s;
        surfaces[3 * k + 1] = hover.over(s);
        surfaces[3 * k + 2] = active.over(s);
    }
    let neutral = |l: f32| {
        Hsl {
            s: hsl.s.min(0.08),
            l,
            ..hsl
        }
        .rgba()
    };
    let faint = readable(neutral(hsl.l), &surfaces, 4.5, lighter);
    // The text at 7:1, and further towards white (or black) where the two steps to the faint
    // text need it.
    let text = readable(
        neutral(if dark { 0.9 } else { 0.1 }),
        &surfaces,
        7.0,
        lighter,
    );
    // (A little past the two steps: the muted text lands between them by steps of lightness.)
    let text = readable(text, &[faint], APART * APART * 1.04, lighter);
    // The muted text halfway between, in contrast.
    let halfway = contrast(text, faint).sqrt();
    let muted = readable(faint, &[faint], halfway, lighter);
    if contrast(text, muted) < APART || contrast(muted, faint) < APART {
        return None;
    }
    let link = readable(accent, &surfaces, 4.5, lighter);
    let on_accent = if contrast(bg, link) >= contrast(text, link) {
        bg
    } else {
        text
    };
    let link = readable(link, &[on_accent], 4.5, lighter);
    let link_hsl = Hsl::of(link);
    let accent_hover = Hsl {
        l: if dark {
            (link_hsl.l + 0.06).min(1.0)
        } else {
            (link_hsl.l - 0.06).max(0.0)
        },
        ..link_hsl
    }
    .rgba();
    // The ring around what has the focus: the accent, as see-through as the built-in ring, or
    // opaque where that would not reach 3:1 on a surface.
    let ring = Rgba((link.0 & !0xff) | base.focus_ring.alpha() as u32);
    let focus_ring = if surfaces.iter().all(|s| contrast(ring.over(*s), *s) >= 3.0) {
        ring
    } else {
        link
    };
    let state = |c: Rgba| readable(c, &surfaces, 4.5, lighter);
    // On the code's background, and on the window's, where a message's code is drawn.
    let in_code = |c: Rgba| readable(c, &[code, bg], 4.5, lighter);
    // The steps of a quantity: next to nothing, then from 2:1 to the text, each a like step
    // further.
    let top = contrast(text, bg);
    let heat_at = |k: f32| {
        let ratio = 2.0 * (top / 2.0).powf(k / 3.0);
        readable(neutral(hsl.l), &[bg], ratio.min(top), lighter)
    };
    let nothing = readable(quiet, &[bg], contrast(base.heat[0], base.bg_app), lighter);
    // The parts of an agent's time: from the text down to 2:1, each a like step quieter, on the
    // background and on what floats over it (a sheet).
    let part_at = |k: f32| {
        let ratio = top * (2.0 / top).powf(k / 4.0);
        readable(neutral(hsl.l), &[bg, raised], ratio.max(2.0), lighter)
    };
    Some(Palette {
        bg_app: bg,
        bg_sidebar: sidebar,
        bg_surface: surface,
        bg_raised: raised,
        bg_hover: hover,
        bg_active: active,
        bg_pressed: pressed,
        text,
        text_muted: muted,
        text_faint: faint,
        text_on_accent: on_accent,
        accent: link,
        accent_hover,
        danger: state(base.danger),
        warning: state(base.warning),
        success: state(base.success),
        focus_ring,
        code_bg: code,
        heat: [nothing, heat_at(0.0), heat_at(1.0), heat_at(2.0), text],
        parts: [text, part_at(1.0), part_at(2.0), part_at(3.0), part_at(4.0)],
        code: Code {
            keyword: in_code(base.code.keyword),
            string: in_code(base.code.string),
            number: in_code(base.code.number),
            function: in_code(base.code.function),
            kind: in_code(base.code.kind),
        },
        ..*base
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Whatever the two colors, every promise holds: the text at 7:1 and the two quieter
    /// levels at 4.5:1 on every surface, as it is, hovered or selected, a step apart; the accent
    /// and the states at 4.5:1 there, with the accent's own text at 4.5:1 on it, its hover too;
    /// the focus ring at 3:1; the colors of code at 4.5:1 on the code's background; the first
    /// step of a quantity at 2:1, each step further than the one before.
    #[test]
    fn a_palette_of_ones_own_reads_whatever_its_two_colors() {
        let backgrounds = [
            0x0a0a0a, 0x000000, 0x1e1e2e, 0x2e3440, 0x282a36, 0x2b1d0e, 0x555555, 0x767676,
            0x808080, 0x9a9a9a, 0xff0000, 0xfdf6e3, 0xffffff, 0xe0f0ff,
        ];
        let accents = [
            0x346bf1, 0xffcc00, 0x00ff00, 0xff79c6, 0x000000, 0xffffff, 0x808080,
        ];
        for b in backgrounds {
            for a in accents {
                let own = own(b, a);
                let p = own.palette;
                let say = format!("background {b:06x}, accent {a:06x}");
                let surfaces: Vec<Rgba> =
                    [p.bg_app, p.bg_sidebar, p.bg_surface, p.bg_raised, p.code_bg]
                        .into_iter()
                        .flat_map(|s| [s, p.bg_hover.over(s), p.bg_active.over(s)])
                        .collect();
                for bg in &surfaces {
                    assert!(contrast(p.text, *bg) >= 7.0, "text, {say}");
                    for (name, c) in [
                        ("muted", p.text_muted),
                        ("faint", p.text_faint),
                        ("accent", p.accent),
                        ("danger", p.danger),
                        ("warning", p.warning),
                        ("success", p.success),
                    ] {
                        assert!(contrast(c, *bg) >= 4.5, "{name} on a surface, {say}");
                    }
                    assert!(
                        contrast(p.focus_ring.over(*bg), *bg) >= 3.0,
                        "focus ring, {say}"
                    );
                }
                assert!(
                    contrast(p.text, p.text_muted) >= APART,
                    "text and muted, {say}"
                );
                assert!(
                    contrast(p.text_muted, p.text_faint) >= APART,
                    "muted and faint, {say}"
                );
                for c in [p.accent, p.accent_hover] {
                    assert!(contrast(p.text_on_accent, c) >= 4.5, "on the accent, {say}");
                }
                let k = p.code;
                for c in [k.keyword, k.string, k.number, k.function, k.kind] {
                    assert!(contrast(c, p.code_bg) >= 4.5, "code, {say}");
                    // A message's code is drawn on the window's fill.
                    assert!(contrast(c, p.bg_app) >= 4.5, "code on the window, {say}");
                }
                assert!(contrast(p.heat[1], p.bg_app) >= 2.0, "first step, {say}");
                for s in [p.bg_app, p.bg_raised] {
                    assert!(contrast(p.parts[4], s) >= 2.0, "quietest part, {say}");
                }
                for i in 0..4 {
                    assert!(
                        contrast(p.parts[i], p.bg_app) > contrast(p.parts[i + 1], p.bg_app),
                        "parts step down, {say}"
                    );
                }
                for i in 1..4 {
                    assert!(
                        contrast(p.heat[i + 1], p.bg_app) > contrast(p.heat[i], p.bg_app),
                        "steps grow, {say}"
                    );
                }
                assert_eq!(own.dark, is_dark(p.bg_app), "{say}");
            }
        }
    }

    /// The backgrounds people choose are kept as given, their surfaces set apart from them;
    /// only one near the middle moves, and says so.
    #[test]
    fn a_common_background_is_kept_as_given() {
        for b in [
            0x1e1e2e, 0x2e3440, 0x282a36, 0x282c34, 0x002b36, 0x272822, 0x282828, 0x0a0a0a,
            0xfdf6e3, 0xffffff, 0xeff1f5,
        ] {
            let own = own(b, FIRST.1);
            assert!(!own.moved, "{b:06x} moved to {:08x}", own.palette.bg_app.0);
            assert_eq!(own.palette.bg_app, Rgba((b << 8) | 0xff));
            // A dark page's raised surface is lighter than it; a light one's is white, as the
            // built-in light palette's, set apart by its shadow.
            let p = own.palette;
            assert!(
                !own.dark || contrast(p.bg_raised, p.bg_app) > 1.02,
                "{b:06x}: the raised surface is set apart"
            );
        }
        // A gray of the middle moves to the nearest lightness that fits, darker or lighter.
        let middle = own(0x767676, FIRST.1);
        assert!(middle.moved);
        let moved = (Hsl::of(middle.palette.bg_app).l - Hsl::of(Rgba(0x767676ff)).l).abs();
        // Darker, a quarter away: nearer than the lightness that fits on its light side (0.29).
        assert!(moved < 0.27, "moved by {moved}");
    }

    /// The signature color, fitted to a palette of one's own, stands out from each of its
    /// surfaces as it does on the built-in ones (the effort level on the raised one too).
    #[test]
    fn the_signature_stands_out_on_a_palette_of_ones_own() {
        use crate::palette::signature::{MIN_CONTRAST, Preset, Signature, surfaces};
        let signatures = Preset::ALL
            .into_iter()
            .map(Signature::Preset)
            .chain([Signature::Own(0x000080), Signature::Own(0xffff00)]);
        for s in signatures {
            for b in [0x2e3440, 0x282a36, 0x1e1e2e, 0x767676, 0xfdf6e3, 0xc472f7] {
                let p = own(b, FIRST.1).palette;
                let c = s.color_for(&p).expect("a color");
                for under in surfaces(&p) {
                    let ratio = contrast(c, under);
                    assert!(ratio >= MIN_CONTRAST, "{s:?} on {b:06x}: {ratio}");
                }
            }
        }
    }
}
