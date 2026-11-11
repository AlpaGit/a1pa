//! The signature color the user picks (`alpaa_engine::palette::signature`), as each way of
//! drawing allows: a1pa's own value on a1pa's palettes (the window's, exactly); on the terminal's
//! own colors, the same fitted to stand out from its background and surfaces; on its named
//! colors, the nearest bright one, so it is never the plain color a state wears (a failure's
//! red, a warning's yellow, a success's green, the accent's cyan).

use alpaa_engine::palette::{Rgba, Signature};
use ratatui::style::{Color, Style};

use super::{Rgb, Theme, faint, with};

impl Theme {
    /// This theme with `signature` as its signature color.
    pub fn signed(mut self, signature: &Signature) -> Theme {
        let rgb = |c: Option<Color>| match c {
            Some(Color::Rgb(r, g, b)) => Some(Rgb(r, g, b)),
            _ => None,
        };
        let back = |c: Rgba| Rgb(c.red(), c.green(), c.blue()).color();
        self.signature = match (rgb(self.bg), self.backdrop) {
            // a1pa's palettes, the built-in ones and one of the user's own: fitted to it, as the
            // window fits it.
            (Some(_), _) if self.palette.is_some() => {
                self.palette.and_then(|p| signature.color_for(&p)).map(back)
            }
            // Another painted background.
            (Some(bg), _) => signature.color(bg.luminance() < 0.5).map(back),
            // The terminal's own background, as the backdrop knows it, and the surfaces on it.
            (None, Some(b)) => {
                let under: Vec<Rgba> = [Some(b.bg), rgb(self.sidebar), rgb(self.panel)]
                    .into_iter()
                    .flatten()
                    .map(|c| Rgba(u32::from_be_bytes([c.0, c.1, c.2, 0xff])))
                    .collect();
                signature.color_on(b.bg.luminance() < 0.5, &under).map(back)
            }
            (None, None) => named_signature(signature),
        };
        self
    }
}

/// The nearest of the terminal's bright named colors to a signature, by its hue; None for none
/// and for a gray (the accent then). Violet takes the plain magenta, which no state wears, so
/// it stays apart from pink.
pub fn named_signature(signature: &Signature) -> Option<Color> {
    let (hue, saturation, _) = alpaa_engine::palette::signature::hsl(signature.color(true)?);
    if saturation < 0.25 {
        return None;
    }
    Some(match hue {
        h if !(15.0..345.0).contains(&h) => Color::LightRed,
        h if h < 70.0 => Color::LightYellow,
        h if h < 165.0 => Color::LightGreen,
        h if h < 200.0 => Color::LightCyan,
        h if h < 250.0 => Color::LightBlue,
        h if h < 300.0 => Color::Magenta,
        _ => Color::LightMagenta,
    })
}

/// A choice's swatch, in the color this terminal would draw it; quiet for none.
pub fn swatch(choice: &Signature) -> Style {
    match with(|t| t.clone().signed(choice).signature) {
        Some(color) => Style::new().fg(color),
        None => faint(),
    }
}

#[cfg(test)]
mod tests {
    use alpaa_engine::palette::{Preset, signature::MIN_CONTRAST};

    use super::super::{accent, set, signature};
    use super::*;

    fn rgb(c: Option<Color>) -> Rgb {
        match c {
            Some(Color::Rgb(r, g, b)) => Rgb(r, g, b),
            other => panic!("a color, not {other:?}"),
        }
    }

    #[test]
    fn the_signature_follows_the_way_the_terminal_draws() {
        for p in Preset::ALL {
            let (dark, light) = p.values();
            for (value, is_dark) in [(dark, true), (light, false)] {
                let t = Theme::own(is_dark).signed(&Signature::Preset(p));
                let want = Rgb(value.red(), value.green(), value.blue());
                assert_eq!(rgb(t.signature), want, "{p:?} dark {is_dark}");
            }
        }
        for (bg, fg) in [
            (Rgb::hex(0x282c34), Rgb::hex(0xdcdfe4)),
            (Rgb::hex(0xfdf6e3), Rgb::hex(0x657b83)),
        ] {
            for p in Preset::ALL {
                let t = Theme::derived(bg, fg, None).signed(&Signature::Preset(p));
                let s = rgb(t.signature);
                for under in [bg, rgb(t.panel)] {
                    assert!(s.contrast(under) >= MIN_CONTRAST, "{p:?} on {under:?}");
                }
            }
        }
    }

    /// On named colors: the nearest bright one, never a color a state wears, and the presets
    /// apart from each other but for orange and amber (one yellow).
    #[test]
    fn named_colors_keep_apart_from_the_states() {
        let ansi = |s: &Signature| Theme::ansi().signed(s).signature;
        let states = Theme::ansi();
        let mut seen = Vec::new();
        for p in Preset::ALL {
            let c = ansi(&Signature::Preset(p)).expect("a color");
            for state in [states.error, states.warning, states.success, states.accent] {
                assert_ne!(c, state, "{p:?}");
            }
            if !seen.contains(&c) {
                seen.push(c);
            }
        }
        assert_eq!(seen.len(), Preset::ALL.len() - 1);
        assert_eq!(ansi(&Signature::default()), Some(Color::LightMagenta));
        assert_eq!(ansi(&Signature::Off), None);
        assert_eq!(ansi(&Signature::Own(0x808080)), None, "a gray: the accent");
        // None draws the accent where the signature goes, as before it existed.
        set(Theme::ansi().signed(&Signature::Off));
        assert_eq!(signature(), accent());
    }
}
