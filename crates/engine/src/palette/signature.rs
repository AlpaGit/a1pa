//! The signature color: a decorative touch beside the neutrals and the functional accent
//! (AGENTS.md §4), pink by default and the user's to choose ("Accent color" in the settings): a
//! preset, a color of their own, or none. Pure data and arithmetic, for every interface.
//!
//! Each preset has a value per appearance, tuned to stand out by 3:1 from every surface it may
//! be drawn on (WCAG 1.4.11, `surfaces`); a color of the user's own keeps its hue and moves its
//! lightness until it does too (`fit`). The red is a deep crimson, its hue on the other side of
//! the error's red (a coral in the dark palette, a plain red in the light one): a signature
//! never reads as a failure.

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use super::{Palette, Rgba};

/// How far a stroke of the signature stands out from what is under it, at least.
pub const MIN_CONTRAST: f32 = 3.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Preset {
    Red,
    Orange,
    Amber,
    Green,
    Teal,
    Blue,
    Violet,
    Pink,
}

impl Preset {
    pub const ALL: [Preset; 8] = [
        Preset::Red,
        Preset::Orange,
        Preset::Amber,
        Preset::Green,
        Preset::Teal,
        Preset::Blue,
        Preset::Violet,
        Preset::Pink,
    ];

    /// As the settings file writes it.
    pub const fn key(self) -> &'static str {
        match self {
            Preset::Red => "red",
            Preset::Orange => "orange",
            Preset::Amber => "amber",
            Preset::Green => "green",
            Preset::Teal => "teal",
            Preset::Blue => "blue",
            Preset::Violet => "violet",
            Preset::Pink => "pink",
        }
    }

    /// Its value on the dark palette, then on the light one: a little brighter on dark, a
    /// little deeper on light, so it stands out from both by the same margin.
    pub const fn values(self) -> (Rgba, Rgba) {
        let (dark, light) = match self {
            Preset::Red => (0xe5243b, 0xa8133a),
            Preset::Orange => (0xf76b15, 0xc2410c),
            Preset::Amber => (0xf5a524, 0xa16207),
            Preset::Green => (0x3fb950, 0x15803d),
            Preset::Teal => (0x2dc2b0, 0x0f766e),
            Preset::Blue => (0x4c8dff, 0x1d4ed8),
            Preset::Violet => (0x9d7bff, 0x6d28d9),
            Preset::Pink => (0xf0609e, 0xc0266d),
        };
        (opaque(dark), opaque(light))
    }

    /// Its name, in the interface's language.
    pub fn label(self) -> &'static str {
        match self {
            Preset::Red => names::red(),
            Preset::Orange => names::orange(),
            Preset::Amber => names::amber(),
            Preset::Green => names::green(),
            Preset::Teal => names::teal(),
            Preset::Blue => names::blue(),
            Preset::Violet => names::violet(),
            Preset::Pink => names::pink(),
        }
    }
}

/// The user's choice.
#[derive(Clone, Debug, PartialEq)]
pub enum Signature {
    Preset(Preset),
    /// A color of the user's own, `0xRRGGBB`, fitted to each appearance.
    Own(u32),
    /// None: each place the signature touches keeps its neutral look.
    Off,
    /// A value a newer version wrote, whatever its shape: drawn as the default, written back
    /// as it was.
    Other(toml::Value),
}

impl Default for Signature {
    fn default() -> Signature {
        Signature::Preset(Preset::Pink)
    }
}

impl Signature {
    /// The file's value (or what the user typed): a preset's key, `none`, a color (`#rrggbb`,
    /// `#rgb`, the `#` optional). Anything else is kept as it is.
    pub fn parse(text: &str) -> Signature {
        let key = text.trim().to_ascii_lowercase();
        if key == "none" {
            return Signature::Off;
        }
        if let Some(p) = Preset::ALL.into_iter().find(|p| p.key() == key) {
            return Signature::Preset(p);
        }
        match parse_hex(&key) {
            Some(rgb) => Signature::Own(rgb),
            None => Signature::Other(toml::Value::String(text.to_string())),
        }
    }

    /// As the settings file writes it (a value of another shape, as TOML writes it).
    pub fn key(&self) -> String {
        match self {
            Signature::Preset(p) => p.key().to_string(),
            Signature::Own(rgb) => format!("#{rgb:06x}"),
            Signature::Off => "none".to_string(),
            Signature::Other(toml::Value::String(text)) => text.clone(),
            Signature::Other(value) => value.to_string(),
        }
    }

    /// Its color on a1pa's dark or light palette; None: none.
    pub fn color(&self, dark: bool) -> Option<Rgba> {
        self.color_for(super::of(dark))
    }

    /// Its color on a palette, the built-in ones or one of the user's own (`own`): its dark or
    /// light value as the palette is, fitted to stand out from each of its surfaces.
    pub fn color_for(&self, p: &Palette) -> Option<Rgba> {
        self.color_on(super::contrast::is_dark(p.bg_app), &surfaces(p))
    }

    /// Its color on other surfaces (a terminal's own colors): the dark or light value, fitted
    /// to stand out from each of `under`; None: none.
    pub fn color_on(&self, dark: bool, under: &[Rgba]) -> Option<Rgba> {
        let pick = |p: Preset| {
            let (d, l) = p.values();
            if dark { d } else { l }
        };
        let base = match self {
            Signature::Preset(p) => pick(*p),
            Signature::Own(rgb) => opaque(*rgb),
            Signature::Off => return None,
            Signature::Other(_) => match Signature::default() {
                Signature::Preset(p) => pick(p),
                _ => return None,
            },
        };
        Some(fit(base, under, dark))
    }

    /// Its name, in the interface's language: the preset's, "None", or the color as written.
    pub fn label(&self) -> String {
        match self {
            Signature::Preset(p) => p.label().to_string(),
            Signature::Own(rgb) => format!("#{rgb:06x}"),
            Signature::Off => names::none().to_string(),
            Signature::Other(_) => Signature::default().label(),
        }
    }
}

impl Serialize for Signature {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        match self {
            Signature::Other(value) => value.serialize(s),
            known => s.serialize_str(&known.key()),
        }
    }
}

/// Any value reads: a string as `parse` says, another shape (a table a newer version wrote)
/// kept whole, so the file never fails to read over it.
impl<'de> Deserialize<'de> for Signature {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Signature, D::Error> {
        Ok(match toml::Value::deserialize(d)? {
            toml::Value::String(text) => Signature::parse(&text),
            other => Signature::Other(other),
        })
    }
}

/// A color as the user types it: `#rrggbb`, `#rgb`, the `#` optional; None if it is not one.
pub fn parse_hex(text: &str) -> Option<u32> {
    let hex = text.trim();
    let hex = hex.strip_prefix('#').unwrap_or(hex);
    if !hex.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    match hex.len() {
        6 => u32::from_str_radix(hex, 16).ok(),
        3 => {
            let v = u32::from_str_radix(hex, 16).ok()?;
            let (r, g, b) = ((v >> 8) & 0xf, (v >> 4) & 0xf, v & 0xf);
            Some((r * 0x11) << 16 | (g * 0x11) << 8 | (b * 0x11))
        }
        _ => None,
    }
}

/// The surfaces of a palette the signature is drawn on, opaque: the window's background, the
/// list, the composer and the cards, what floats, and the list's open row.
pub fn surfaces(p: &Palette) -> [Rgba; 5] {
    [
        p.bg_app,
        p.bg_sidebar,
        p.bg_surface,
        p.bg_raised,
        p.bg_active.over(p.bg_sidebar),
    ]
}

/// `color` with its hue kept and its lightness moved (up on a dark palette, down on a light
/// one) as little as it takes to stand out from each of `under` by `MIN_CONTRAST`; as it is if
/// it does already. Surfaces of middle lightness (a terminal's own) may leave no room that way:
/// the other way is tried, and if neither reaches it, the end that stands out most is taken.
pub fn fit(color: Rgba, under: &[Rgba], dark: bool) -> Rgba {
    let color = opaque(color.0 >> 8);
    let least = |c: Rgba| {
        under
            .iter()
            .map(|s| contrast(c, *s))
            .fold(f32::INFINITY, f32::min)
    };
    if least(color) >= MIN_CONTRAST {
        return color;
    }
    const STEPS: u32 = 200;
    let (h, s, l) = hsl(color);
    let toward = |up: bool| {
        (1..=STEPS)
            .map(move |k| {
                let t = k as f32 / STEPS as f32;
                let l = if up { l + (1.0 - l) * t } else { l * (1.0 - t) };
                from_hsl(h, s, l)
            })
            .find(|c| least(*c) >= MIN_CONTRAST)
    };
    toward(dark).or_else(|| toward(!dark)).unwrap_or_else(|| {
        let (white, black) = (opaque(0xffffff), opaque(0x000000));
        if least(white) >= least(black) {
            white
        } else {
            black
        }
    })
}

pub use super::contrast::{contrast, luminance};

/// Hue (degrees), saturation and lightness (0 to 1).
pub fn hsl(c: Rgba) -> (f32, f32, f32) {
    let x = super::contrast::Hsl::of(c);
    (x.h * 360.0, x.s, x.l)
}

fn from_hsl(h: f32, s: f32, l: f32) -> Rgba {
    super::contrast::Hsl {
        h: h.rem_euclid(360.0) / 360.0,
        s,
        l,
    }
    .rgba()
}

const fn opaque(rgb: u32) -> Rgba {
    Rgba((rgb & 0xff_ffff) << 8 | 0xff)
}

/// The names both interfaces show.
pub mod names {
    crate::texts! {
        /// The setting, in the user's own words.
        title { fr: "Couleur d'accent", en: "Accent color" }
        red { fr: "Rouge", en: "Red" }
        orange { fr: "Orange", en: "Orange" }
        amber { fr: "Ambre", en: "Amber" }
        green { fr: "Vert", en: "Green" }
        teal { fr: "Turquoise", en: "Teal" }
        blue { fr: "Bleu", en: "Blue" }
        violet { fr: "Violet", en: "Violet" }
        pink { fr: "Rose", en: "Pink" }
        none { fr: "Aucune", en: "None" }
        /// The field for a color of one's own.
        own_placeholder { fr: "#rrggbb", en: "#rrggbb" }
    }
}

#[cfg(test)]
mod tests;
