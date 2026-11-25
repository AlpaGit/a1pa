//! The theme: color tokens for the current appearance plus fonts, stored as a GPUI global.
//!
//! Views read it with [`ActiveTheme::theme`]: `cx.theme().text_muted`.

#[cfg(test)]
mod contrast;
mod fonts;
mod palette;
mod scale;
mod signature;
mod tokens;

use std::sync::Arc;

use gpui::{App, Global, Hsla, SharedString, WindowAppearance};

pub use scale::{TEXT_SCALES, TextScale, set_text_scale, step_text_scale, text_scale};
pub use signature::{SignatureColors, set_signature};
pub use tokens::{StyledExt, TextSize, animation_duration, motion, opacity, radius, size, space};

/// Light or dark rendering.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Appearance {
    #[default]
    Dark,
    Light,
}

impl From<WindowAppearance> for Appearance {
    fn from(appearance: WindowAppearance) -> Self {
        match appearance {
            WindowAppearance::Light | WindowAppearance::VibrantLight => Appearance::Light,
            WindowAppearance::Dark | WindowAppearance::VibrantDark => Appearance::Dark,
        }
    }
}

/// The user's preference: a fixed appearance, follow the operating system, or a theme made from
/// two colors of theirs (the background, then the accent, as `0xrrggbb`), by the maker the app
/// gives (`set_maker`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ThemeMode {
    #[default]
    Dark,
    Light,
    System,
    Custom(u32, u32),
}

impl ThemeMode {
    /// The appearance this preference means right now; for a theme of two colors, that of the
    /// theme made from them (`None` here).
    pub fn resolve(self, cx: &App) -> Option<Appearance> {
        match self {
            ThemeMode::Dark => Some(Appearance::Dark),
            ThemeMode::Light => Some(Appearance::Light),
            ThemeMode::System => Some(cx.window_appearance().into()),
            ThemeMode::Custom(..) => None,
        }
    }
}

/// What makes a theme from two colors of the user's (`ThemeMode::Custom`), given the theme
/// before it: the app's, which takes the palette from the engine, so that the terminal draws
/// the same one. Without a maker, such a theme cannot be made (the gallery has none).
pub type Maker = fn(u32, u32, &Theme) -> Theme;

struct GlobalMaker(Maker);

impl Global for GlobalMaker {}

/// Gives the maker of themes of two colors, once at start.
pub fn set_maker(maker: Maker, cx: &mut App) {
    cx.set_global(GlobalMaker(maker));
}

/// Every visual token that depends on the appearance. Colors are only defined in `palette.rs`.
#[derive(Clone, Debug, PartialEq)]
pub struct Theme {
    pub appearance: Appearance,
    /// When set, components skip their animations (AGENTS.md §4).
    pub reduce_motion: bool,
    pub font_ui: SharedString,
    pub font_mono: SharedString,
    /// Formulas (`$x^2$`): a serif with the signs of mathematics.
    pub font_math: SharedString,

    /// Window background.
    pub bg_app: Hsla,
    /// Conversation list.
    pub bg_sidebar: Hsla,
    /// Embedded surfaces: composer, cards.
    pub bg_surface: Hsla,
    /// Floating surfaces: popovers, menus, tooltips, toasts. Always paired with a shadow.
    pub bg_raised: Hsla,
    /// Translucent overlay under the pointer.
    pub bg_hover: Hsla,
    /// Translucent overlay for the active or selected row, and subtle fills.
    pub bg_active: Hsla,
    /// Translucent overlay while a control is pressed.
    pub bg_pressed: Hsla,

    pub text: Hsla,
    pub text_muted: Hsla,
    /// Placeholders, disabled text and decorations; not for text that must be read.
    pub text_faint: Hsla,
    pub text_on_accent: Hsla,

    /// The single accent: focus, primary action, selection, links, gauges.
    pub accent: Hsla,
    pub accent_hover: Hsla,
    /// The signature the user picks: a decorative touch on a few strokes and marks, never an
    /// action, a state, a text that carries meaning or a background (AGENTS.md §4). Given by
    /// the app (`set_signature`); transparent when there is none, and each place then keeps
    /// its neutral look (`Theme::signature_or`).
    pub signature: Hsla,
    /// The signature of each appearance, as the app gave it.
    pub signature_colors: SignatureColors,
    pub danger: Hsla,
    /// A wait the app gets out of on its own (a limit, a retry), as text: reads on every
    /// surface, like `danger`.
    pub warning: Hsla,
    /// What went through, what a change adds, as text: reads on every surface, like `danger`.
    pub success: Hsla,
    /// Behind the window's close button under the pointer (the platform's own convention).
    pub close_hover: Hsla,
    pub close_hover_text: Hsla,

    /// Hairlines, for the rare places where space is not enough (tables, quotes).
    pub border: Hsla,
    pub focus_ring: Hsla,
    pub scrollbar_thumb: Hsla,
    pub scrollbar_thumb_hover: Hsla,
    pub code_bg: Hsla,
    pub code_inline_bg: Hsla,
    pub selection: Hsla,
    /// Behind the words a search found, in the text where it found them.
    pub search_match: Hsla,
    /// Color of the shadow under floating surfaces.
    pub shadow: Hsla,
    /// The knob of a slider: plain white in both appearances, flat (no shadow, AGENTS.md §4).
    pub knob: Hsla,
    /// The knob's edge: none on a dark track; on a light one, a hairline at 3:1 against the
    /// knob, so the knob still shows where the track is as pale as it (WCAG 1.4.11).
    pub knob_edge: Hsla,
    /// The shades of a quantity, on the app's background (the Analytics' grid and bars): `[0]`
    /// for nothing, then four steps of one neutral hue, more is darker in the light theme and
    /// brighter in the dark one. Each step reads apart from the next and the faintest at 2:1 on
    /// the background (an ordinal ramp, checked with the dataviz validator).
    pub heat: [Hsla; 5],
    /// The parts of an agent's time (the Analytics, `timing::Part::ALL`'s order): five steps of
    /// one neutral hue, the build's the strongest (the text's own) and the thinking's the
    /// quietest, at 2:1 on the background and on what floats (a sheet, a raised surface); each
    /// reads apart from the next (an ordinal ramp,
    /// checked with the dataviz validator), and their names and times say them without the color.
    pub parts: [Hsla; 5],
    /// The colors of code in a reply (`markdown::tint`); comments take `text_faint`.
    pub syntax: Syntax,
    /// The two colors the theme was made from (`ThemeMode::Custom`); None for the built-in ones.
    pub made_from: Option<(u32, u32)>,
}

/// The colors of code, each at 4.5:1 at least on `code_bg` (WCAG AA), apart from the text's own:
/// a keyword, a string, a number (and other constants), a function's name, a type's name.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Syntax {
    pub keyword: Hsla,
    pub string: Hsla,
    pub number: Hsla,
    pub function: Hsla,
    pub kind: Hsla,
}

impl Theme {
    pub fn new(appearance: Appearance, font_ui: SharedString, font_mono: SharedString) -> Self {
        match appearance {
            Appearance::Dark => palette::dark(font_ui, font_mono),
            Appearance::Light => palette::light(font_ui, font_mono),
        }
    }

    pub fn is_dark(&self) -> bool {
        self.appearance == Appearance::Dark
    }

    /// The shadow under every floating surface (popover, menu, toast, tooltip).
    pub fn floating_shadow(&self) -> Vec<gpui::BoxShadow> {
        // Allocated: an element's style holds its shadows in a `Vec`; what paints them itself
        // takes the array (`floating_shadows`).
        self.floating_shadows().to_vec()
    }

    /// The same shadow, for what paints it itself (`Window::paint_shadows` takes a slice).
    pub fn floating_shadows(&self) -> [gpui::BoxShadow; 2] {
        use gpui::{BoxShadow, point, px};
        [
            BoxShadow {
                color: self.shadow,
                offset: point(px(0.), px(8.)),
                blur_radius: px(24.),
                spread_radius: px(-4.),
            },
            BoxShadow {
                color: self.shadow,
                offset: point(px(0.), px(1.)),
                blur_radius: px(3.),
                spread_radius: px(0.),
            },
        ]
    }
}

struct GlobalTheme(Arc<Theme>);

impl Global for GlobalTheme {}

/// Access to the current theme from any context that derefs to [`App`].
pub trait ActiveTheme {
    fn theme(&self) -> &Arc<Theme>;
}

impl ActiveTheme for App {
    fn theme(&self) -> &Arc<Theme> {
        // INVARIANT: `alpaa_ui::init` installs the global before any window opens, and nothing
        // removes it afterwards.
        &self.global::<GlobalTheme>().0
    }
}

/// Installs the default theme (dark), with fonts resolved for this machine.
pub(crate) fn init(cx: &mut App) {
    if cx.has_global::<GlobalTheme>() {
        return;
    }
    let (font_ui, font_mono, font_math) = fonts::resolve(cx);
    let theme = Theme {
        font_math,
        ..Theme::new(Appearance::Dark, font_ui, font_mono)
    };
    cx.set_global(GlobalTheme(Arc::new(theme)));
}

/// Switches every window to `appearance`, keeping fonts, the motion preference and the
/// signature (its value for that appearance, at once).
pub fn set_appearance(appearance: Appearance, cx: &mut App) {
    let current = cx.theme().clone();
    if current.appearance == appearance && current.made_from.is_none() {
        return;
    }
    let mut theme = Theme {
        // A share of the family's name, kept from the theme before.
        font_math: current.font_math.clone(),
        ..Theme::new(
            appearance,
            current.font_ui.clone(),
            current.font_mono.clone(),
        )
    }
    .with_signature(current.signature_colors);
    theme.reduce_motion = current.reduce_motion;
    signature::stop_fade(cx);
    cx.set_global(GlobalTheme(Arc::new(theme)));
    cx.refresh_windows();
}

/// Applies the user's preference. With [`ThemeMode::System`], call it again from
/// `Window::observe_window_appearance` to follow the operating system.
pub fn set_mode(mode: ThemeMode, cx: &mut App) {
    let ThemeMode::Custom(background, accent) = mode else {
        if let Some(appearance) = mode.resolve(cx) {
            set_appearance(appearance, cx);
        }
        return;
    };
    let current = cx.theme().clone();
    if current.made_from == Some((background, accent)) {
        return;
    }
    // No maker: nothing to make it with; the theme stays as it is.
    let Some(GlobalMaker(maker)) = cx.try_global::<GlobalMaker>() else {
        return;
    };
    let mut theme = Theme {
        // Shares of the families' names, kept from the theme before.
        font_math: current.font_math.clone(),
        made_from: Some((background, accent)),
        ..maker(background, accent, &current)
    }
    .with_signature(current.signature_colors);
    theme.reduce_motion = current.reduce_motion;
    signature::stop_fade(cx);
    cx.set_global(GlobalTheme(Arc::new(theme)));
    cx.refresh_windows();
}

/// Turns animations off (or back on) everywhere.
pub fn set_reduce_motion(reduce_motion: bool, cx: &mut App) {
    let current = cx.theme().clone();
    if current.reduce_motion == reduce_motion {
        return;
    }
    let mut theme = (*current).clone();
    theme.reduce_motion = reduce_motion;
    cx.set_global(GlobalTheme(Arc::new(theme)));
    cx.refresh_windows();
}
