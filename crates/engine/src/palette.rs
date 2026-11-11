//! a1pa's two palettes as raw values, for every interface: the window paints them through its
//! theme (`crates/ui`, which a test of the app keeps equal to these), the terminal through its
//! own roles (`crates/tui`). Pure data: what each color is for is said by the interfaces.
//!
//! Dark is the default: near-black and strictly neutral (equal R, G and B), off-white text, the
//! accent the text's own brightest tone. Overlays are translucent (`0xRRGGBBAA`), so they read the
//! same on every surface. Apart from them, the decorative signature color the user picks
//! (`signature`).

pub mod contrast;
mod own;
pub mod signature;

pub use own::{FIRST, Own, own};
pub use signature::{Preset, Signature};

/// A color as `0xRRGGBBAA` (`AA` = `ff` for an opaque one).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rgba(pub u32);

impl Rgba {
    pub const fn red(self) -> u8 {
        (self.0 >> 24) as u8
    }

    pub const fn green(self) -> u8 {
        (self.0 >> 16) as u8
    }

    pub const fn blue(self) -> u8 {
        (self.0 >> 8) as u8
    }

    pub const fn alpha(self) -> u8 {
        self.0 as u8
    }

    /// `self` laid over `under` (opaque): what the eye sees.
    pub fn over(self, under: Rgba) -> Rgba {
        let a = self.alpha() as u32;
        let mix = |top: u8, bottom: u8| ((top as u32 * a + bottom as u32 * (255 - a)) / 255) as u8;
        let (r, g, b) = (
            mix(self.red(), under.red()),
            mix(self.green(), under.green()),
            mix(self.blue(), under.blue()),
        );
        Rgba(u32::from_be_bytes([r, g, b, 0xff]))
    }
}

/// One appearance's colors, named as the window's theme names them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Palette {
    pub bg_app: Rgba,
    pub bg_sidebar: Rgba,
    pub bg_surface: Rgba,
    pub bg_raised: Rgba,
    pub bg_hover: Rgba,
    pub bg_active: Rgba,
    pub bg_pressed: Rgba,
    pub text: Rgba,
    pub text_muted: Rgba,
    pub text_faint: Rgba,
    pub text_on_accent: Rgba,
    pub accent: Rgba,
    pub accent_hover: Rgba,
    pub danger: Rgba,
    pub close_hover: Rgba,
    pub close_hover_text: Rgba,
    pub border: Rgba,
    pub focus_ring: Rgba,
    pub scrollbar_thumb: Rgba,
    pub scrollbar_thumb_hover: Rgba,
    pub code_bg: Rgba,
    pub code_inline_bg: Rgba,
    pub selection: Rgba,
    pub search_match: Rgba,
    pub shadow: Rgba,
    /// A wait the app gets out of on its own; what went through, what a change adds.
    pub warning: Rgba,
    pub success: Rgba,
    /// The knob of a slider: plain white in both appearances.
    pub knob: Rgba,
    /// The knob's edge: none in the dark, a hairline at 3:1 against it in the light.
    pub knob_edge: Rgba,
    /// The shades of a quantity (Analytics): nothing, then four steps of one neutral hue.
    pub heat: [Rgba; 5],
    /// The parts of an agent's time (Analytics): five steps of one neutral hue, from the text to
    /// 2:1 on the background and on a raised surface.
    pub parts: [Rgba; 5],
    /// The colors of code, each at 4.5:1 at least on `code_bg`: the window's (the terminal
    /// draws code in its text's color).
    pub code: Code,
}

/// The colors of a piece of code by what it is; the rest is in the text's color, comments in
/// the faint text's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Code {
    pub keyword: Rgba,
    pub string: Rgba,
    pub number: Rgba,
    pub function: Rgba,
    /// Types and classes (a tag takes the keyword's, an attribute the function's).
    pub kind: Rgba,
}

pub const DARK: Palette = Palette {
    bg_app: Rgba(0x0a0a0aff),
    bg_sidebar: Rgba(0x0f0f0fff),
    bg_surface: Rgba(0x151515ff),
    bg_raised: Rgba(0x1a1a1aff),
    bg_hover: Rgba(0xffffff0d),
    bg_active: Rgba(0xffffff17),
    bg_pressed: Rgba(0xffffff1f),
    text: Rgba(0xecececff),
    text_muted: Rgba(0xbababaff),
    // The faintest text still reads at 4.5:1 on every surface, hovered or selected too.
    text_faint: Rgba(0x969696ff),
    text_on_accent: Rgba(0x0a0a0aff),
    accent: Rgba(0xecececff),
    accent_hover: Rgba(0xffffffff),
    danger: Rgba(0xf28b82ff),
    close_hover: Rgba(0xc42b1cff),
    close_hover_text: Rgba(0xffffffff),
    border: Rgba(0xffffff14),
    focus_ring: Rgba(0xffffffa6),
    scrollbar_thumb: Rgba(0xffffff24),
    scrollbar_thumb_hover: Rgba(0xffffff3d),
    code_bg: Rgba(0x131313ff),
    code_inline_bg: Rgba(0xffffff14),
    selection: Rgba(0xffffff33),
    search_match: Rgba(0xffffff3d),
    shadow: Rgba(0x000000b3),
    warning: Rgba(0xe2b04aff),
    success: Rgba(0x81c995ff),
    knob: Rgba(0xffffffff),
    knob_edge: Rgba(0x00000000),
    heat: [
        Rgba(0x1c1c1cff),
        Rgba(0x474747ff),
        Rgba(0x767676ff),
        Rgba(0xaaaaaaff),
        Rgba(0xecececff),
    ],
    parts: [
        Rgba(0xecececff),
        Rgba(0xb8b8b8ff),
        Rgba(0x8a8a8aff),
        Rgba(0x636363ff),
        Rgba(0x4d4d4dff),
    ],
    code: Code {
        keyword: Rgba(0xc5a3ffff),
        string: Rgba(0x64af50ff),
        number: Rgba(0xf5cc95ff),
        function: Rgba(0x82b1ffff),
        kind: Rgba(0x62cdbfff),
    },
};

pub const LIGHT: Palette = Palette {
    bg_app: Rgba(0xffffffff),
    bg_sidebar: Rgba(0xf9f9f9ff),
    bg_surface: Rgba(0xf4f4f4ff),
    bg_raised: Rgba(0xffffffff),
    bg_hover: Rgba(0x0000000a),
    bg_active: Rgba(0x00000012),
    bg_pressed: Rgba(0x0000001a),
    text: Rgba(0x171717ff),
    text_muted: Rgba(0x454545ff),
    text_faint: Rgba(0x656565ff),
    text_on_accent: Rgba(0xffffffff),
    accent: Rgba(0x171717ff),
    accent_hover: Rgba(0x000000ff),
    danger: Rgba(0xc62929ff),
    close_hover: Rgba(0xc42b1cff),
    close_hover_text: Rgba(0xffffffff),
    border: Rgba(0x00000014),
    focus_ring: Rgba(0x00000099),
    scrollbar_thumb: Rgba(0x00000029),
    scrollbar_thumb_hover: Rgba(0x00000047),
    code_bg: Rgba(0xf6f6f6ff),
    code_inline_bg: Rgba(0x0000000f),
    selection: Rgba(0x0000001f),
    search_match: Rgba(0x0000002e),
    shadow: Rgba(0x00000024),
    warning: Rgba(0x8a5c00ff),
    success: Rgba(0x187633ff),
    knob: Rgba(0xffffffff),
    knob_edge: Rgba(0x8f8f8fff),
    heat: [
        Rgba(0xebebebff),
        Rgba(0xb3b3b3ff),
        Rgba(0x858585ff),
        Rgba(0x525252ff),
        Rgba(0x171717ff),
    ],
    parts: [
        Rgba(0x171717ff),
        Rgba(0x404040ff),
        Rgba(0x666666ff),
        Rgba(0x8a8a8aff),
        Rgba(0xa6a6a6ff),
    ],
    code: Code {
        keyword: Rgba(0x7c3aadff),
        string: Rgba(0x2f7a2fff),
        number: Rgba(0x70420eff),
        function: Rgba(0x1f5fbfff),
        kind: Rgba(0x0e6760ff),
    },
};

/// The palette of an appearance.
pub fn of(dark: bool) -> &'static Palette {
    if dark { &DARK } else { &LIGHT }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overlays_lay_over_their_surface() {
        assert_eq!(
            DARK.bg_active.over(DARK.bg_app),
            Rgba(0x202020ff),
            "white at 9 % over near-black"
        );
        assert_eq!(Rgba(0x12345678).over(LIGHT.bg_app).alpha(), 0xff);
        assert_eq!(
            DARK.text.over(DARK.bg_app),
            DARK.text,
            "opaque stays itself"
        );
    }
}
