//! The two palettes. This is the only file of the app that spells out colors.
//!
//! Dark is the default: near-black and strictly neutral (equal R, G and B everywhere, so no
//! unintended blue or warm tint), with off-white text. Hover and pressed states are translucent
//! overlays so they read the same on every surface. One accent, used sparingly: focus, the primary
//! action, selection, links and gauges. The decorative signature is the user's, given by the app
//! (`signature.rs`).

use gpui::{Hsla, SharedString};

use super::{Appearance, SignatureColors, Syntax, Theme};

/// `0xRRGGBB` to a color.
fn hex(rgb: u32) -> Hsla {
    gpui::rgb(rgb).into()
}

/// `0xRRGGBBAA` to a color.
fn hexa(rgba: u32) -> Hsla {
    gpui::rgba(rgba).into()
}

pub(super) fn dark(font_ui: SharedString, font_mono: SharedString) -> Theme {
    Theme {
        appearance: Appearance::Dark,
        reduce_motion: false,
        // The interface's own until the machine's fonts are read (`fonts::resolve`).
        font_math: font_ui.clone(),
        font_ui,
        font_mono,

        bg_app: hex(0x0a0a0a),
        bg_sidebar: hex(0x0f0f0f),
        bg_surface: hex(0x151515),
        bg_raised: hex(0x1a1a1a),
        bg_hover: hexa(0xffffff0d),
        bg_active: hexa(0xffffff17),
        bg_pressed: hexa(0xffffff1f),

        text: hex(0xececec),
        // Between the text and the faint text, a step from each (1.6 and 1.5): three
        // levels that read apart at a glance (`text_levels_read_apart`).
        text_muted: hex(0xbababa),
        // The faintest text still reads at 4.5:1 on every surface, hovered or selected too
        // (AGENTS.md §4, WCAG AA): a selected row of the palette, on its raised surface, is the
        // lightest it meets.
        text_faint: hex(0x969696),
        text_on_accent: hex(0x0a0a0a),

        accent: hex(0xececec),
        accent_hover: hex(0xffffff),
        // The app gives the signature (`set_signature`): none until it does.
        signature: Hsla::transparent_black(),
        signature_colors: SignatureColors::default(),
        danger: hex(0xf28b82),
        warning: hex(0xe2b04a),
        success: hex(0x81c995),
        close_hover: hex(0xc42b1c),
        close_hover_text: hex(0xffffff),

        border: hexa(0xffffff14),
        focus_ring: hexa(0xffffffa6),
        scrollbar_thumb: hexa(0xffffff24),
        scrollbar_thumb_hover: hexa(0xffffff3d),
        code_bg: hex(0x131313),
        code_inline_bg: hexa(0xffffff14),
        selection: hexa(0xffffff33),
        search_match: hexa(0xffffff3d),
        shadow: hexa(0x000000b3),
        knob: hex(0xffffff),
        knob_edge: hexa(0x00000000),
        heat: [
            hex(0x1c1c1c),
            hex(0x474747),
            hex(0x767676),
            hex(0xaaaaaa),
            hex(0xececec),
        ],
        parts: [
            hex(0xececec),
            hex(0xb8b8b8),
            hex(0x8a8a8a),
            hex(0x636363),
            hex(0x4d4d4d),
        ],
        // Strings, types and numbers a step of lightness apart, darkest to lightest, as well as
        // by their hue: told apart without seeing green from amber.
        syntax: Syntax {
            keyword: hex(0xc5a3ff),
            string: hex(0x64af50),
            number: hex(0xf5cc95),
            function: hex(0x82b1ff),
            kind: hex(0x62cdbf),
        },
        made_from: None,
    }
}

pub(super) fn light(font_ui: SharedString, font_mono: SharedString) -> Theme {
    Theme {
        appearance: Appearance::Light,
        reduce_motion: false,
        // The interface's own until the machine's fonts are read (`fonts::resolve`).
        font_math: font_ui.clone(),
        font_ui,
        font_mono,

        bg_app: hex(0xffffff),
        bg_sidebar: hex(0xf9f9f9),
        bg_surface: hex(0xf4f4f4),
        bg_raised: hex(0xffffff),
        bg_hover: hexa(0x0000000a),
        bg_active: hexa(0x00000012),
        bg_pressed: hexa(0x0000001a),

        text: hex(0x171717),
        // Between the text and the faint text, a step from each (1.9 and 1.6), as in the dark theme.
        text_muted: hex(0x454545),
        // At 4.5:1 on every surface, hovered or selected too (a selected row of a surface).
        text_faint: hex(0x656565),
        text_on_accent: hex(0xffffff),

        accent: hex(0x171717),
        accent_hover: hex(0x000000),
        signature: Hsla::transparent_black(),
        signature_colors: SignatureColors::default(),
        // Deep enough to read on the surfaces too, and on a list's row hovered or selected (a
        // file's counts in the git panel), not only on the background; the error's red stays
        // lighter than the signature's crimson.
        danger: hex(0xc62929),
        warning: hex(0x8a5c00),
        success: hex(0x187633),
        close_hover: hex(0xc42b1c),
        close_hover_text: hex(0xffffff),

        border: hexa(0x00000014),
        focus_ring: hexa(0x00000099),
        scrollbar_thumb: hexa(0x00000029),
        scrollbar_thumb_hover: hexa(0x00000047),
        code_bg: hex(0xf6f6f6),
        code_inline_bg: hexa(0x0000000f),
        selection: hexa(0x0000001f),
        search_match: hexa(0x0000002e),
        shadow: hexa(0x00000024),
        knob: hex(0xffffff),
        knob_edge: hex(0x8f8f8f),
        heat: [
            hex(0xebebeb),
            hex(0xb3b3b3),
            hex(0x858585),
            hex(0x525252),
            hex(0x171717),
        ],
        parts: [
            hex(0x171717),
            hex(0x404040),
            hex(0x666666),
            hex(0x8a8a8a),
            hex(0xa6a6a6),
        ],
        // As in the dark theme, a step of lightness apart, lightest to darkest.
        syntax: Syntax {
            keyword: hex(0x7c3aad),
            string: hex(0x2f7a2f),
            number: hex(0x70420e),
            function: hex(0x1f5fbf),
            kind: hex(0x0e6760),
        },
        made_from: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::theme::contrast::{contrast, on};

    fn themes() -> [Theme; 2] {
        [
            dark("ui".into(), "mono".into()),
            light("ui".into(), "mono".into()),
        ]
    }

    /// Each color of code reads at 4.5:1 on the code's background, and so do its comments; and
    /// on the window's, where a message's code is drawn (its bubble is a surface already).
    #[test]
    fn code_colors_meet_wcag_aa_on_the_code_background() {
        for theme in themes() {
            let s = theme.syntax;
            for color in [
                s.keyword,
                s.string,
                s.number,
                s.function,
                s.kind,
                theme.text_faint,
            ] {
                for bg in [theme.code_bg, theme.bg_app] {
                    let ratio = contrast(color, bg);
                    assert!(ratio >= 4.5, "{color:?} at {ratio:.2} on {bg:?}");
                }
            }
        }
    }

    /// Strings, types and numbers are a step of lightness apart (a contrast of 1.25 at least
    /// between each two, and with the text), so that they differ by more than their hue.
    #[test]
    fn code_colors_differ_by_lightness() {
        for theme in themes() {
            let s = theme.syntax;
            for (a, b) in [
                (s.string, s.kind),
                (s.kind, s.number),
                (s.string, s.number),
                (s.string, theme.text),
                (s.kind, theme.text),
                (s.number, theme.text),
            ] {
                assert!(contrast(a, b) >= 1.25, "{a:?} and {b:?}");
            }
        }
    }

    /// Every text reads at 4.5:1 on every surface, as it is or hovered or selected (a row of a
    /// list, of the palette, of a menu).
    #[test]
    fn body_text_meets_wcag_aa_on_every_background() {
        for theme in themes() {
            let surfaces = [
                theme.bg_app,
                theme.bg_sidebar,
                theme.bg_surface,
                theme.bg_raised,
                theme.code_bg,
            ];
            let states = [None, Some(theme.bg_hover), Some(theme.bg_active)];
            for bg in surfaces.into_iter().flat_map(|base| {
                states
                    .into_iter()
                    .map(move |state| state.map_or(base, |over| on(base, over)))
            }) {
                assert!(
                    contrast(theme.text, bg) >= 4.5,
                    "{:?} text",
                    theme.appearance
                );
                assert!(
                    contrast(theme.text_muted, bg) >= 4.5,
                    "{:?} muted text",
                    theme.appearance
                );
                // Faint text carries meaning too (placeholders, headings, states).
                assert!(
                    contrast(theme.text_faint, bg) >= 4.5,
                    "{:?} faint text",
                    theme.appearance
                );
            }
            assert!(contrast(theme.text_on_accent, theme.accent) >= 4.5);
            assert!(
                contrast(theme.accent, theme.bg_app) >= 4.5,
                "links stay readable"
            );
        }
    }

    /// The states' colors are read as text (a failure, a wait, what a change adds): on every
    /// surface, and on a row of the lists' surfaces hovered or selected (a file's counts in the
    /// git panel under its cursor), at 4.5:1.
    #[test]
    fn state_colors_read_on_every_surface() {
        for theme in themes() {
            let rows = [theme.bg_app, theme.bg_sidebar]
                .into_iter()
                .flat_map(|base| [theme.bg_hover, theme.bg_active].map(|over| on(base, over)));
            for bg in [
                theme.bg_app,
                theme.bg_sidebar,
                theme.bg_surface,
                theme.bg_raised,
                theme.code_bg,
            ]
            .into_iter()
            .chain(rows)
            {
                for (name, color) in [
                    ("danger", theme.danger),
                    ("warning", theme.warning),
                    ("success", theme.success),
                ] {
                    assert!(
                        contrast(color, bg) >= 4.5,
                        "{:?} {name}: {}",
                        theme.appearance,
                        contrast(color, bg)
                    );
                }
            }
        }
    }

    /// Text, muted text and faint text read as three levels: each step is a clear change of
    /// contrast (1.15 was too close to tell muted from faint), in both themes.
    #[test]
    fn text_levels_read_apart() {
        for theme in themes() {
            let steps = [
                contrast(theme.text, theme.text_muted),
                contrast(theme.text_muted, theme.text_faint),
            ];
            assert!(
                steps.iter().all(|s| *s >= 1.5),
                "{:?}: {steps:?}",
                theme.appearance
            );
        }
    }

    #[test]
    fn dark_neutrals_have_no_tint() {
        let theme = &themes()[0];
        for color in [
            theme.bg_app,
            theme.bg_sidebar,
            theme.bg_surface,
            theme.bg_raised,
            theme.text,
            theme.text_muted,
        ] {
            let rgba = color.to_rgb();
            assert!((rgba.r - rgba.g).abs() < 0.002 && (rgba.g - rgba.b).abs() < 0.002);
        }
    }
}
