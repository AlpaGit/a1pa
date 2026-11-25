//! The gestures of a desktop app on Windows, in the window (docs/INTERFACE.md §4, Clavier): Redo
//! (`redo`), the pane closed last opened again (Cmd/Ctrl+Shift+T), full screen (F11), the text
//! size from the keys and from the wheel with Cmd/Ctrl held, F3 in the find bar, and the mouse's
//! side buttons, back and forward through the conversations shown (over the browser panel,
//! through its pages: `browser_panel`).

use alpaa_engine::panes::Closed;
use gpui::{
    Context, DispatchPhase, Div, InteractiveElement, IntoElement, KeyDownEvent, KeyUpEvent,
    MouseButton, NavigationDirection, ScrollDelta, ScrollWheelEvent, Stateful, Styled, Window,
    canvas,
};

use super::Workspace;
use super::notice::OncePerPress;
use super::redo::Redos;
use crate::actions::{
    FindNewer, FindOlder, Redo, RedoLast, ReopenPane, ScrollToStart, TextLarger, TextReset,
    TextSmaller, ToggleFullScreen,
};

/// What the gestures keep between two of them.
#[derive(Default)]
pub(super) struct Gestures {
    /// What Redo does again, the group taken back last at the end.
    pub(super) redos: Redos,
    /// Redo acts once per press, as Undo.
    pub(super) redo_key: OncePerPress,
    /// While Undo takes a group back or Redo does one again: what they say in the notice is no
    /// new action, and leaves what Redo offers.
    pub(super) quiet: bool,
    /// The panes closed, the last at the end (Cmd/Ctrl+Shift+T).
    closed: ClosedPanes,
    /// The wheel's turns with Cmd/Ctrl held, toward the next step of the text size.
    turned: f32,
}

/// The panes closed by the user, the last at the end, as a browser keeps its closed tabs.
#[derive(Default)]
struct ClosedPanes {
    kept: Vec<Closed>,
}

impl ClosedPanes {
    /// Kept at most: the oldest goes first.
    const KEPT: usize = 16;

    fn closed(&mut self, closed: Closed) {
        self.kept.push(closed);
        if self.kept.len() > Self::KEPT {
            self.kept.remove(0);
        }
    }

    /// The pane closed last whose conversation `reopens` (still there, shown in no pane), taken
    /// out; those passed over are dropped (gone, or open again by Undo).
    fn take(&mut self, reopens: impl Fn(&str) -> bool) -> Option<Closed> {
        while let Some(closed) = self.kept.pop() {
            if reopens(&closed.conv) {
                return Some(closed);
            }
        }
        None
    }

    /// Whether one would open again now (the palette lists the entry only then).
    fn any(&self, reopens: impl Fn(&str) -> bool) -> bool {
        self.kept.iter().any(|c| reopens(&c.conv))
    }
}

/// One step of the text size from a turn of the wheel with Cmd/Ctrl held: up (larger) when the
/// wheel goes up. A notch is a step; a fine wheel's or a touchpad's small turns add up to one
/// (a line, or `PIXELS`), and a turn the other way starts again from nothing.
fn zoom_turn(turned: &mut f32, delta: ScrollDelta) -> Option<bool> {
    /// A precise touchpad's pixels that make a step.
    const PIXELS: f32 = 48.;
    let lines = match delta {
        ScrollDelta::Lines(d) => d.y,
        ScrollDelta::Pixels(d) => f32::from(d.y) / PIXELS,
    };
    if lines == 0. {
        return None;
    }
    if lines.signum() != turned.signum() {
        *turned = 0.;
    }
    *turned += lines;
    if turned.abs() < 1. {
        return None;
    }
    let up = *turned > 0.;
    *turned = 0.;
    Some(up)
}

impl Workspace {
    pub(super) fn bind_gestures(
        &self,
        root: Stateful<Div>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        // Redo's keys, whichever the user bound, are taken by their action before any listener
        // hears them: a key heard here is another one, and a key let go ends the press.
        root.capture_key_down(cx.listener(|this, _: &KeyDownEvent, _, _| {
            this.gestures.redo_key.release();
        }))
        .capture_key_up(cx.listener(|this, _: &KeyUpEvent, _, _| {
            this.gestures.redo_key.release();
        }))
        .on_action(cx.listener(|this, _: &Redo, window, cx| this.redo_key(window, cx)))
        .on_action(cx.listener(|this, _: &RedoLast, window, cx| this.redo(window, cx)))
        .on_action(cx.listener(|this, _: &ReopenPane, window, cx| this.reopen_pane(window, cx)))
        .on_action(|_: &ToggleFullScreen, window, _| window.toggle_fullscreen())
        .on_action(cx.listener(|this, _: &TextLarger, _, cx| this.text_step(Some(true), cx)))
        .on_action(cx.listener(|this, _: &TextSmaller, _, cx| this.text_step(Some(false), cx)))
        .on_action(cx.listener(|this, _: &TextReset, _, cx| this.text_step(None, cx)))
        // The conversation's start, from the palette (Home in the thread acts in its zone).
        .on_action(cx.listener(|this, _: &ScrollToStart, window, cx| {
            this.show(super::Page::Thread, window, cx);
            this.thread.update(cx, |t, cx| t.jump_to_top(cx));
        }))
        // F3 and Shift+F3 where the find bar's field has no focus (its own run first there).
        .on_action(cx.listener(|this, _: &FindOlder, window, cx| this.find_again(true, window, cx)))
        .on_action(
            cx.listener(|this, _: &FindNewer, window, cx| this.find_again(false, window, cx)),
        )
        // The mouse's side buttons (over the browser panel, its own take them first).
        .on_mouse_down(
            MouseButton::Navigate(NavigationDirection::Back),
            cx.listener(|this, _, window, cx| this.navigate(true, window, cx)),
        )
        .on_mouse_down(
            MouseButton::Navigate(NavigationDirection::Forward),
            cx.listener(|this, _, window, cx| this.navigate(false, window, cx)),
        )
    }

    /// The text size a step larger (`Some(true)`) or smaller, or back to its default (None),
    /// kept in the settings as the settings' own choice does.
    fn text_step(&mut self, up: Option<bool>, cx: &mut Context<Self>) {
        let percent = match up {
            Some(up) => alpaa_ui::theme::step_text_scale(alpaa_ui::theme::text_scale(), up),
            None => alpaa_engine::config::DEFAULT_TEXT_SCALE,
        };
        crate::settings::set_text_scale(percent, &self.model, cx);
    }

    /// The wheel turned with Cmd/Ctrl held, anywhere in the window: the text size steps, and
    /// nothing scrolls. Over the browser panel's page, the page's own zoom. Heard first of all,
    /// in the capture phase (laid down before what scrolls), so no list or field moves.
    pub(super) fn text_wheel(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let this = cx.entity().downgrade();
        canvas(
            |_, _, _| {},
            move |_, (), window, _| {
                window.on_mouse_event(move |e: &ScrollWheelEvent, phase, window, cx| {
                    // With Shift too, the wheel goes sideways: left to what scrolls.
                    if phase != DispatchPhase::Capture
                        || !e.modifiers.secondary()
                        || e.modifiers.shift
                    {
                        return;
                    }
                    cx.stop_propagation();
                    let Some(this) = this.upgrade() else {
                        return;
                    };
                    this.update(cx, |this, cx| {
                        let Some(up) = zoom_turn(&mut this.gestures.turned, e.delta) else {
                            return;
                        };
                        let over_page = this.browser.read(cx).over_page(e.position, window);
                        match over_page {
                            true => this.browser.update(cx, |b, cx| b.zoom_step(up, cx)),
                            false => this.text_step(Some(up), cx),
                        }
                    });
                });
            },
        )
        .absolute()
        .size_0()
    }

    /// Whether Page Up and Down page the thread: the focus in a pane (its thread, its composer),
    /// on the window itself, or nowhere. A list elsewhere with the focus (a panel's, a dialog's)
    /// keeps them, whether it pages itself or not: they never move a thread out of its sight.
    pub(super) fn pages_thread(&self, window: &Window, cx: &gpui::App) -> bool {
        match window.focused(cx) {
            None => true,
            Some(f) => f == self.focus || self.panes.iter().any(|p| p.has_focus(window, cx)),
        }
    }

    /// A pane closed by the user: Cmd/Ctrl+Shift+T opens it again later.
    pub(super) fn pane_closed(&mut self, closed: Closed) {
        self.gestures.closed.closed(closed);
    }

    /// Whether the conversation of a pane closed would open again: still in the list, out of
    /// the trash, shown in no pane.
    fn reopens<'a>(&self, cx: &'a gpui::App) -> impl Fn(&str) -> bool + 'a {
        let m = self.model.read(cx);
        move |id: &str| {
            !m.panes.holds(id) && m.list.iter().any(|c| c.id == id && c.trashed.is_none())
        }
    }

    /// Whether Cmd/Ctrl+Shift+T opens a pane again now (the palette's entry).
    pub(super) fn reopens_pane(&self, cx: &gpui::App) -> bool {
        self.gestures.closed.any(self.reopens(cx))
    }

    /// Cmd/Ctrl+Shift+T: the pane closed last opens again where it was, its composer focused;
    /// from another page (the settings, the palette's entry there), back on the conversations
    /// first. Only with nothing over them, as the panes' other keys.
    fn reopen_pane(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.page != super::Page::Thread && self.reopens_pane(cx) {
            self.show(super::Page::Thread, window, cx);
        }
        if !self.panes_keys_act() {
            return;
        }
        let reopens = self.reopens(cx);
        let Some(closed) = self.gestures.closed.take(reopens) else {
            return;
        };
        self.model.update(cx, |m, cx| m.reopen_pane(closed, cx));
        self.follow_panes(window, cx);
        self.follow_looking(cx);
        self.composer.read(cx).focus(window, cx);
        cx.notify();
    }

    /// F3 (and Shift+F3, the other way) where the find bar's field has no focus: its next match
    /// while it is open (from another page, back on the conversation first), else the bar
    /// opened, as Cmd/Ctrl+F does.
    fn find_again(&mut self, older: bool, window: &mut Window, cx: &mut Context<Self>) {
        if !self.thread.read(cx).finding() {
            self.open_find(window, cx);
            return;
        }
        if self.page != super::Page::Thread {
            self.show(super::Page::Thread, window, cx);
        }
        self.thread.update(cx, |t, cx| t.find_again(older, cx));
    }

    /// Cmd/Ctrl+F: the find bar over the thread, from any page.
    pub(super) fn open_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // From another page, Escape brings the focus to the conversation, not to that page.
        let back = (self.page == super::Page::Thread)
            .then(|| window.focused(cx))
            .flatten();
        self.show(super::Page::Thread, window, cx);
        self.thread
            .update(cx, |t, cx| t.open_find(back, window, cx));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{point, px};

    /// The pane closed last opens first; a conversation gone or open already is passed over
    /// and forgotten.
    #[test]
    fn the_pane_closed_last_opens_first() {
        let mut panes = alpaa_engine::panes::Panes::default();
        for id in ["a", "b", "c"] {
            panes.open(id.to_string(), None);
        }
        let mut closed = ClosedPanes::default();
        for _ in 0..2 {
            let last = panes.len() - 1;
            closed.closed(panes.close(last).expect("a pane closes"));
        }
        let all = |_: &str| true;
        assert!(closed.any(all));
        // c closed first, b last; b is open again (an Undo).
        let not_b = |id: &str| id != "b";
        assert_eq!(closed.take(not_b).map(|c| c.conv).as_deref(), Some("c"));
        // b was passed over once, and is forgotten.
        assert!(closed.take(all).is_none());
        assert!(!closed.any(all));
    }

    /// A notch is a step, the wheel up the text larger; small turns add up to a step, and a
    /// turn the other way starts again.
    #[test]
    fn the_wheel_steps_the_text_a_notch_at_a_time() {
        let mut turned = 0.;
        let lines = |y: f32| ScrollDelta::Lines(point(0., y));
        assert_eq!(zoom_turn(&mut turned, lines(3.)), Some(true));
        assert_eq!(zoom_turn(&mut turned, lines(-3.)), Some(false));
        assert_eq!(zoom_turn(&mut turned, lines(0.5)), None);
        assert_eq!(zoom_turn(&mut turned, lines(-0.5)), None, "the other way");
        assert_eq!(zoom_turn(&mut turned, lines(-0.5)), Some(false));
        let pixels = |y: f32| ScrollDelta::Pixels(point(px(0.), px(y)));
        assert_eq!(zoom_turn(&mut turned, pixels(30.)), None);
        assert_eq!(zoom_turn(&mut turned, pixels(30.)), Some(true));
        assert_eq!(zoom_turn(&mut turned, lines(0.)), None);
    }
}
