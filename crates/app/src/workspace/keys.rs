//! Keys and text that reach the window rather than a field (AGENTS.md §3): typing anywhere writes
//! in the composer, and an edit in any field marks the user as typing (nothing that appears on
//! its own then takes their focus or their Enter key) and gives Cmd/Ctrl+Z back to that field.

use std::time::Instant;

use alpaa_ui::text_area::{LastEdit, last_edit};
use gpui::{
    App, Context, ElementInputHandler, FocusHandle, IntoElement, KeyDownEvent, Styled,
    Subscription, Window, canvas,
};

use super::{Page, Workspace};

impl Workspace {
    /// Every change the user makes to a field's text, any field and any key (typing, Backspace,
    /// Delete, a paste, an undo), which GPUI's key events alone miss: a key bound to an action
    /// never reaches the window's key listeners.
    pub(super) fn watch_edits(cx: &mut Context<Self>) -> Subscription {
        cx.observe_global::<LastEdit>(|this, cx| {
            let at = last_edit(cx);
            if let Some(at) = at {
                this.model.update(cx, |m, _| m.typed(at));
            }
            this.disarm_undo(cx);
        })
    }

    /// A key that reaches the window with a character, typed where no field takes it (a button
    /// with the focus): the user is typing too.
    pub(super) fn key_pressed(&mut self, ev: &KeyDownEvent, cx: &mut Context<Self>) {
        let m = &ev.keystroke.modifiers;
        let typed = ev
            .keystroke
            .key_char
            .as_ref()
            .is_some_and(|c| !c.is_empty() && !c.chars().any(char::is_control));
        if typed && !m.platform && m.control == m.alt {
            self.model.update(cx, |m, _| m.typed(Instant::now()));
        }
    }

    /// Whether what is typed outside a field goes to the composer: only on the conversation's
    /// page, with nothing open above it.
    pub(super) fn types_into_composer(&self) -> bool {
        self.page == Page::Thread
            && self.palette.is_none()
            && self.create_choice.is_none()
            && self.side.is_none()
            && self.fresh.is_none()
            && self.import_pick.is_none()
            && self.renaming.is_none()
            && self.project_rename.is_none()
    }

    /// Whether `f` takes no text: the window itself, the thread (a click in it, or F6) and the
    /// conversation list (its zone and its cursor). What is typed there goes to the composer.
    fn takes_no_text(&self, f: &FocusHandle) -> bool {
        [&self.focus, &self.zones.list, &self.side_focus].contains(&f)
            || self.panes.iter().any(|p| &p.zone == f || &p.root == f)
    }

    /// A key typed while no field has the focus writes in the composer (AGENTS.md §3).
    pub(super) fn type_into_composer(
        &mut self,
        ev: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.types_into_composer() {
            return;
        }
        let focused = window.focused(cx);
        // A field, a button or a panel with the focus keeps its keys.
        if focused.as_ref().is_some_and(|f| !self.takes_no_text(f)) {
            return;
        }
        let m = &ev.keystroke.modifiers;
        // AltGr comes as Ctrl+Alt: it types characters too.
        if m.platform || m.function || m.control != m.alt {
            return;
        }
        // Space comes without a character from GPUI under Windows: it is one all the same.
        let text = match (ev.keystroke.key_char.as_deref(), ev.keystroke.key.as_str()) {
            (Some(c), _) => c,
            (None, "space") => " ",
            (None, _) => return,
        };
        if text.is_empty() || text.chars().any(char::is_control) {
            return;
        }
        if focused.is_some() {
            // A place that takes no text has the focus: its input handler (`composer_input`)
            // hands what the platform makes of the key to the composer's field, so a dead key (^
            // on a French keyboard) composes with the next one there, as in the field itself.
            // The field only needs the focus; the key goes on to the platform.
            self.composer.read(cx).focus(window, cx);
            return;
        }
        // Nothing has the focus, so no input handler gets the platform's text: the key's own
        // character goes in (a dead key then comes alone, as GPUI gives no way to compose it).
        self.composer
            .update(cx, |c, cx| c.type_text(text, window, cx));
        cx.stop_propagation();
    }

    /// While a place that takes no text has the focus (the window, a click in the thread, the
    /// list), the platform's text goes to the composer's field: dead keys and input methods
    /// compose there, and the input method's window opens at the field. An empty element that
    /// only registers the handler; none while a field has the focus.
    pub(super) fn composer_input(&self, window: &Window, cx: &App) -> Option<impl IntoElement> {
        let focused = window.focused(cx)?;
        if !self.takes_no_text(&focused) {
            return None;
        }
        // The handle that has the focus, owned by the paint closure (a counted handle).
        let focus = focused;
        let field = self.composer.read(cx).field();
        let input = canvas(
            |_, _, _| {},
            move |bounds, (), window, cx| {
                let at = field.read(cx).bounds().unwrap_or(bounds);
                window.handle_input(&focus, ElementInputHandler::new(at, field), cx);
            },
        )
        .absolute()
        .size_0();
        Some(input)
    }

    /// Cmd/Ctrl+V where no field has the focus: into the composer.
    pub(super) fn paste_in_composer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.page != Page::Thread
            || self.palette.is_some()
            || self.create_choice.is_some()
            || self.side.is_some()
            || self.fresh.is_some()
            || self.import_pick.is_some()
        {
            return;
        }
        // An image or files on the clipboard join the draft; a text goes into the field.
        self.composer.update(cx, |c, cx| c.paste(window, cx));
    }
}
