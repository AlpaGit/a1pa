//! `alpaa_ui`: a1pa's design system (lot L6).
//!
//! - [`theme`]: tokens as a GPUI global. Views read `cx.theme().text_muted`, spacing from
//!   [`space`], sizes from [`TextSize`], radii from [`radius`].
//! - Components: [`Button`], [`IconButton`], [`Tooltip`], [`Popover`], [`Menu`], [`Toast`],
//!   [`Gauge`], [`Kbd`], [`Divider`], [`ScrollArea`], [`Icon`].
//! - [`TextArea`]: the multi-line input of the composer.
//! - [`Markdown`]: CommonMark rendered to native elements, parsed once per change.
//!
//! Setup, once: `Application::new().with_assets(alpaa_ui::Assets)`, then `alpaa_ui::init(cx)`
//! before opening windows, and `.focus_navigation()` on each window's root element, with
//! [`autoscroll::layer`] as its first child (the middle button's autoscroll).

mod assets;
pub mod autoscroll;
mod brand;
pub mod components;
pub mod focus;
pub mod hints;
mod icon;
pub mod markdown;
pub mod scrollbar;
pub mod strings;
pub mod text_area;
pub mod theme;

pub use assets::Assets;
pub use autoscroll::Autoscroll;
pub use brand::{Brand, BrandMark};
pub use components::button::{Button, ButtonSize, ButtonVariant};
pub use components::divider::Divider;
pub use components::dropdown::Dropdown;
pub use components::gauge::Gauge;
pub use components::hairline::{fading_hairline, signature_edge};
pub use components::icon_button::{IconButton, IconButtonShape};
pub use components::kbd::Kbd;
pub use components::kbd::shortcut_text;
pub use components::menu::{Menu, MenuDismissed, MenuEntry, MenuItem};
pub use components::one_line::OneLine;
pub use components::pointer_menu::{Pointed, PointerMenu, context_menu_open, point_at, pointed};
pub use components::popover::{
    Popover, floating, floating_above, floating_above_end, floating_end,
};
pub use components::scroll_area::ScrollArea;
pub use components::segmented::Segmented;
pub use components::step_slider::StepSlider;
pub use components::swatch::Swatch;
pub use components::switch::Switch;
pub use components::toast::Toast;
pub use components::tooltip::Tooltip;
pub use components::type_ahead::{typed_letter, typed_to};
pub use focus::{FocusNavigation, focus_visible};
pub use hints::{Renamed, keys_for, set_renamed, set_shortcut_hints, shortcut_hints, shown_keys};
pub use icon::{Icon, IconName, IconSize};
pub use markdown::Markdown;
pub use text_area::{Fold, Piece, TextArea, TextAreaEvent};
pub use theme::{
    ActiveTheme, Appearance, StyledExt, TextSize, Theme, ThemeMode, motion, opacity, radius, size,
    space,
};

use gpui::App;

/// Installs the theme (dark by default) and the key bindings of every component. Call it once,
/// before opening the first window.
pub fn init(cx: &mut App) {
    theme::init(cx);
    focus::init(cx);
    autoscroll::init(cx);
    bind_keys(cx);
}

/// Every key the components bind, in their order: at the start, and again after the app clears
/// the keymap to apply the user's own keys.
pub fn bind_keys(cx: &mut App) {
    focus::bind(cx);
    components::menu::init(cx);
    components::segmented::init(cx);
    text_area::init(cx);
}
