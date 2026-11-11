//! A context menu: opened where the pointer is (a right click), or by the keyboard (Shift+F10,
//! the Menu key) where its element is. It is drawn above everything and kept inside the window;
//! Escape, a click beside it or the choice of an item closes it, and the focus then goes back
//! where it was, unless what ran took it elsewhere.
//!
//! An element inside a larger one (a link or a code block in a message) notes what the right
//! press fell on (`point_at`), and the larger one, whose listener runs after it, reads it
//! (`pointed`) to put that element's items first.

use std::cell::{Cell, RefCell};

use gpui::{
    AnyElement, App, AppContext, Context, Entity, FocusHandle, Focusable, IntoElement,
    ParentElement, Pixels, Point, SharedString, Styled, Subscription, Window, anchored, deferred,
    div,
};

use crate::components::menu::{Menu, MenuDismissed, MenuEntry};
use crate::components::popover::floating;
use crate::theme::space;

/// A context menu, open.
pub struct PointerMenu {
    menu: Entity<Menu>,
    /// Where the pointer was, in window coordinates; None: opened by the keyboard, drawn where
    /// `render` is laid out.
    at: Option<Point<Pixels>>,
    restore: Option<FocusHandle>,
    _dismissed: Subscription,
}

impl PointerMenu {
    /// Opens `entries`, taking the focus. `closed` runs when it should close (Escape, a click
    /// beside it, an item chosen): it takes the menu out of the view and calls `close`.
    pub fn open<V: 'static>(
        entries: Vec<MenuEntry>,
        at: Option<Point<Pixels>>,
        window: &mut Window,
        cx: &mut Context<V>,
        closed: impl Fn(&mut V, &mut Window, &mut Context<V>) + 'static,
    ) -> Self {
        let restore = window.focused(cx);
        OPEN.with(|n| n.set(n.get() + 1));
        let menu = cx.new(|cx| Menu::new(entries, window, cx));
        let dismissed = cx.subscribe_in(&menu, window, move |this, _, _: &MenuDismissed, w, cx| {
            closed(this, w, cx)
        });
        Self {
            menu,
            at,
            restore,
            _dismissed: dismissed,
        }
    }

    /// The menu `width` wide, for longer lines than most menus hold.
    pub fn width(self, width: Pixels, cx: &mut App) -> Self {
        self.menu.update(cx, |m, _| m.set_width(width));
        self
    }

    /// Whether it was opened where the pointer was.
    pub fn at_pointer(&self) -> bool {
        self.at.is_some()
    }

    /// Gives the focus back where it was when the menu opened, unless what ran took it
    /// elsewhere.
    pub fn close(mut self, window: &mut Window, cx: &mut App) {
        let held = self.menu.read(cx).focus_handle(cx).is_focused(window);
        if (held || window.focused(cx).is_none())
            && let Some(f) = self.restore.take()
        {
            window.focus(&f);
        }
    }

    /// The menu above everything: at the pointer, or (opened by the keyboard) with its top-left
    /// corner where this is laid out.
    pub fn render(&self) -> AnyElement {
        // Cloned: the element tree holds a handle to the menu's view, as any child view.
        let menu = self.menu.clone();
        match self.at {
            Some(at) => deferred(
                anchored()
                    .position(at)
                    .snap_to_window_with_margin(space::S2)
                    .child(div().child(menu)),
            )
            .with_priority(1)
            .into_any_element(),
            None => floating(div().pt(space::S1).child(menu)).into_any_element(),
        }
    }
}

impl Drop for PointerMenu {
    fn drop(&mut self) {
        OPEN.with(|n| n.set(n.get().saturating_sub(1)));
    }
}

thread_local! {
    /// How many context menus are open: one pointer, on the UI thread.
    static OPEN: Cell<usize> = const { Cell::new(0) };
}

/// Whether a context menu is open. A surface that closes on a click outside it (the palette, a
/// dialog) stays while one is: a click on the menu, drawn above everything, is outside it.
pub fn context_menu_open() -> bool {
    OPEN.with(Cell::get) > 0
}

/// What a right press inside a message fell on, as the element under the pointer noted it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pointed {
    /// A code block: its code.
    Code(SharedString),
    /// A link: its address.
    Link(SharedString),
    /// The text selected, pressed on: its words, as copied.
    Selection(SharedString),
}

thread_local! {
    /// The last right press noted, and where: one pointer, on the UI thread. Kept with its
    /// position, so a note nobody read is never taken for a later press.
    static POINTED: RefCell<Option<(Point<Pixels>, Pointed)>> = const { RefCell::new(None) };
}

/// Notes what a right press at `at` fell on, in place of any note left unread: the innermost
/// element notes first (a link, a code block), and the selection, noted by the reply after
/// them, wins.
pub fn point_at(at: Point<Pixels>, what: Pointed) {
    POINTED.with(|p| *p.borrow_mut() = Some((at, what)));
}

/// What the right press at `at` fell on, if an element noted it; the note is used up.
pub fn pointed(at: Point<Pixels>) -> Option<Pointed> {
    POINTED.with(|p| {
        let taken = p.borrow_mut().take()?;
        (taken.0 == at).then_some(taken.1)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{point, px};

    /// A note is read once, the last one is read, and a note left from another press is never
    /// taken for this one.
    #[test]
    fn a_press_reads_what_its_own_note_says() {
        let at = point(px(10.), px(20.));
        point_at(point(px(1.), px(1.)), Pointed::Code("left unread".into()));
        point_at(at, Pointed::Link("https://a".into()));
        assert_eq!(pointed(at), Some(Pointed::Link("https://a".into())));
        assert_eq!(pointed(at), None, "read once");
        point_at(at, Pointed::Code("fn x()".into()));
        assert_eq!(pointed(point(px(11.), px(20.))), None, "another press");
        assert_eq!(pointed(at), None, "dropped with it");
    }
}
