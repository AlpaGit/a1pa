//! Every style the terminal uses, in one place (AGENTS.md §4: no style written in a view), by
//! role: the background, the surfaces that rise above it (the list, the composer, a message of
//! the user's, a dialog), the text and what steps back, the one accent, the states (attention,
//! failure, success), the diff's two sides, code.
//!
//! Three ways fill the roles (`choose`):
//! - a1pa's own palettes, the window's values (`alpaa_engine::palette`), in 24-bit color: the
//!   default, dark or light as the window's setting says (`Theme::own`);
//! - shades of the terminal's own background and text, as it answers when asked, when the
//!   terminal's setting asks for them (`[tui] theme = "terminal"`, `Theme::derived`);
//! - the terminal's named colors, where it shows no 24-bit color or did not answer
//!   (`Theme::ansi`). There a surface has no color of its own: the bar at its left and the space
//!   around it make it, and code has none either (a quiet gutter marks a block). Quiet text is
//!   the terminal's own text dimmed, never a fixed gray that some palettes make the background's
//!   color: it carries what can step back (dates, hints, labels), never what must be read; a
//!   selection is reversed.
//!
//! The diff's colors mark its signs, not its text (named reds and greens fall short of AA on
//! some palettes). The signature color the user picks is drawn as each way allows (`signature`).

mod build;
mod rgb;
mod signature;
#[cfg(test)]
mod tests;

#[cfg(not(test))]
use std::sync::RwLock;

use alpaa_engine::config::{ThemeChoice, TuiTheme};
use ratatui::style::{Color, Modifier, Style};

pub use rgb::Rgb;
pub use signature::{named_signature, swatch};

/// The roles, as styles. A surface or a background that is `None` is the terminal's own.
#[derive(Clone, Debug, PartialEq)]
pub struct Theme {
    /// Behind everything; None: the terminal's own (nothing is painted).
    pub bg: Option<Color>,
    /// The list of conversations' surface.
    pub sidebar: Option<Color>,
    /// What rises a step: the composer, a message of the user's, a card.
    pub panel: Option<Color>,
    /// A step more: the row the keys move, inline code, the choice of a card.
    pub element: Option<Color>,
    /// What floats over the rest for a moment: a dialog.
    pub float: Option<Color>,
    /// Body text; None: the terminal's own.
    pub text: Option<Color>,
    /// What steps back: dates, hints, states, labels.
    pub muted: Style,
    /// Quiet lines: a dialog's edge on a terminal without surfaces, a bar that steps back.
    pub border: Style,
    /// The one accent: the composer's bar, a user's message, what is chosen.
    pub accent: Color,
    /// Text on the accent (a choice highlighted on a surface of the accent's color).
    pub on_accent: Option<Color>,
    pub warning: Color,
    pub error: Color,
    pub success: Color,
    pub diff_add: Color,
    pub diff_remove: Color,
    /// A code block's background, and its text.
    pub code: Style,
    /// The row the keys move, in a list.
    pub selected: Style,
    /// How what is under a dialog steps back; None: dimmed by the terminal (its named colors
    /// can't be mixed).
    pub backdrop: Option<Backdrop>,
    /// The signature color the user picks (`Theme::signed`, red by default): the composer's bar,
    /// the open conversation's bar, the mark's "1"; None: the accent there, as without one.
    pub signature: Option<Color>,
    /// The palette of a1pa's this theme paints (built in, or one of the user's own), which the
    /// signature is fitted to; None for the terminal's own colors.
    pub palette: Option<alpaa_engine::palette::Palette>,
}

/// What is under a dialog, moved `amount` toward `toward`; the terminal's own colors are `bg`
/// and `fg` there.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Backdrop {
    pub toward: Rgb,
    pub amount: f32,
    pub bg: Rgb,
    pub fg: Rgb,
}

#[cfg(not(test))]
static CURRENT: RwLock<Option<Theme>> = RwLock::new(None);

#[cfg(test)]
thread_local! {
    /// Under test, each test's own theme: tests run side by side and draw with different ones.
    static LOCAL: std::cell::RefCell<Option<Theme>> = const { std::cell::RefCell::new(None) };
}

/// Counts the themes set: what was drawn with an earlier one is drawn again.
static GENERATION: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// The number of the theme in use (it changes with each `set`).
pub fn generation() -> u64 {
    GENERATION.load(std::sync::atomic::Ordering::Relaxed)
}

/// The theme for the settings and what was found of the terminal: the terminal's named colors
/// where it shows no 24-bit color; else a1pa's palettes, dark or light as the window's setting
/// says (the system's: the terminal's background when it answered, else the system's own), or
/// shades of the terminal's colors when the terminal's setting asks for them and it answered.
pub fn choose((app, tui, own): crate::look::Look, setup: &crate::look::Setup) -> Theme {
    if !setup.truecolor {
        return Theme::ansi();
    }
    match tui {
        TuiTheme::Terminal => match setup.colors {
            Some((bg, fg)) => Theme::derived(bg, fg, None),
            None => Theme::ansi(),
        },
        TuiTheme::A1pa => {
            // A theme of one's own: the window's palette, made by the engine from its colors.
            if let (ThemeChoice::Custom, Some((background, accent))) = (app, own) {
                return Theme::painted(&alpaa_engine::palette::own(background, accent).palette);
            }
            let dark = match app {
                // One's own without its colors: the default, as the window draws it.
                ThemeChoice::Dark | ThemeChoice::Custom => true,
                ThemeChoice::Light => false,
                // The system's: dark or light as the terminal is.
                ThemeChoice::System => setup
                    .colors
                    .map(|(bg, _)| bg.luminance() < 0.5)
                    .or(setup.system_dark)
                    .unwrap_or(true),
            };
            Theme::own(dark)
        }
    }
}

/// The theme every style is drawn with from now on.
pub fn set(theme: Theme) {
    GENERATION.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    #[cfg(test)]
    {
        LOCAL.with(|l| *l.borrow_mut() = Some(theme));
    }
    #[cfg(not(test))]
    if let Ok(mut t) = CURRENT.write() {
        *t = Some(theme);
    }
}

/// The theme in use (the terminal's named colors, unless `set` said otherwise).
pub fn current() -> Theme {
    with(Theme::clone)
}

fn with<T>(f: impl FnOnce(&Theme) -> T) -> T {
    #[cfg(test)]
    let theme = LOCAL.with(|l| l.borrow().clone());
    #[cfg(not(test))]
    let theme = CURRENT.read().ok().and_then(|t| t.clone());
    f(&theme.unwrap_or_else(Theme::ansi))
}

/// Body text.
pub fn text() -> Style {
    with(|t| t.text.map_or(Style::new(), |c| Style::new().fg(c)))
}

/// What steps back: dates, hints, states, group labels.
pub fn faint() -> Style {
    with(|t| t.muted)
}

pub fn accent() -> Style {
    with(|t| Style::new().fg(t.accent))
}

/// The two ends of the waiting verb's shimmer: the signature (the faint text without one), and
/// the brightest letter of the band, that color taken most of the way toward the body text
/// (lighter on a dark theme, deeper on a light one), when they are 24-bit colors (letters lit
/// between them); None on a terminal's named colors, which can't be mixed: the verb stays still.
pub fn shimmer_ends() -> Option<(Rgb, Rgb)> {
    with(|t| {
        let base = match (t.signature, t.muted.fg) {
            (Some(Color::Rgb(r, g, b)), _) => Rgb(r, g, b),
            (None, Some(Color::Rgb(r, g, b))) => Rgb(r, g, b),
            _ => return None,
        };
        match t.text {
            Some(Color::Rgb(r, g, b)) => Some((base, base.mix(Rgb(r, g, b), 0.6))),
            _ => None,
        }
    })
}

/// The waiting line's still verb and its turning mark: the signature in 24-bit colors (the
/// user's choice, AGENTS.md §4), the faint text elsewhere.
pub fn waiting() -> Style {
    signed_or(faint())
}

/// The signature's touch (AGENTS.md §4): a bar, a mark, never an action or a state; the
/// accent where there is none.
pub fn signature() -> Style {
    with(|t| Style::new().fg(t.signature.unwrap_or(t.accent)))
}

/// `or` in the signature where the terminal draws it in 24-bit colors (the model panel's level
/// and the filled part of its slider), else `or` as it is: a named color stays for marks.
pub fn signed_or(or: Style) -> Style {
    with(|t| match t.signature {
        Some(c @ Color::Rgb(..)) => or.fg(c),
        _ => or,
    })
}

pub fn strong() -> Style {
    Style::new().add_modifier(Modifier::BOLD)
}

pub fn italic() -> Style {
    Style::new().add_modifier(Modifier::ITALIC)
}

pub fn struck() -> Style {
    Style::new().add_modifier(Modifier::CROSSED_OUT)
}

pub fn link() -> Style {
    Style::new().add_modifier(Modifier::UNDERLINED)
}

/// Code, inline and in blocks.
pub fn code() -> Style {
    with(|t| t.code)
}

/// Whether code has a background of its own (else a block has a quiet gutter).
pub fn code_has_background() -> bool {
    with(|t| t.code.bg.is_some())
}

/// Code within a sentence: on its background, else by its weight.
pub fn inline_code() -> Style {
    with(|t| match t.code.bg {
        Some(_) => t.code,
        None => Style::new().add_modifier(Modifier::BOLD),
    })
}

/// The language over a code block.
pub fn code_label() -> Style {
    with(|t| t.code.patch(t.muted))
}

/// The highlighted row of a list.
pub fn selected() -> Style {
    with(|t| t.selected)
}

/// What needs the user: the mark before a failure.
pub fn alert() -> Style {
    with(|t| Style::new().fg(t.error).add_modifier(Modifier::BOLD))
}

/// A wait the app gets out of on its own (a limit, a retry), an approval asked: its mark.
pub fn warning() -> Style {
    with(|t| Style::new().fg(t.warning))
}

pub fn success() -> Style {
    with(|t| Style::new().fg(t.success))
}

pub fn diff_add() -> Style {
    with(|t| Style::new().fg(t.diff_add))
}

pub fn diff_remove() -> Style {
    with(|t| Style::new().fg(t.diff_remove))
}

/// The words looked for, in a search result.
pub fn found() -> Style {
    Style::new().add_modifier(Modifier::BOLD | Modifier::UNDERLINED)
}

/// The edge of what floats on a terminal without surfaces; a bar that steps back.
pub fn edge() -> Style {
    with(|t| t.border)
}

/// A key in a hint ("Ctrl+K" of "Ctrl+K commands"): the text's own color, where what it does
/// is quiet.
pub fn key() -> Style {
    text()
}

/// Behind everything: the terminal's own, unless the theme paints one.
pub fn background() -> Style {
    with(|t| t.bg.map_or(Style::new(), |c| Style::new().bg(c)))
}

/// A surface that rises a step (nothing on a terminal without surfaces).
pub fn panel() -> Style {
    with(|t| match t.panel {
        Some(c) => Style::new().bg(c),
        None => Style::new(),
    })
}

/// The list of conversations' surface.
pub fn sidebar() -> Style {
    with(|t| match t.sidebar {
        Some(c) => Style::new().bg(c),
        None => Style::new(),
    })
}

/// What is under a dialog steps back: moved toward the backdrop's color where colors can be
/// mixed; a named text color dimmed by the terminal (its hue is kept), a named background
/// (which can't be mixed) the backdrop's own, so that no cell stands out lighter.
pub fn step_back(buf: &mut ratatui::buffer::Buffer, area: ratatui::layout::Rect) {
    let backdrop = with(|t| t.backdrop);
    let Some(b) = backdrop else {
        buf.set_style(area, Modifier::DIM);
        return;
    };
    let toward = |c: Color, own: Rgb| -> Option<Color> {
        let rgb = match c {
            Color::Rgb(r, g, bl) => Rgb(r, g, bl),
            Color::Reset => own,
            _ => return None,
        };
        Some(rgb.mix(b.toward, b.amount).color())
    };
    for y in area.top()..area.bottom() {
        for x in area.left()..area.right() {
            let cell = &mut buf[(x, y)];
            match toward(cell.fg, b.fg) {
                Some(fg) => cell.fg = fg,
                None => cell.modifier |= Modifier::DIM,
            }
            cell.bg = toward(cell.bg, b.bg).unwrap_or_else(|| b.bg.mix(b.toward, b.amount).color());
        }
    }
}

/// What floats (a dialog): its own surface, else the background (it then draws its edge).
pub fn float() -> Style {
    with(|t| match t.float.or(t.bg) {
        Some(c) => Style::new().bg(c),
        None => Style::new(),
    })
}

/// Whether surfaces have a color of their own (else a dialog draws its edge).
pub fn has_panels() -> bool {
    with(|t| t.panel.is_some())
}

/// A step above a surface: a choice on a card, the bar of a pill.
pub fn element() -> Style {
    with(|t| match t.element {
        Some(c) => Style::new().bg(c),
        None => Style::new().add_modifier(Modifier::REVERSED),
    })
}

/// A choice highlighted: on the accent where surfaces have colors, reversed elsewhere.
pub fn chosen() -> Style {
    with(|t| match (t.panel, t.on_accent) {
        (Some(_), Some(on)) => Style::new()
            .bg(t.accent)
            .fg(on)
            .add_modifier(Modifier::BOLD),
        // The accent's real color unknown (the terminal's named one): no text on it.
        (Some(_), None) => t.selected.add_modifier(Modifier::BOLD),
        _ => Style::new().add_modifier(Modifier::REVERSED | Modifier::BOLD),
    })
}
