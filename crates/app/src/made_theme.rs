//! The window's theme of one's own: the palette the engine makes from two colors
//! (`alpaa_engine::palette::own`, which the terminal draws too), as the window's tokens. The
//! window gives this maker to its theme at start (`alpaa_ui::theme::set_maker`).

use alpaa_engine::palette::{self, Rgba};
use alpaa_ui::theme::{Appearance, Syntax, Theme};
use gpui::Hsla;

fn color(c: Rgba) -> Hsla {
    gpui::rgba(c.0).into()
}

/// The theme of `background` and `accent`, in the families of the theme before it (the theme
/// notes the two colors it was made from, `alpaa_ui::theme::set_mode`). Every
/// color of the palette is taken apart with no `..`: one added to it does not build until it
/// is drawn here.
pub fn made(background: u32, accent: u32, before: &Theme) -> Theme {
    let own = palette::own(background, accent);
    let palette::Palette {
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
        accent: link,
        accent_hover,
        danger,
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
        warning,
        success,
        knob,
        knob_edge,
        heat,
        parts,
        code,
    } = own.palette;
    let appearance = if own.dark {
        Appearance::Dark
    } else {
        Appearance::Light
    };
    Theme {
        bg_app: color(bg_app),
        bg_sidebar: color(bg_sidebar),
        bg_surface: color(bg_surface),
        bg_raised: color(bg_raised),
        bg_hover: color(bg_hover),
        bg_active: color(bg_active),
        bg_pressed: color(bg_pressed),
        text: color(text),
        text_muted: color(text_muted),
        text_faint: color(text_faint),
        text_on_accent: color(text_on_accent),
        accent: color(link),
        accent_hover: color(accent_hover),
        danger: color(danger),
        warning: color(warning),
        success: color(success),
        close_hover: color(close_hover),
        close_hover_text: color(close_hover_text),
        border: color(border),
        focus_ring: color(focus_ring),
        scrollbar_thumb: color(scrollbar_thumb),
        scrollbar_thumb_hover: color(scrollbar_thumb_hover),
        code_bg: color(code_bg),
        code_inline_bg: color(code_inline_bg),
        selection: color(selection),
        search_match: color(search_match),
        shadow: color(shadow),
        knob: color(knob),
        knob_edge: color(knob_edge),
        heat: heat.map(color),
        parts: parts.map(color),
        syntax: Syntax {
            keyword: color(code.keyword),
            string: color(code.string),
            number: color(code.number),
            function: color(code.function),
            kind: color(code.kind),
        },
        // Shares of the families' names, kept from the theme before.
        ..Theme::new(appearance, before.font_ui.clone(), before.font_mono.clone())
    }
}
