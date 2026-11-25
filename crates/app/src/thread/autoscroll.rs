//! The thread under the middle button's autoscroll (`alpaa_ui::autoscroll`): moved by the wheel's
//! own rule (`scroll_view`), so that going up lets the end go, coming down to it follows it again
//! (as the wheel does), "Jump to bottom" shows and goes, and the pages load as the view nears
//! them. Another conversation shown ends it.

use alpaa_ui::Markdown;
use alpaa_ui::autoscroll::{Room, Scroller};
use gpui::{App, Bounds, Context, Entity, MouseDownEvent, Pixels, Point, WeakEntity, Window, px};

use super::ThreadView;

/// The thread autoscroll moves, and the conversation it showed at the press.
struct ThreadScroll {
    view: WeakEntity<ThreadView>,
    /// Owned: compared at each frame with the conversation shown (a few bytes, once a press).
    shown: Option<String>,
}

impl Scroller for ThreadScroll {
    fn scroll(&self, dy: Pixels, _: &mut Window, cx: &mut App) -> Option<Room> {
        self.view
            .update(cx, |thread, cx| {
                if thread.id != self.shown {
                    return None;
                }
                if dy != px(0.) {
                    thread.scroll_view(dy, false, cx);
                }
                Some(thread.room(cx))
            })
            .ok()
            .flatten()
    }

    fn ended(&self, _: &mut Window, cx: &mut App) {
        self.view
            .update(cx, |thread, cx| thread.keep_place_soon(cx))
            .ok();
    }
}

impl ThreadView {
    /// A middle press on the thread that nothing in it kept (a link opens instead): autoscroll,
    /// if the thread can move. Called outside the view's own update: autoscroll asks it at once.
    pub(super) fn autoscroll_press(
        this: &WeakEntity<ThreadView>,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut App,
    ) -> bool {
        let Some(view) = this.upgrade() else {
            return false;
        };
        // Owned: the conversation shown now, kept with the press (see `ThreadScroll`).
        let shown = view.read(cx).id.clone();
        let scroller = ThreadScroll {
            // Shared: a weak handle on the view, kept while the mode lasts.
            view: this.clone(),
            shown,
        };
        let started = alpaa_ui::autoscroll::start(scroller, event.position, window, cx);
        if started {
            // A notch still gliding would move the view while the pointer rests in the dead zone,
            // and on after Escape. No glide starts while it runs: a turn of the wheel ends it.
            view.update(cx, |thread, _| thread.stop_glide());
        }
        started
    }

    /// The selection of `reply` dragged to `pointer`, with the thread drawn in `area`: past its
    /// top or bottom, the thread scrolls that way by the wheel's rule, as for the middle button.
    /// Only for its own replies (another pane's, or a side question's answer dragged over it,
    /// scroll nothing here).
    pub(super) fn drag_at_edge(
        this: &WeakEntity<ThreadView>,
        reply: &Entity<Markdown>,
        area: Bounds<Pixels>,
        pointer: Point<Pixels>,
        window: &mut Window,
        cx: &mut App,
    ) {
        if !this
            .upgrade()
            .is_some_and(|view| view.read(cx).holds_reply(reply))
        {
            return;
        }
        let scroller = |cx: &App| ThreadScroll {
            // Shared: a weak handle on the view, kept while the drag scrolls.
            view: this.clone(),
            // Owned: the conversation shown now, kept with the drag (see `ThreadScroll`).
            shown: this.upgrade().and_then(|view| view.read(cx).id.clone()),
        };
        alpaa_ui::autoscroll::drag_at(
            pointer,
            area.top(),
            area.bottom(),
            scroller,
            alpaa_ui::markdown::drag_selection_on,
            window,
            cx,
        );
    }

    /// The ways the view can still go: up while rows or pages are above it, down while the end
    /// (or a window's, with newer pages under it) is not reached.
    pub(super) fn room(&self, cx: &Context<Self>) -> Room {
        let reach = self.reach();
        let older = self
            .model
            .read(cx)
            .thread_of(self.id.as_deref())
            .is_some_and(|t| t.loaded_from > 0);
        Room {
            up: reach.above > px(0.5) || older,
            down: reach.below.is_none_or(|b| b > px(0.5)) || self.windowed(cx),
        }
    }
}
