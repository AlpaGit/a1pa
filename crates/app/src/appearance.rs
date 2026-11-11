//! How the window looks: the interface's language and the theme (kept as chosen, cycled from
//! the palette, or asked by a capture), and the window's size and options.

use alpaa_engine::config::ThemeChoice;
use alpaa_ui::{ActiveTheme, ThemeMode};
use gpui::{App, Bounds, Entity, TitlebarOptions, WindowBounds, WindowOptions, px, size};

use crate::model::Model;
use crate::{screen, settings, strings, workspace};

/// The interface's language: kept, and every window drawn again in it.
pub fn set_language(
    choice: alpaa_engine::lang::LanguageChoice,
    model: &Entity<Model>,
    cx: &mut App,
) {
    alpaa_engine::lang::set(alpaa_engine::lang::resolve(choice));
    model.read(cx).engine.set_config(|c| c.language = choice);
    cx.refresh_windows();
}

/// Sets the theme and keeps the choice.
pub fn set_theme(mode: ThemeMode, model: &Entity<Model>, cx: &mut App) {
    alpaa_ui::theme::set_mode(mode, cx);
    // The signature fitted to the palette now drawn.
    let signature = model.read(cx).engine.config().signature();
    let made_from = cx.theme().made_from;
    alpaa_ui::theme::set_signature(
        settings::signature::signature_colors(&signature, made_from),
        cx,
    );
    let choice = match mode {
        ThemeMode::Dark => ThemeChoice::Dark,
        ThemeMode::Light => ThemeChoice::Light,
        ThemeMode::System => ThemeChoice::System,
        ThemeMode::Custom(..) => ThemeChoice::Custom,
    };
    model.read(cx).engine.set_config(|c| {
        c.theme = choice;
        if let ThemeMode::Custom(background, accent) = mode {
            // Written as the user reads them: two short words in the settings file.
            c.theme_colors = Some(alpaa_engine::config::ThemeColors {
                background: format!("#{background:06x}"),
                accent: format!("#{accent:06x}"),
            });
        }
    });
    cx.refresh_windows();
}

/// Dark, then light, then system, then one's own (once its colors are given), then dark again.
pub fn cycle_theme(model: &Entity<Model>, cx: &mut App) {
    let config = model.read(cx).engine.config();
    let next = match (config.theme, config.custom_theme()) {
        (ThemeChoice::Dark, _) => ThemeMode::Light,
        (ThemeChoice::Light, _) => ThemeMode::System,
        (ThemeChoice::System, Some((background, accent))) => ThemeMode::Custom(background, accent),
        (ThemeChoice::System | ThemeChoice::Custom, _) => ThemeMode::Dark,
    };
    set_theme(next, model, cx);
}

/// The theme a capture asks for (`A1PA_THEME_COLORS`: `#background/#accent`, a theme of one's
/// own; else `A1PA_THEME`), else the one in the settings.
pub(crate) fn theme_mode(
    theme_env: Option<&str>,
    config: &alpaa_engine::config::Config,
) -> ThemeMode {
    let read = alpaa_engine::palette::signature::parse_hex;
    let captured = std::env::var("A1PA_THEME_COLORS").ok().and_then(|v| {
        let (background, accent) = v.split_once('/')?;
        Some(ThemeMode::Custom(read(background)?, read(accent)?))
    });
    if let Some(mode) = captured {
        return mode;
    }
    match theme_env {
        Some("light") => ThemeMode::Light,
        Some("dark") => ThemeMode::Dark,
        _ => match (config.theme, config.custom_theme()) {
            (ThemeChoice::Dark, _) => ThemeMode::Dark,
            (ThemeChoice::Light, _) => ThemeMode::Light,
            (ThemeChoice::System, _) => ThemeMode::System,
            (ThemeChoice::Custom, Some((background, accent))) => {
                ThemeMode::Custom(background, accent)
            }
            // Its colors not given (or not colors): the default theme.
            (ThemeChoice::Custom, None) => ThemeMode::Dark,
        },
    }
}

/// The window's size in logical pixels (`A1PA_WINDOW`: `1200x800`).
pub(crate) fn window_size(window_env: Option<&str>) -> (f32, f32) {
    window_env
        .and_then(|s| s.split_once('x'))
        .and_then(|(w, h)| Some((w.parse::<f32>().ok()?, h.parse::<f32>().ok()?)))
        .unwrap_or((1200., 800.))
}

/// The window's options, at its size. A capture's window is built hidden: `screen::show_unseen`
/// shows it where the user never meets it.
pub(crate) fn window_options(window_env: Option<&str>, cx: &App) -> WindowOptions {
    let (w, h) = window_size(window_env);
    let bounds = Bounds::centered(None, size(px(w), px(h)), cx);
    WindowOptions {
        show: !screen::capture(),
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        titlebar: Some(TitlebarOptions {
            title: Some(strings::app().into()),
            appears_transparent: true,
            traffic_light_position: None,
        }),
        window_min_size: Some(size(
            alpaa_ui::size::WINDOW_MIN_W,
            alpaa_ui::size::WINDOW_MIN_H,
        )),
        app_id: Some("a1pa".into()),
        // Who draws the frame, per platform (on Wayland, a1pa itself).
        window_decorations: workspace::decorations_asked(),
        ..Default::default()
    }
}
