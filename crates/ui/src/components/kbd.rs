//! Shortcut hint chips.

use gpui::{
    App, FontWeight, IntoElement, ParentElement, RenderOnce, SharedString, Styled, Window, div,
};

use crate::strings::keys;
use crate::theme::{ActiveTheme, StyledExt, TextSize, radius, size, space};

/// A keyboard shortcut, one chip per key: `Kbd::keystroke("secondary-shift-k")`.
#[derive(IntoElement)]
pub struct Kbd {
    keys: Vec<SharedString>,
}

impl Kbd {
    /// A single key, shown as given.
    pub fn new(key: impl Into<SharedString>) -> Self {
        Self {
            keys: vec![key.into()],
        }
    }

    /// Parses GPUI keystroke syntax (`secondary-enter`, `shift-tab`) into platform key names.
    pub fn keystroke(keystroke: &str) -> Self {
        Self {
            keys: key_labels(keystroke)
                .into_iter()
                .map(SharedString::from)
                .collect(),
        }
    }
}

/// The labels of each key of GPUI keystrokes, in display order (two keystrokes one after the
/// other, `alt-g alt-p`, show one after the other).
pub(crate) fn key_labels(keystrokes: &str) -> Vec<String> {
    keystrokes.split_whitespace().flat_map(labels_of).collect()
}

/// The labels of one keystroke.
fn labels_of(keystroke: &str) -> Vec<String> {
    let mut parts: Vec<&str> = keystroke.split('-').collect();
    // `ctrl--` (the minus key) splits into empty parts.
    if keystroke.ends_with("--") {
        parts.retain(|part| !part.is_empty());
        parts.push("-");
    }
    parts
        .into_iter()
        .filter(|part| !part.is_empty())
        .map(|part| match part.to_ascii_lowercase().as_str() {
            "secondary" => keys::secondary().to_string(),
            // The platform's own key: Cmd on macOS, the Windows key, or Super.
            "cmd" | "super" | "win" if cfg!(target_os = "macos") => keys::secondary().to_string(),
            "cmd" | "super" | "win" if cfg!(windows) => "Win".to_string(),
            "cmd" | "super" | "win" => "Super".to_string(),
            "ctrl" | "control" => keys::ctrl().to_string(),
            "alt" | "option" => keys::alt().to_string(),
            "shift" => keys::shift().to_string(),
            "enter" | "return" => keys::enter().to_string(),
            "backspace" => keys::backspace().to_string(),
            "delete" => keys::delete().to_string(),
            "escape" | "esc" => keys::escape().to_string(),
            "tab" => keys::tab().to_string(),
            "space" => keys::space().to_string(),
            "up" => keys::UP.to_string(),
            "down" => keys::DOWN.to_string(),
            "left" => keys::LEFT.to_string(),
            "right" => keys::RIGHT.to_string(),
            other if other.chars().count() == 1 => other.to_uppercase(),
            other => match keys::named(other) {
                Some(word) => word.to_string(),
                None => {
                    let mut chars = part.chars();
                    chars
                        .next()
                        .map(|first| first.to_uppercase().chain(chars).collect())
                        .unwrap_or_default()
                }
            },
        })
        .collect()
}

/// A shortcut as one line of text, the way each platform writes it in menus and tooltips:
/// `Ctrl+Shift+K` on Windows and Linux, `⌘⇧K` on macOS; two keystrokes one after
/// the other apart by a comma.
pub fn shortcut_text(keystrokes: &str) -> String {
    let separator = if cfg!(target_os = "macos") { "" } else { "+" };
    // Built once per hint written: each keystroke's labels, then the whole.
    keystrokes
        .split_whitespace()
        .map(|k| labels_of(k).join(separator))
        .collect::<Vec<_>>()
        .join(", ")
}

impl RenderOnce for Kbd {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme().clone();
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(space::S1)
            .children(self.keys.into_iter().map(move |key| {
                div()
                    .h(size::KBD)
                    .min_w(size::KBD)
                    .px(space::S1)
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(radius::SM)
                    .bg(theme.bg_active)
                    .text_color(theme.text_muted)
                    .text_scale(TextSize::Xs)
                    .font_weight(FontWeight::MEDIUM)
                    .child(key)
            }))
    }
}

#[cfg(test)]
mod tests {
    use super::key_labels;
    use crate::strings::keys;

    #[test]
    fn maps_modifiers_and_keys_to_platform_labels() {
        assert_eq!(
            key_labels("secondary-shift-k"),
            vec![keys::secondary(), keys::shift(), "K"]
        );
        assert_eq!(key_labels("escape"), vec![keys::escape()]);
        assert_eq!(key_labels("ctrl--"), vec![keys::ctrl(), "-"]);
        assert_eq!(key_labels("f12"), vec!["F12"]);
    }
}
