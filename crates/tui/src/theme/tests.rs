//! Tests of the themes and of the styles they give.

use alpaa_engine::palette::Signature;

use super::*;

fn rgb_of(c: Option<Color>) -> Rgb {
    match c {
        Some(Color::Rgb(r, g, b)) => Rgb(r, g, b),
        other => panic!("a color, not {other:?}"),
    }
}

/// Terminals' own palettes, low-contrast ones included: (background, text).
const PALETTES: [(u32, u32); 9] = [
    (0x0c0c0c, 0xcccccc), // Campbell
    (0x282c34, 0xdcdfe4), // One Half Dark
    (0xfafafa, 0x383a42), // One Half Light
    (0xfdf6e3, 0x657b83), // Solarized Light
    (0x002b36, 0x839496), // Solarized Dark
    (0x2e3440, 0xd8dee9), // Nord
    (0x000000, 0xffffff),
    (0xffffff, 0x000000),
    (0x101010, 0x121212), // a text color the same as the background
];

/// Text and quiet text read (AA) on every surface they sit on, the row the keys move
/// included; surfaces show; quiet text steps back where the text leaves room.
#[test]
fn derived_text_reads_on_every_surface() {
    for (bg, fg) in PALETTES.map(|(b, f)| (Rgb::hex(b), Rgb::hex(f))) {
        let t = Theme::derived(bg, fg, None);
        let ink = t.text.map_or(fg, |c| rgb_of(Some(c)));
        let muted = rgb_of(t.muted.fg);
        let surfaces = [
            bg,
            rgb_of(t.sidebar),
            rgb_of(t.panel),
            rgb_of(t.element),
            rgb_of(t.float),
            rgb_of(t.selected.bg),
            rgb_of(t.code.bg),
        ];
        for u in surfaces {
            assert!(ink.contrast(u) >= 4.5, "{bg:?}/{fg:?}: text on {u:?}");
            assert!(muted.contrast(u) >= 4.5, "{bg:?}/{fg:?}: muted on {u:?}");
        }
        assert_eq!(rgb_of(t.selected.fg), ink, "{bg:?}: the row's own text");
        assert_ne!(rgb_of(t.panel), bg, "{bg:?}: a surface shows");
        if ink.contrast(bg) >= 9.0 {
            assert!(
                muted.contrast(bg) < ink.contrast(bg),
                "{bg:?}: muted steps back"
            );
        }
    }
}

/// The terminal's own text where it reads; painted only where it had to move.
#[test]
fn derived_text_is_the_terminals_where_it_reads() {
    let campbell = Theme::derived(Rgb::hex(0x0c0c0c), Rgb::hex(0xcccccc), None);
    assert_eq!(campbell.text, None);
    let same = Theme::derived(Rgb::hex(0x101010), Rgb::hex(0x121212), None);
    assert!(rgb_of(same.text).contrast(Rgb::hex(0x101010)) >= 4.5);
}

/// No text on an accent whose real color is unknown (the terminal's named cyan): the
/// choice of a card sits on the row's own surface there.
#[test]
fn no_text_on_an_unknown_accent() {
    let (bg, fg) = (Rgb::hex(0xfafafa), Rgb::hex(0x383a42));
    let t = Theme::derived(bg, fg, None);
    assert_eq!(t.on_accent, None);
    set(t.clone());
    let chosen = chosen();
    assert_ne!(chosen.bg, Some(t.accent));
    assert_eq!(chosen.bg, t.selected.bg);
    // Known (a palette told): the text that reads best on it.
    let mut palette = [Rgb(0, 0, 0); 16];
    palette[6] = Rgb::hex(0x0997b3);
    let t = Theme::derived(bg, fg, Some(&palette));
    let (on, accent) = (rgb_of(t.on_accent), Rgb::hex(0x0997b3));
    assert!(on.contrast(accent) >= bg.contrast(accent));
    assert!(on.contrast(accent) >= fg.contrast(accent));
    set(Theme::ansi());
}

/// Under a dialog, no cell stays lighter than the rest: a named text color is dimmed and
/// its background mixed like the others; a named background takes the backdrop's.
#[test]
fn nothing_stands_out_under_a_dialog() {
    use ratatui::buffer::Buffer;
    use ratatui::layout::Rect;
    let (bg, fg) = (Rgb::hex(0xfafafa), Rgb::hex(0x383a42));
    let t = Theme::derived(bg, fg, None);
    let panel = t.panel;
    set(t);
    let mut buf = Buffer::empty(Rect::new(0, 0, 3, 1));
    buf[(0, 0)]
        .set_fg(Color::Cyan)
        .set_bg(panel.unwrap_or_default());
    buf[(1, 0)]
        .set_fg(Color::Reset)
        .set_bg(panel.unwrap_or_default());
    buf[(2, 0)].set_fg(Color::Reset).set_bg(Color::Cyan);
    step_back(&mut buf, Rect::new(0, 0, 3, 1));
    assert_eq!(buf[(0, 0)].bg, buf[(1, 0)].bg, "a named text's background");
    assert!(buf[(0, 0)].modifier.contains(Modifier::DIM));
    assert_eq!(buf[(0, 0)].fg, Color::Cyan);
    assert_eq!(buf[(2, 0)].bg, bg.mix(Rgb(0, 0, 0), 0.16).color());
    set(Theme::ansi());
}

#[test]
fn the_own_palettes_keep_text_readable() {
    for dark in [true, false] {
        let t = Theme::own(dark);
        let rgb = |c: Option<Color>| match c {
            Some(Color::Rgb(r, g, b)) => Rgb(r, g, b),
            _ => panic!("a color"),
        };
        let (bg, panel, text) = (rgb(t.bg), rgb(t.panel), rgb(t.text));
        let muted = rgb(t.muted.fg);
        for surface in [bg, panel] {
            assert!(text.contrast(surface) >= 4.5);
            assert!(muted.contrast(surface) >= 4.5, "dark {dark}: muted");
        }
    }
}

#[test]
fn the_theme_follows_the_settings_and_the_terminal() {
    use crate::look::Setup;
    let dark_terminal = Some((Rgb::hex(0x0c0c0c), Rgb::hex(0xcccccc)));
    let light_terminal = Some((Rgb::hex(0xfafafa), Rgb::hex(0x383a42)));
    let truecolor = |colors| Setup {
        truecolor: true,
        colors,
        ..Setup::default()
    };
    // No 24-bit color: the named ones, whatever the settings.
    let plain = Setup::default();
    assert_eq!(
        choose((ThemeChoice::Dark, TuiTheme::A1pa, None), &plain),
        Theme::ansi()
    );
    assert_eq!(
        choose((ThemeChoice::Dark, TuiTheme::Terminal, None), &plain),
        Theme::ansi()
    );
    // a1pa's: dark and light as set; the system's from the terminal's background, else the
    // system's own, else dark.
    let s = truecolor(None);
    assert_eq!(
        choose((ThemeChoice::Dark, TuiTheme::A1pa, None), &s),
        Theme::own(true)
    );
    assert_eq!(
        choose((ThemeChoice::Light, TuiTheme::A1pa, None), &s),
        Theme::own(false)
    );
    assert_eq!(
        choose((ThemeChoice::System, TuiTheme::A1pa, None), &s),
        Theme::own(true)
    );
    let lit = truecolor(light_terminal);
    assert_eq!(
        choose((ThemeChoice::System, TuiTheme::A1pa, None), &lit),
        Theme::own(false)
    );
    let sys = Setup {
        system_dark: Some(false),
        ..truecolor(None)
    };
    assert_eq!(
        choose((ThemeChoice::System, TuiTheme::A1pa, None), &sys),
        Theme::own(false)
    );
    // The terminal's: its shades when it answered, its named colors when it did not.
    let t = choose(
        (ThemeChoice::Light, TuiTheme::Terminal, None),
        &truecolor(dark_terminal),
    );
    assert!(t.panel.is_some() && t.bg.is_none());
    assert_eq!(
        choose((ThemeChoice::Light, TuiTheme::Terminal, None), &s),
        Theme::ansi()
    );
    // A theme of one's own: the window's, made by the engine from its two colors.
    let colors = (0x2e3440, 0x88c0d0);
    assert_eq!(
        choose((ThemeChoice::Custom, TuiTheme::A1pa, Some(colors)), &s),
        Theme::painted(&alpaa_engine::palette::own(colors.0, colors.1).palette)
    );
    assert_ne!(
        choose((ThemeChoice::Custom, TuiTheme::A1pa, Some(colors)), &s),
        Theme::own(true)
    );
}

/// a1pa's palettes as the terminal paints them: the text and quiet text read at AA on every
/// surface, and the surfaces are shades of the background, not slabs.
#[test]
fn the_own_palettes_read_well_in_a_terminal() {
    for dark in [true, false] {
        let t = Theme::own(dark);
        let rgb = |c: Option<Color>| match c {
            Some(Color::Rgb(r, g, b)) => Rgb(r, g, b),
            _ => panic!("a color"),
        };
        let bg = rgb(t.bg);
        for surface in [t.bg, t.sidebar, t.panel, t.float, t.selected.bg] {
            let s = rgb(surface);
            assert!(rgb(t.text).contrast(s) >= 4.5, "dark {dark}: text");
            assert!(
                rgb(t.muted.fg).contrast(s) >= 4.5,
                "dark {dark}: quiet text"
            );
            // The row the keys move stands out a little more than a surface.
            assert!(s.contrast(bg) < 1.6, "dark {dark}: a shade, not a slab");
        }
    }
}

#[test]
fn named_switch_values() {
    assert_eq!(Theme::named("ansi"), Theme::ansi());
    assert_eq!(Theme::named("nonsense"), Theme::ansi());
    assert_eq!(Theme::named("a1pa-light"), Theme::own(false));
    assert!(Theme::named("terminal:#0c0c0c:#cccccc").panel.is_some());
    assert_eq!(Rgb::parse("#0a0B0c"), Some(Rgb(10, 11, 12)));
    assert_eq!(Rgb::parse("0a0b0c"), None);
    let blue = Theme::named("a1pa-dark,blue");
    assert_eq!(blue, Theme::own(true).signed(&Signature::parse("blue")));
    assert_eq!(Theme::named("ansi,none").signature, None);
}
