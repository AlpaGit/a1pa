//! The window's theme and the engine's raw palette say the same colors: the terminal paints the
//! engine's (`alpaa_engine::palette`), the window its own tokens (`crates/ui`), and neither may
//! drift from the other.

use alpaa_engine::palette::{self, Palette};
use alpaa_ui::theme::{Appearance, Theme};
use gpui::Hsla;

fn color(c: palette::Rgba) -> Hsla {
    gpui::rgba(c.0).into()
}

/// Every color of both sides, paired by name. Both are taken apart field by field, with no
/// `..`: a color added to either side does not build until it is paired here (or, for the
/// window's, said to be its own).
fn check(theme: Theme, p: &Palette) {
    let appearance = theme.appearance;
    let Theme {
        // Not colors, or the user's own (the signature, checked below).
        appearance: _,
        reduce_motion: _,
        font_ui: _,
        font_mono: _,
        font_math: _,
        syntax,
        made_from: _,
        signature: _,
        signature_colors: _,
        bg_app,
        bg_sidebar,
        bg_surface,
        bg_raised,
        bg_hover,
        bg_active,
        bg_pressed,
        text,
        text_muted,
        text_faint,
        text_on_accent,
        accent,
        accent_hover,
        danger,
        warning,
        success,
        close_hover,
        close_hover_text,
        border,
        focus_ring,
        scrollbar_thumb,
        scrollbar_thumb_hover,
        code_bg,
        code_inline_bg,
        selection,
        search_match,
        shadow,
        knob,
        knob_edge,
        heat,
        parts,
    } = theme;
    let Palette {
        bg_app: e_bg_app,
        bg_sidebar: e_bg_sidebar,
        bg_surface: e_bg_surface,
        bg_raised: e_bg_raised,
        bg_hover: e_bg_hover,
        bg_active: e_bg_active,
        bg_pressed: e_bg_pressed,
        text: e_text,
        text_muted: e_text_muted,
        text_faint: e_text_faint,
        text_on_accent: e_text_on_accent,
        accent: e_accent,
        accent_hover: e_accent_hover,
        danger: e_danger,
        warning: e_warning,
        success: e_success,
        close_hover: e_close_hover,
        close_hover_text: e_close_hover_text,
        border: e_border,
        focus_ring: e_focus_ring,
        scrollbar_thumb: e_scrollbar_thumb,
        scrollbar_thumb_hover: e_scrollbar_thumb_hover,
        code_bg: e_code_bg,
        code_inline_bg: e_code_inline_bg,
        selection: e_selection,
        search_match: e_search_match,
        shadow: e_shadow,
        knob: e_knob,
        knob_edge: e_knob_edge,
        heat: e_heat,
        parts: e_parts,
        code: e_code,
    } = *p;
    let pairs = [
        ("bg_app", bg_app, e_bg_app),
        ("bg_sidebar", bg_sidebar, e_bg_sidebar),
        ("bg_surface", bg_surface, e_bg_surface),
        ("bg_raised", bg_raised, e_bg_raised),
        ("bg_hover", bg_hover, e_bg_hover),
        ("bg_active", bg_active, e_bg_active),
        ("bg_pressed", bg_pressed, e_bg_pressed),
        ("text", text, e_text),
        ("text_muted", text_muted, e_text_muted),
        ("text_faint", text_faint, e_text_faint),
        ("text_on_accent", text_on_accent, e_text_on_accent),
        ("accent", accent, e_accent),
        ("accent_hover", accent_hover, e_accent_hover),
        ("danger", danger, e_danger),
        ("warning", warning, e_warning),
        ("success", success, e_success),
        ("close_hover", close_hover, e_close_hover),
        ("close_hover_text", close_hover_text, e_close_hover_text),
        ("border", border, e_border),
        ("focus_ring", focus_ring, e_focus_ring),
        ("scrollbar_thumb", scrollbar_thumb, e_scrollbar_thumb),
        (
            "scrollbar_thumb_hover",
            scrollbar_thumb_hover,
            e_scrollbar_thumb_hover,
        ),
        ("code_bg", code_bg, e_code_bg),
        ("code_inline_bg", code_inline_bg, e_code_inline_bg),
        ("selection", selection, e_selection),
        ("search_match", search_match, e_search_match),
        ("shadow", shadow, e_shadow),
        ("knob", knob, e_knob),
        ("knob_edge", knob_edge, e_knob_edge),
        ("code keyword", syntax.keyword, e_code.keyword),
        ("code string", syntax.string, e_code.string),
        ("code number", syntax.number, e_code.number),
        ("code function", syntax.function, e_code.function),
        ("code kind", syntax.kind, e_code.kind),
    ];
    for (name, window, engine) in pairs {
        assert_eq!(window, color(engine), "{appearance:?} {name}");
    }
    for (k, (window, engine)) in heat.into_iter().zip(e_heat).enumerate() {
        assert_eq!(window, color(engine), "{appearance:?} heat {k}");
    }
    for (k, (window, engine)) in parts.into_iter().zip(e_parts).enumerate() {
        assert_eq!(window, color(engine), "{appearance:?} part {k}");
    }
}

#[test]
fn the_window_and_the_engine_say_the_same_colors() {
    check(
        Theme::new(Appearance::Dark, "".into(), "".into()),
        &palette::DARK,
    );
    check(
        Theme::new(Appearance::Light, "".into(), "".into()),
        &palette::LIGHT,
    );
}

/// A theme of one's own draws in the window the palette the engine makes, the terminal's too.
#[test]
fn a_theme_of_ones_own_is_the_engines_palette() {
    let before = Theme::new(Appearance::Dark, "".into(), "".into());
    for (background, accent) in [
        (0x2e3440, 0x88c0d0),
        (0xfdf6e3, 0x268bd2),
        (0x767676, 0x346bf1),
    ] {
        let own = palette::own(background, accent);
        let made = crate::made_theme::made(background, accent, &before);
        assert_eq!(made.appearance == Appearance::Dark, own.dark);
        check(made, &own.palette);
    }
}

/// The signature the window draws is the engine's: each preset's raw value on each palette, a
/// color of one's own fitted the same way, none as none. The terminal draws the same ones.
#[test]
fn the_window_draws_the_engines_signature() {
    use alpaa_engine::palette::{Preset, Signature};
    let mut all: Vec<Signature> = Preset::ALL.into_iter().map(Signature::Preset).collect();
    all.extend([
        Signature::Own(0x000080),
        Signature::Own(0xffff00),
        Signature::Off,
        Signature::Other("later".into()),
    ]);
    for s in all {
        for (appearance, dark) in [(Appearance::Dark, true), (Appearance::Light, false)] {
            let t = Theme::new(appearance, "".into(), "".into())
                .with_signature(crate::settings::signature::signature_colors(&s, None));
            let want = s.color(dark).map_or(Hsla::transparent_black(), color);
            assert_eq!(t.signature, want, "{s:?} {appearance:?}");
        }
    }
    for p in Preset::ALL {
        let (dark, light) = p.values();
        let colors = crate::settings::signature::signature_colors(&Signature::Preset(p), None);
        assert_eq!(
            (colors.dark, colors.light),
            (color(dark), color(light)),
            "{p:?}"
        );
    }
}
