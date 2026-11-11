//! What the screen can be drawn with: whether the terminal shows 24-bit colors (found at
//! start), its own background and text (as it answers the color query, `term::query_colors`,
//! asked again when it comes back in focus), and whether the system is dark (read off the
//! drawing thread). The theme is chosen from that and the settings (`theme::choose`).

use std::sync::mpsc::Sender;

use alpaa_engine::config::{ThemeChoice, TuiTheme};

use crate::port::Msg;
use crate::theme::Rgb;

/// What the settings say of the colors: the window's theme, the terminal's, and the two colors
/// of a theme of one's own when they are given.
pub type Look = (ThemeChoice, TuiTheme, Option<(u32, u32)>);

/// What was found of the terminal and the system.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Setup {
    /// The terminal shows 24-bit colors (else only its named ones).
    pub truecolor: bool,
    /// Its background and text, as it answered the query.
    pub colors: Option<(Rgb, Rgb)>,
    /// The system's appearance, if it says.
    pub system_dark: Option<bool>,
    /// The system asks for no animations (`alpaa_engine::motion`): the waiting verb stays still.
    pub still: bool,
    /// The links on screen carry their target, for the terminal's own click (OSC 8): the
    /// settings' `[tui] links`, else what the terminal announced (`terminal_links`). Ctrl and a
    /// click opens a link in any terminal all the same.
    pub links: bool,
    /// What this terminal announced of links (`links`), on a real terminal only (None for a
    /// screen dumped or a test): the settings are followed over it while the screen runs.
    pub terminal_links: Option<bool>,
}

/// What to ask (again): the terminal's colors, the system's appearance.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Asks {
    pub colors: bool,
    pub system: bool,
}

/// What decides the colors with these settings on this terminal, to be asked: its own colors
/// (its theme; or a1pa's, dark or light as its background is, for the system's choice), and the
/// system's appearance while the terminal has not told them. Nothing is asked that would decide
/// nothing (a1pa dark or light; a terminal without 24-bit colors, drawn with its named ones).
pub fn wants(look: Look, setup: &Setup) -> Asks {
    if !setup.truecolor {
        return Asks::default();
    }
    let system = look.0 == ThemeChoice::System && look.1 == TuiTheme::A1pa;
    Asks {
        colors: look.1 == TuiTheme::Terminal || system,
        system: system && setup.colors.is_none(),
    }
}

/// The system's appearance, read on a thread of its own (a process on macOS and Linux, never on
/// the drawing thread): it comes to the screen as `Msg::SystemDark`.
pub fn ask_system(tx: Sender<Msg>) {
    let spawned = std::thread::Builder::new()
        .name("a1pa-look".into())
        .spawn(move || {
            let _ = tx.send(Msg::SystemDark(system_dark()));
        });
    if let Err(e) = spawned {
        tracing::warn!("reading the system's appearance: {e}");
    }
}

/// Whether this terminal opens links written in its sequences (OSC 8), as the terminals that do
/// announce themselves (the settings' `[tui] links` goes over it, `Setup::links`). Inside tmux
/// or screen, what the terminal outside announced says nothing of the multiplexer, which may
/// drop the sequences or let them through: off. Unknown, off: the text stays as it is, its
/// address after it.
pub fn links() -> bool {
    links_from(|k| std::env::var(k).ok())
}

pub fn links_from(env: impl Fn(&str) -> Option<String>) -> bool {
    let var = |k: &str| env(k).map(|v| v.trim().to_ascii_lowercase());
    let term = var("TERM").unwrap_or_default();
    if var("TMUX").is_some()
        || var("STY").is_some()
        || term.starts_with("screen")
        || term.starts_with("tmux")
    {
        return false;
    }
    if var("WT_SESSION").is_some() || var("KITTY_WINDOW_ID").is_some() {
        return true;
    }
    let program = var("TERM_PROGRAM").unwrap_or_default();
    if ["iterm.app", "wezterm", "vscode", "ghostty"].contains(&program.as_str()) {
        return true;
    }
    // VTE, the terminal of GNOME and others, opens them since 0.50; Konsole since 20.12 (where
    // its profile lets it: else it shows the text as it is).
    let version = |k: &str| var(k).and_then(|v| v.parse::<u32>().ok());
    if version("VTE_VERSION").is_some_and(|v| v >= 5000)
        || version("KONSOLE_VERSION").is_some_and(|v| v >= 201200)
    {
        return true;
    }
    [
        "xterm-kitty",
        "xterm-ghostty",
        "wezterm",
        "foot",
        "alacritty",
        "contour",
    ]
    .iter()
    .any(|t| term.starts_with(t))
}

/// Whether this terminal shows 24-bit colors: `A1PA_TUI_COLORS` (`truecolor`, `ansi`) says so
/// first; else what terminals announce of themselves.
pub fn truecolor() -> bool {
    truecolor_from(|k| std::env::var(k).ok(), cfg!(windows))
}

pub fn truecolor_from(env: impl Fn(&str) -> Option<String>, windows: bool) -> bool {
    let var = |k: &str| env(k).map(|v| v.trim().to_ascii_lowercase());
    match var("A1PA_TUI_COLORS").as_deref() {
        Some("truecolor" | "24bit" | "rgb") => return true,
        Some("ansi" | "16" | "256" | "none") => return false,
        _ => {}
    }
    // Inside tmux or screen, what the terminal outside announced is inherited, and says nothing
    // of the multiplexer (tmux without its `RGB` feature, screen 4 reads 24-bit colors as other
    // attributes): its named colors are safe.
    let term = var("TERM").unwrap_or_default();
    if var("TMUX").is_some()
        || var("STY").is_some()
        || term.starts_with("screen")
        || term.starts_with("tmux")
    {
        return false;
    }
    if matches!(var("COLORTERM").as_deref(), Some("truecolor" | "24bit")) {
        return true;
    }
    if var("WT_SESSION").is_some() {
        return true;
    }
    let program = var("TERM_PROGRAM").unwrap_or_default();
    if [
        "iterm.app",
        "wezterm",
        "vscode",
        "ghostty",
        "hyper",
        "tabby",
        "rio",
    ]
    .contains(&program.as_str())
    {
        return true;
    }
    if term == "dumb" {
        return false;
    }
    if term.contains("truecolor")
        || term.contains("24bit")
        || term.contains("direct")
        || [
            "xterm-kitty",
            "alacritty",
            "wezterm",
            "foot",
            "xterm-ghostty",
            "contour",
        ]
        .iter()
        .any(|t| term.starts_with(t))
    {
        return true;
    }
    // Windows' own console draws 24-bit colors through the sequences the terminal library
    // turns on (since Windows 10), with no variable to say so.
    windows && term.is_empty()
}

/// A color as a terminal answers the color query: `rgb:RRRR/GGGG/BBBB` (1 to 4 hex digits a
/// part), `rgba:…/…/…/…`, or `#rrggbb`.
pub fn parse_color(spec: &str) -> Option<Rgb> {
    let spec = spec.trim();
    if let Some(hex) = spec.strip_prefix('#') {
        return Rgb::parse(&format!("#{hex}"));
    }
    let parts = spec
        .strip_prefix("rgb:")
        .or_else(|| spec.strip_prefix("rgba:"))?;
    let mut it = parts.split('/').map(|p| {
        let digits = p.len();
        if !(1..=4).contains(&digits) {
            return None;
        }
        let v = u32::from_str_radix(p, 16).ok()?;
        let max = (1u32 << (4 * digits)) - 1;
        Some(((v * 255 + max / 2) / max) as u8)
    });
    Some(Rgb(it.next()??, it.next()??, it.next()??))
}

/// The terminal's text and background in what it answered: `ESC ] 10 ; color` and
/// `ESC ] 11 ; color`, each ended by BEL or `ESC \`.
pub fn answered(text: &str) -> (Option<Rgb>, Option<Rgb>) {
    let find = |n: &str| {
        let at = text.find(&format!("\x1b]{n};"))? + n.len() + 3;
        let rest = &text[at..];
        let end = rest.find(['\x07', '\x1b']).unwrap_or(rest.len());
        parse_color(&rest[..end])
    };
    (find("10"), find("11"))
}

/// Whether the system shows itself dark: its own setting where it has one; None: it does not
/// say (or this platform has none).
pub fn system_dark() -> Option<bool> {
    platform::dark()
}

#[cfg(windows)]
mod platform {
    #[link(name = "advapi32")]
    unsafe extern "system" {
        fn RegGetValueW(
            key: isize,
            sub_key: *const u16,
            value: *const u16,
            flags: u32,
            kind: *mut u32,
            data: *mut u8,
            len: *mut u32,
        ) -> i32;
    }

    /// `HKEY_CURRENT_USER`: a predefined handle, sign-extended as Windows defines it.
    const HKEY_CURRENT_USER: isize = 0x8000_0001_u32 as i32 as isize;
    const RRF_RT_REG_DWORD: u32 = 0x10;

    /// Windows' "apps use the light theme" choice.
    pub fn dark() -> Option<bool> {
        let key: Vec<u16> = "Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize\0"
            .encode_utf16()
            .collect();
        let name: Vec<u16> = "AppsUseLightTheme\0".encode_utf16().collect();
        let mut light: u32 = 1;
        let mut len = std::mem::size_of::<u32>() as u32;
        // SAFETY: the key and value names are NUL-terminated UTF-16 that outlive the call; the
        // data buffer is a u32 whose size is passed in `len`, and the call writes at most that
        // (RRF_RT_REG_DWORD only accepts a 4-byte value); the kind pointer may be null.
        let status = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                key.as_ptr(),
                name.as_ptr(),
                RRF_RT_REG_DWORD,
                std::ptr::null_mut(),
                (&mut light as *mut u32).cast(),
                &mut len,
            )
        };
        (status == 0).then_some(light == 0)
    }
}

#[cfg(target_os = "macos")]
mod platform {
    /// macOS' appearance: "Dark" when it is set, nothing when it is light.
    pub fn dark() -> Option<bool> {
        let out = std::process::Command::new("defaults")
            .args(["read", "-g", "AppleInterfaceStyle"])
            .output()
            .ok()?;
        Some(String::from_utf8_lossy(&out.stdout).trim() == "Dark")
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
mod platform {
    /// The desktop's color scheme, where it has one (GNOME and those that follow it).
    pub fn dark() -> Option<bool> {
        let out = std::process::Command::new("gsettings")
            .args(["get", "org.gnome.desktop.interface", "color-scheme"])
            .output()
            .ok()?;
        match String::from_utf8_lossy(&out.stdout).trim() {
            "'prefer-dark'" => Some(true),
            "'prefer-light'" => Some(false),
            _ => None,
        }
    }
}

#[cfg(not(any(windows, unix)))]
mod platform {
    pub fn dark() -> Option<bool> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env<'a>(pairs: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<String> + 'a {
        move |k| {
            pairs
                .iter()
                .find(|(key, _)| *key == k)
                .map(|(_, v)| v.to_string())
        }
    }

    #[test]
    fn truecolor_as_terminals_announce_it() {
        assert!(truecolor_from(env(&[("COLORTERM", "truecolor")]), false));
        assert!(truecolor_from(env(&[("WT_SESSION", "x")]), false));
        assert!(truecolor_from(env(&[("TERM", "xterm-kitty")]), false));
        assert!(truecolor_from(env(&[("TERM_PROGRAM", "WezTerm")]), false));
        assert!(!truecolor_from(env(&[("TERM", "xterm-256color")]), false));
        assert!(!truecolor_from(env(&[("TERM", "dumb")]), true));
        assert!(truecolor_from(env(&[]), true), "Windows' own console");
        // The override wins.
        assert!(!truecolor_from(
            env(&[("COLORTERM", "truecolor"), ("A1PA_TUI_COLORS", "ansi")]),
            false
        ));
        assert!(truecolor_from(
            env(&[("A1PA_TUI_COLORS", "truecolor")]),
            false
        ));
    }

    /// Links open where the terminal says it opens them, never inside a multiplexer nor in
    /// Windows' own console.
    #[test]
    fn links_where_terminals_open_them() {
        assert!(links_from(env(&[("WT_SESSION", "x")])));
        assert!(links_from(env(&[("TERM_PROGRAM", "vscode")])));
        assert!(links_from(env(&[("VTE_VERSION", "7600")])));
        assert!(!links_from(env(&[("VTE_VERSION", "4800")])));
        assert!(!links_from(env(&[])), "Windows' own console");
        assert!(!links_from(env(&[
            ("WT_SESSION", "x"),
            ("TMUX", "/tmp/t,1,0")
        ])));
    }

    /// tmux and screen inherit what the terminal outside announced: their named colors, unless
    /// told otherwise.
    #[test]
    fn multiplexers_are_drawn_with_named_colors() {
        let outside = [("COLORTERM", "truecolor"), ("WT_SESSION", "x")];
        for inside in [
            ("TMUX", "/tmp/tmux-1000/default,1,0"),
            ("STY", "1234.pts-0.host"),
            ("TERM", "screen-256color"),
            ("TERM", "tmux-256color"),
        ] {
            let mut pairs = outside.to_vec();
            pairs.push(inside);
            assert!(!truecolor_from(env(&pairs), false), "{inside:?}");
            assert!(!truecolor_from(env(&pairs), true), "{inside:?}");
            pairs.push(("A1PA_TUI_COLORS", "truecolor"));
            assert!(truecolor_from(env(&pairs), false), "{inside:?} told");
        }
    }

    /// The colors are asked only where they decide: the terminal's theme, or a1pa's following
    /// the system; the system's appearance only while the terminal has not told its colors.
    #[test]
    fn only_what_decides_is_asked() {
        let setup = Setup {
            truecolor: true,
            ..Setup::default()
        };
        let none = Asks::default();
        assert_eq!(
            wants((ThemeChoice::Dark, TuiTheme::A1pa, None), &setup),
            none
        );
        assert_eq!(
            wants((ThemeChoice::Light, TuiTheme::A1pa, None), &setup),
            none
        );
        let terminal = Asks {
            colors: true,
            system: false,
        };
        for app in [ThemeChoice::Dark, ThemeChoice::Light, ThemeChoice::System] {
            assert_eq!(wants((app, TuiTheme::Terminal, None), &setup), terminal);
        }
        let both = Asks {
            colors: true,
            system: true,
        };
        assert_eq!(
            wants((ThemeChoice::System, TuiTheme::A1pa, None), &setup),
            both
        );
        let told = Setup {
            colors: Some((Rgb(0, 0, 0), Rgb(255, 255, 255))),
            ..setup
        };
        assert_eq!(
            wants((ThemeChoice::System, TuiTheme::A1pa, None), &told),
            terminal
        );
        // Named colors only: nothing decides.
        let named = Setup::default();
        assert_eq!(
            wants((ThemeChoice::System, TuiTheme::Terminal, None), &named),
            none
        );
    }

    #[test]
    fn colors_as_terminals_answer_them() {
        assert_eq!(parse_color("rgb:0c0c/0c0c/0c0c"), Some(Rgb(12, 12, 12)));
        assert_eq!(parse_color("rgb:ff/80/00"), Some(Rgb(255, 128, 0)));
        assert_eq!(parse_color("rgb:f/8/0"), Some(Rgb(255, 136, 0)));
        assert_eq!(
            parse_color("rgba:ffff/ffff/ffff/ffff"),
            Some(Rgb(255, 255, 255))
        );
        assert_eq!(parse_color("#fafafa"), Some(Rgb(250, 250, 250)));
        assert_eq!(parse_color("nonsense"), None);
        let reply = "\x1b]10;rgb:cccc/cccc/cccc\x07\x1b]11;rgb:0c0c/0c0c/0c0c\x1b\\";
        assert_eq!(
            answered(reply),
            (Some(Rgb(204, 204, 204)), Some(Rgb(12, 12, 12)))
        );
        assert_eq!(answered("\x1b[?61;6c"), (None, None));
    }
}
