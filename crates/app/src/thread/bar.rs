//! The thread's scrollbar (`alpaa_ui::scrollbar`), in the conversation's messages rather than in
//! pixels: the view stands at the message under its top and how far into it, and shows the
//! messages down to its bottom. The thread holds a few pages of a conversation that never ends,
//! so this is all it needs: no page is loaded to place the thumb. Following the end while a reply
//! comes in, the thumb keeps its length and stays at the bottom.
//!
//! The rows that hold no message (the reply being written, the agent's questions, a failure)
//! always come last: each counts as one more position past the conversation's end, so that the
//! thumb reaches them. The rows in view are those the rows' probes noted in the last layout
//! (`request::Drawn`), the list's own bounds being none while it follows its end.
//!
//! The thumb dragged moves through the pages held as the wheel does (going up lets the end go,
//! down to it follows it again); past them, the window around the message under the thumb opens
//! (as the rail's click opens it), one at a time, the last place asked for kept until it can.

use alpaa_ui::scrollbar::{Place, Scrolled, Span};
use gpui::{App, Context, ListOffset, Pixels, WeakEntity, Window, px};

use super::ThreadView;

/// The thread a scrollbar moves, and which conversation it showed then (`ThreadView::bar_gen`).
/// Copied for each drawing's listeners: a weak handle (a count) and a number.
#[derive(Clone)]
pub(super) struct ThreadBar {
    pub(super) view: WeakEntity<ThreadView>,
    pub(super) shown: u64,
}

impl ThreadBar {
    /// The view, while it shows the same conversation.
    fn same<R>(&self, cx: &App, f: impl FnOnce(&ThreadView) -> Option<R>) -> Option<R> {
        let view = self.view.upgrade()?;
        let view = view.read(cx);
        (view.bar_gen == self.shown).then(|| f(view)).flatten()
    }
}

impl Scrolled for ThreadBar {
    fn place(&self, cx: &App) -> Option<Place> {
        self.same(cx, |view| view.bar_place(cx))
    }

    fn go_to(&self, offset: f32, _: &mut Window, cx: &mut App) {
        let shown = self.shown;
        self.view
            .update(cx, |thread, cx| {
                if thread.bar_gen == shown {
                    thread.bar_go_to(offset, cx);
                }
            })
            .ok();
    }

    /// A page as Page Up and Page Down move it, by most of the view's height.
    fn page(&self, after: bool, _: &mut Window, cx: &mut App) {
        let shown = self.shown;
        self.view
            .update(cx, |thread, cx| {
                if thread.bar_gen == shown {
                    thread.page(!after, cx);
                }
            })
            .ok();
    }

    fn held(&self, held: bool, _: &mut Window, cx: &mut App) {
        if !held {
            self.view
                .update(cx, |thread, cx| thread.keep_place_soon(cx))
                .ok();
        }
    }

    fn key(&self) -> u64 {
        self.shown
    }
}

/// The rows of the list as positions: the messages loaded (`from` to `end`), then the rows that
/// hold none, from `trailing` on, one position each past `end`.
#[derive(Clone, Copy)]
struct Positions {
    from: u64,
    end: u64,
    trailing: usize,
    rows: usize,
    /// A window around a message, not the conversation's end.
    windowed: bool,
}

impl ThreadView {
    /// How the rows count, for the conversation as the model holds it now.
    fn bar_positions(&self, cx: &App) -> Option<(Positions, u64)> {
        let t = self.model.read(cx).thread_of(self.id.as_deref())?;
        let count = t.count.filter(|c| *c > 0)?;
        let rows = self.rows.len();
        let trailing = (0..rows)
            .rev()
            .take_while(|k| self.rows.get(*k).and_then(|r| r.message()).is_none())
            .last()
            .unwrap_or(rows);
        let end = t.loaded_to.unwrap_or(count);
        // A window's rows end with its last message: none hold no message there.
        let extra = if t.loaded_to.is_none() {
            rows - trailing
        } else {
            0
        };
        let p = Positions {
            from: t.loaded_from,
            end,
            trailing,
            rows,
            windowed: t.loaded_to.is_some(),
        };
        // In range: a few rows past a count of messages.
        Some((p, count + extra as u64))
    }

    /// Row `k`'s first position.
    fn bar_start(&self, k: usize, p: Positions) -> u64 {
        if k >= p.trailing {
            // In range: a row index, a few past the conversation's end.
            return p.end + (k - p.trailing) as u64;
        }
        (0..=k)
            .rev()
            .find_map(|i| self.rows.get(i).and_then(|r| r.message()))
            .unwrap_or(p.from)
    }

    /// The positions row `k` spans: from its start to the next row's.
    fn bar_span(&self, k: usize, p: Positions, total: u64) -> (u64, u64) {
        let start = self.bar_start(k, p);
        let stop = if k + 1 < p.rows {
            self.bar_start(k + 1, p)
        } else if p.trailing < p.rows {
            total
        } else {
            p.end
        };
        (start, stop.max(start))
    }

    /// Where the view stands, in positions of the whole conversation.
    fn bar_place(&self, cx: &App) -> Option<Place> {
        if self.all_in_sight(cx) {
            return None;
        }
        let (p, total) = self.bar_positions(cx)?;
        let view = self.list.viewport_bounds();
        let ((first, f), (last, l)) = self.drawn.between(view.top(), view.bottom())?;
        let at = |k: usize, share: f32| {
            let (start, stop) = self.bar_span(k, p, total);
            start as f32 + share * stop.saturating_sub(start) as f32
        };
        let (top, bottom) = (at(first, f), at(last, l));
        // Following the conversation's end: the length it had, at the bottom, whatever the reply
        // being written adds, until the view's height changes.
        let following = self.following_end() && !p.windowed;
        let height = view.size.height;
        let size = match self.bar_size.get() {
            Some((size, at)) if following && at == height => size,
            _ => {
                let size = (bottom - top).max(f32::EPSILON);
                self.bar_size.set(Some((size, height)));
                size
            }
        };
        // Exact up to 2^24 positions; past that, a hair off on a thumb a few pixels long.
        let total = total as f32;
        Some(Place {
            bounds: view,
            span: Span {
                content: total,
                viewport: size,
                offset: if following { total - size } else { top },
            },
            on_its_own: following,
        })
    }

    /// The thumb dragged to `offset` (in positions).
    fn bar_go_to(&mut self, offset: f32, cx: &mut Context<Self>) {
        let Some(span) = self.bar_place(cx).map(|p| p.span) else {
            return;
        };
        let Some((p, total)) = self.bar_positions(cx) else {
            return;
        };
        let Some(t) = self.model.read(cx).thread_of(self.id.as_deref()) else {
            return;
        };
        let (windowed, busy) = (
            t.windowed(),
            t.loading_older.is_some() || t.loading_newer.is_some() || t.replacing(),
        );
        self.stop_glide();
        self.bar_goal = None;
        // Down to the end: the list follows it again (from a window, the end comes back).
        if offset >= span.content - span.viewport - 1e-3 {
            if windowed {
                self.jump_to_bottom(cx);
            } else {
                self.list.scroll_to(ListOffset {
                    item_ix: self.rows.len(),
                    offset_in_item: px(0.),
                });
                self.set_following(true, cx);
                cx.notify();
            }
            return;
        }
        let at = offset.max(0.);
        // In range: from 0 up to the positions' count.
        let position = at.floor() as u64;
        let row = if position >= p.end && p.trailing < p.rows {
            // In range: a few positions past the end, a row among the last few.
            Some((p.trailing + (position - p.end) as usize).min(p.rows - 1))
        } else if position < p.from || position >= p.end {
            // Past the pages held: the window around it, one at a time; the latest kept while
            // one is on its way.
            if busy {
                self.bar_goal = Some(position);
            } else {
                self.bar_reveal(position, cx);
            }
            return;
        } else {
            self.rows.row_of(position)
        };
        let Some(row) = row else {
            return;
        };
        let (start, stop) = self.bar_span(row, p, total);
        let share = if stop > start {
            ((at - start as f32) / (stop - start) as f32).clamp(0., 1.)
        } else {
            0.
        };
        let height = self
            .drawn
            .height_of(row)
            .or_else(|| self.list.bounds_for_item(row).map(|b| b.size.height));
        let inside = height.map_or(px(0.), |h: Pixels| h * share);
        self.list.scroll_to(ListOffset {
            item_ix: row,
            offset_in_item: inside,
        });
        self.after_scroll(at < span.offset, false, cx);
        cx.notify();
    }

    /// The window around message `at`, as the rail opens it.
    fn bar_reveal(&mut self, at: u64, cx: &mut Context<Self>) {
        if let Some(id) = self.id.as_ref() {
            // Owned by the model until the window comes.
            let id = id.clone();
            self.model.update(cx, |m, _| m.reveal = Some((id, at)));
            self.reveal(cx);
        }
    }

    /// A page came: the place the thumb asked for meanwhile, if it is still to reach.
    pub(super) fn bar_resume(&mut self, cx: &mut Context<Self>) {
        let busy = self
            .model
            .read(cx)
            .thread_of(self.id.as_deref())
            .is_some_and(|t| {
                t.loading_older.is_some() || t.loading_newer.is_some() || t.replacing()
            });
        if !busy && let Some(at) = self.bar_goal.take() {
            self.bar_reveal(at, cx);
        }
    }
}
