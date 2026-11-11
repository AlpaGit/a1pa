//! Holding Cmd/Ctrl alone a moment shows the shortcuts of what is on screen: the keys of the
//! buttons that have one, and Ctrl+1 to 9 on the first rows of the list. They go as soon as the key
//! is let go, another one is pressed, or the window loses the focus. Nothing moves: they show
//! over things, in room nothing else uses.

use std::time::Duration;

use alpaa_ui::{set_shortcut_hints, shortcut_hints};
use gpui::{Context, Modifiers, ModifiersChangedEvent, Window};

use super::Workspace;

/// How long Cmd/Ctrl is held before the hints show: a shortcut typed at speed shows nothing.
const HOLD: Duration = Duration::from_millis(200);

/// Whether these modifiers are Cmd/Ctrl alone.
pub(super) fn secondary_alone(m: &Modifiers) -> bool {
    m.secondary() && m.number_of_modifiers() == 1
}

impl Workspace {
    pub(crate) fn modifiers_changed(
        &mut self,
        ev: &ModifiersChangedEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let held = ev.modifiers.secondary();
        self.composer.update(cx, |c, cx| c.set_inverted(held, cx));
        if !secondary_alone(&ev.modifiers) {
            self.hints_off(window, cx);
            return;
        }
        if self._hint_hold.is_some() || shortcut_hints(cx) {
            return;
        }
        self._hint_hold = Some(cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(HOLD).await;
            this.update_in(cx, |this, window, cx| {
                this._hint_hold = None;
                if set_shortcut_hints(true, cx) {
                    window.refresh();
                }
            })
            .ok();
        }));
    }

    /// The hints go (a key pressed, the modifier let go, the window left).
    pub(super) fn hints_off(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self._hint_hold = None;
        if set_shortcut_hints(false, cx) {
            window.refresh();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_cmd_or_ctrl_alone_shows_the_hints() {
        let secondary = Modifiers::secondary_key();
        assert!(secondary_alone(&secondary));
        let with_shift = Modifiers {
            shift: true,
            ..secondary
        };
        assert!(!secondary_alone(&with_shift));
        assert!(!secondary_alone(&Modifiers::default()));
        assert!(!secondary_alone(&Modifiers {
            alt: true,
            ..Default::default()
        }));
    }
}
