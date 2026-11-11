//! The themes the terminal paints with: its named colors, shades of its own colors, and
//! a1pa's palettes.

use alpaa_engine::palette::Signature;
use ratatui::style::{Color, Modifier, Style};

use super::{Backdrop, Rgb, Theme};

/// Contrast text keeps on what it sits on (WCAG AA).
const READS: f32 = 4.5;

/// The surfaces made from the terminal's background, a few percent toward its text (`ink`).
struct Shades {
    bg: Rgb,
    panel: Rgb,
    element: Rgb,
    float: Rgb,
    selected: Rgb,
    code: Rgb,
}

impl Shades {
    fn of(bg: Rgb, ink: Rgb, dark: bool) -> Shades {
        let step = |on_dark: f32, on_light: f32| bg.mix(ink, if dark { on_dark } else { on_light });
        Shades {
            bg,
            panel: step(0.07, 0.05),
            element: step(0.14, 0.10),
            float: step(0.11, 0.08),
            selected: step(0.18, 0.12),
            code: step(0.05, 0.035),
        }
    }

    /// Everything text is drawn on, the background included.
    fn under_text(&self) -> [Rgb; 6] {
        [
            self.bg,
            self.panel,
            self.element,
            self.float,
            self.selected,
            self.code,
        ]
    }
}

impl Theme {
    /// The terminal's named colors only: where it shows no 24-bit color.
    pub fn ansi() -> Theme {
        Theme {
            bg: None,
            sidebar: None,
            panel: None,
            element: None,
            float: None,
            text: None,
            muted: Style::new().add_modifier(Modifier::DIM),
            border: Style::new().add_modifier(Modifier::DIM),
            accent: Color::Cyan,
            on_accent: None,
            warning: Color::Yellow,
            error: Color::Red,
            success: Color::Green,
            diff_add: Color::Green,
            diff_remove: Color::Red,
            // No background of its own: the palette's black is the background on some dark
            // palettes and a heavy slab on light ones. A quiet gutter marks a block, weight a word.
            code: Style::new(),
            selected: Style::new().add_modifier(Modifier::REVERSED),
            backdrop: None,
            signature: None,
            palette: None,
        }
        .signed(&Signature::default())
    }

    /// Shades between the terminal's own background and text (as it reports them): surfaces a
    /// few percent toward the text, quiet text toward the background, the states from its
    /// palette when known (else its named colors). Nothing is painted behind the text.
    ///
    /// Text reads (AA) on every surface it sits on: the terminal's own where it does; else, a
    /// text too close to its background (a low-contrast palette, a text color the same as the
    /// background), moved toward white or black, whichever stands further from the background,
    /// until it reads, and the surfaces made from it. Quiet text steps back as far as it still
    /// reads there too. Text is never put on the accent unless its real color is known.
    pub fn derived(bg: Rgb, fg: Rgb, palette: Option<&[Rgb; 16]>) -> Theme {
        let dark = bg.luminance() < 0.5;
        let named = |k: usize, fallback: Color| palette.map_or(fallback, |p| p[k].color());
        let (white, black) = (Rgb(255, 255, 255), Rgb(0, 0, 0));
        let pole = if white.contrast(bg) >= black.contrast(bg) {
            white
        } else {
            black
        };
        let (ink, s) = (0..=20)
            .map(|k| {
                let ink = fg.mix(pole, k as f32 / 20.0);
                (ink, Shades::of(bg, ink, dark))
            })
            .find(|(ink, s)| s.under_text().iter().all(|u| ink.contrast(*u) >= READS))
            .unwrap_or_else(|| (pole, Shades::of(bg, pole, dark)));
        let under = s.under_text();
        let reads = |c: Rgb| {
            under
                .iter()
                .map(|u| c.contrast(*u))
                .fold(f32::MAX, f32::min)
        };
        // As quiet as it still reads: AA where the text allows it, else as the text.
        let floor = reads(ink).min(READS);
        let muted = (0..=45)
            .rev()
            .map(|k| ink.mix(bg, k as f32 / 100.0))
            .find(|m| reads(*m) >= floor)
            .unwrap_or(ink);
        let on_accent = palette.map(|p| {
            let a = p[6];
            if bg.contrast(a) >= ink.contrast(a) {
                bg
            } else {
                ink
            }
            .color()
        });
        Theme {
            bg: None,
            sidebar: Some(s.panel.color()),
            panel: Some(s.panel.color()),
            element: Some(s.element.color()),
            float: Some(s.float.color()),
            text: (ink != fg).then(|| ink.color()),
            muted: Style::new().fg(muted.color()),
            border: Style::new().fg(bg.mix(ink, 0.28).color()),
            accent: named(6, Color::Cyan),
            on_accent,
            warning: named(3, Color::Yellow),
            error: named(1, Color::Red),
            success: named(2, Color::Green),
            diff_add: named(2, Color::Green),
            diff_remove: named(1, Color::Red),
            code: Style::new().bg(s.code.color()),
            selected: Style::new().bg(s.selected.color()).fg(ink.color()),
            backdrop: Some(Backdrop {
                toward: Rgb(0, 0, 0),
                amount: if dark { 0.45 } else { 0.16 },
                bg,
                fg: ink,
            }),
            signature: None,
            palette: None,
        }
        .signed(&Signature::default())
    }

    /// a1pa's own palettes, the window's (`alpaa_engine::palette`): near-black and strictly
    /// neutral by default, white for the light one; the accent is the text's own brightest tone.
    /// Each role takes the token the window uses for the same thing: the list on the sidebar's,
    /// the composer and the cards on the surface's, a dialog on the raised one, the row the keys
    /// move on the active overlay, quiet strokes on the scrollbar's.
    pub fn own(dark: bool) -> Theme {
        Theme::painted(alpaa_engine::palette::of(dark))
    }

    /// A palette of a1pa's, the built-in ones or one made from two colors of the user's (the
    /// window's theme of one's own, `alpaa_engine::palette::own`), in the roles of `own`.
    pub fn painted(p: &alpaa_engine::palette::Palette) -> Theme {
        // Dark where white text reads better on its page, as the engine decides it.
        let dark = alpaa_engine::palette::contrast::is_dark(p.bg_app);
        let rgb = |c: alpaa_engine::palette::Rgba| {
            let c = c.over(p.bg_app);
            Rgb(c.red(), c.green(), c.blue())
        };
        let on =
            |c: alpaa_engine::palette::Rgba, under: alpaa_engine::palette::Rgba| rgb(c.over(under));
        let c = |c: alpaa_engine::palette::Rgba| rgb(c).color();
        Theme {
            bg: Some(c(p.bg_app)),
            sidebar: Some(c(p.bg_sidebar)),
            panel: Some(c(p.bg_surface)),
            element: Some(on(p.bg_active, p.bg_surface).color()),
            float: Some(c(p.bg_raised)),
            text: Some(c(p.text)),
            // One level steps back in a terminal (dates, hints, states, labels): the faint text,
            // as far from the text as the window's faintest, and readable on every surface.
            muted: Style::new().fg(c(p.text_faint)),
            border: Style::new().fg(c(p.scrollbar_thumb_hover)),
            accent: c(p.accent),
            on_accent: Some(c(p.text_on_accent)),
            warning: c(p.warning),
            error: c(p.danger),
            success: c(p.success),
            diff_add: c(p.success),
            diff_remove: c(p.danger),
            code: Style::new().bg(c(p.code_bg)),
            selected: Style::new()
                .bg(on(p.bg_active, p.bg_raised).color())
                .fg(c(p.text)),
            // What floats darkens the rest, as the window's shadow does.
            backdrop: Some(Backdrop {
                toward: Rgb(0, 0, 0),
                amount: if dark { 0.45 } else { 0.16 },
                bg: rgb(p.bg_app),
                fg: rgb(p.text),
            }),
            signature: None,
            // Copied with the theme: thirty-odd colors, read by the signature.
            palette: Some(*p),
        }
        .signed(&Signature::default())
    }

    /// From a development switch's value: `ansi`, `terminal:#rrggbb:#rrggbb` (background, text),
    /// `a1pa-dark`, `a1pa-light`, each with `,` and a signature color if wanted (`a1pa-dark,blue`,
    /// `ansi,none`). Anything else: the default.
    pub fn named(name: &str) -> Theme {
        let (name, signature) = match name.trim().split_once(',') {
            Some((name, signature)) => (name, Signature::parse(signature)),
            None => (name.trim(), Signature::default()),
        };
        if let Some(rest) = name.strip_prefix("terminal:") {
            let mut parts = rest.split(':').filter_map(Rgb::parse);
            if let (Some(bg), Some(fg)) = (parts.next(), parts.next()) {
                return Theme::derived(bg, fg, None).signed(&signature);
            }
        }
        match name {
            "a1pa-dark" => Theme::own(true),
            "a1pa-light" => Theme::own(false),
            _ => Theme::ansi(),
        }
        .signed(&signature)
    }
}
