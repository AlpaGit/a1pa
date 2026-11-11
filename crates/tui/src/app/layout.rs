//! How the terminal draws: on a screen of its own, or in its own scrollback (`crate::inline`), as
//! the settings said at start (`[tui] inline`), a launch option for its run, or a choice made
//! here. Another terminal's choice is for its own run and the next ones: this one stays as it is.

use super::App;
use crate::port::Port;

/// The terminal's layout, as it stands.
// Copied: two flags, read at each frame.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Layout {
    /// The launch option's choice (`--inline`, `--full-screen`): it wins over the settings until
    /// a choice is made in the palette.
    pub launched: Option<bool>,
    /// The settings' `[tui] inline`, as read at start, or chosen here since.
    pub setting: bool,
}

impl Layout {
    pub fn new(setting: bool) -> Layout {
        Layout {
            launched: None,
            setting,
        }
    }

    /// Whether the terminal draws in its own scrollback now.
    pub fn inline(&self) -> bool {
        self.launched.unwrap_or(self.setting)
    }
}

impl<P: Port> App<P> {
    /// The palette's choice: this terminal switches at once, and the settings keep it for the
    /// next runs.
    pub(super) fn set_inline(&mut self, on: bool) {
        self.layout.launched = None;
        self.layout.setting = on;
        self.port.set_tui_inline(on);
    }
}
