//! The icon set (Lucide, embedded) and the `Icon` element.
//!
//! GPUI paints an SVG as an alpha mask tinted with the element's own text color, so `currentColor`
//! in the files is irrelevant and an icon without an explicit color would not paint at all:
//! `Icon` always sets one.

use gpui::{App, Hsla, IntoElement, Pixels, RenderOnce, Styled, Window, svg};

use crate::theme::{ActiveTheme, size};

macro_rules! icons {
    ($($variant:ident => $file:literal),* $(,)?) => {
        /// Every icon of the app. One set, one stroke style (AGENTS.md §4).
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum IconName {
            $($variant),*
        }

        impl IconName {
            pub const ALL: &'static [IconName] = &[$(IconName::$variant),*];

            /// The asset path served by [`crate::Assets`].
            pub const fn path(self) -> &'static str {
                match self {
                    $(IconName::$variant => concat!("icons/", $file, ".svg")),*
                }
            }

            pub(crate) const fn svg(self) -> &'static [u8] {
                match self {
                    $(IconName::$variant => include_bytes!(concat!("../assets/icons/", $file, ".svg"))),*
                }
            }

            pub(crate) fn from_path(path: &str) -> Option<IconName> {
                IconName::ALL.iter().copied().find(|icon| icon.path() == path)
            }
        }
    };
}

icons! {
    AlertCircle => "alert-circle",
    Archive => "archive",
    Asterisk => "asterisk",
    ArrowDown => "arrow-down",
    ArrowUp => "arrow-up",
    Bell => "bell",
    ChartColumn => "chart-column",
    Check => "check",
    ChevronDown => "chevron-down",
    ChevronLeft => "chevron-left",
    ChevronRight => "chevron-right",
    ChevronUp => "chevron-up",
    Clock => "clock",
    Columns => "columns",
    Copy => "copy",
    Download => "download",
    ExternalLink => "external-link",
    Eye => "eye",
    EyeOff => "eye-off",
    FileText => "file-text",
    Flag => "flag",
    FolderMinus => "folder-minus",
    FolderOpen => "folder-open",
    Gauge => "gauge",
    GitBranch => "git-branch",
    GitMerge => "git-merge",
    GitPullRequest => "git-pull-request",
    Key => "key",
    Link => "link",
    ListPlus => "list-plus",
    LogIn => "log-in",
    LogOut => "log-out",
    Mail => "mail",
    Maximize => "maximize",
    MessageSquare => "message-square",
    MessageSquarePlus => "message-square-plus",
    Mic => "mic",
    Minus => "minus",
    MoreHorizontal => "more-horizontal",
    PanelLeft => "panel-left",
    Paperclip => "paperclip",
    Pause => "pause",
    Pencil => "pencil",
    Pin => "pin",
    Play => "play",
    PinOff => "pin-off",
    Plus => "plus",
    Redo => "redo",
    RefreshCw => "refresh-cw",
    Search => "search",
    Server => "server",
    Settings => "settings",
    Smartphone => "smartphone",
    Sparkles => "sparkles",
    Square => "square",
    SquareCheck => "square-check",
    Star => "star",
    Stethoscope => "stethoscope",
    StarFilled => "star-filled",
    Stop => "stop",
    Terminal => "terminal",
    TextQuote => "text-quote",
    Trash => "trash",
    TriangleAlert => "triangle-alert",
    Undo => "undo",
    User => "user",
    Users => "users",
    X => "x",
    Zap => "zap",
    ZapEcho => "zap-echo",
    ZapEchoFilled => "zap-echo-filled",
    ZapFilled => "zap-filled",
}

/// Icon sizes, matched to the type scale.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum IconSize {
    /// 10 px, a badge on another icon's corner.
    Xs,
    /// 14 px, next to 12 to 13 px text.
    Sm,
    /// 16 px, next to 14 to 15 px text and in buttons.
    #[default]
    Md,
    /// 20 px, next to titles.
    Lg,
}

impl IconSize {
    pub const fn pixels(self) -> Pixels {
        match self {
            IconSize::Xs => size::ICON_XS,
            IconSize::Sm => size::ICON_SM,
            IconSize::Md => size::ICON_MD,
            IconSize::Lg => size::ICON_LG,
        }
    }
}

/// An icon. Decorative by itself: interactive icons go through [`crate::IconButton`], which
/// carries the label.
#[derive(IntoElement)]
pub struct Icon {
    name: IconName,
    size: IconSize,
    color: Option<Hsla>,
}

impl Icon {
    pub fn new(name: IconName) -> Self {
        Self {
            name,
            size: IconSize::default(),
            color: None,
        }
    }

    pub fn size(mut self, size: IconSize) -> Self {
        self.size = size;
        self
    }

    /// Defaults to the theme's primary text color.
    pub fn color(mut self, color: Hsla) -> Self {
        self.color = Some(color);
        self
    }
}

impl RenderOnce for Icon {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let color = self.color.unwrap_or(cx.theme().text);
        svg()
            .path(self.name.path())
            .size(self.size.pixels())
            .flex_none()
            .text_color(color)
    }
}

#[cfg(test)]
mod tests {
    use super::IconName;

    // That every icon is a 24 px SVG of the one set is checked by tools/sweep.ps1.
    #[test]
    fn every_icon_is_found_again_by_its_path() {
        for icon in IconName::ALL {
            assert_eq!(IconName::from_path(icon.path()), Some(*icon));
        }
    }
}
