//! The terminal in its own scrollback (`[tui] inline`, `--inline`): no screen of its own, no
//! hold on the mouse, so its wheel, its selection and its links stay the terminal's. The thread
//! is written there for good, piece by piece (`view::inline::Written`); only a live foot under
//! it is drawn again: what still changes, the composer, its status line, a dialog open.

mod writer;

use std::io::{self, Write};

use ratatui::Terminal;
use ratatui::backend::{Backend, TestBackend};
use ratatui::buffer::Buffer;
use ratatui::layout::Position;

use crate::app::App;
use crate::port::Port;
use crate::view;
pub use writer::Writer;

/// Where the foot's frame keeps no cursor: drawn, the frame said none.
const NO_CARET: Position = Position::new(u16::MAX, u16::MAX);

/// The terminal drawn in its own scrollback.
pub struct Inline {
    written: view::inline::Written,
    writer: Writer,
    /// The foot, drawn off screen at its size, then told to the terminal (`writer`).
    foot: Terminal<TestBackend>,
    /// The terminal's size at the last frame.
    size: (u16, u16),
}

impl Default for Inline {
    fn default() -> Inline {
        Inline::new()
    }
}

impl Inline {
    pub fn new() -> Inline {
        // A test backend cannot fail: its error type has no value.
        let foot = Terminal::new(TestBackend::new(1, 1)).unwrap_or_else(|e| match e {});
        Inline {
            written: Default::default(),
            writer: Writer::default(),
            foot,
            size: (0, 0),
        }
    }

    /// Draws a frame on a terminal of `size`: what became final is written for good, the foot
    /// painted again where it changed. `resized`: the terminal said its size changed since the
    /// last frame (even back to the same size, its lines may have been cut anew).
    pub fn draw<P: Port>(
        &mut self,
        out: &mut impl Write,
        app: &mut App<P>,
        cache: &mut view::Cache,
        size: (u16, u16),
        resized: bool,
    ) -> io::Result<()> {
        let (w, h) = size;
        // Too small to draw on, as on the full screen: nothing until it grows.
        if w < 20 || h < 6 {
            return Ok(());
        }
        let first = self.size == (0, 0);
        let width_changed = !first && self.size.0 != w;
        let height_changed = !first && self.size.1 != h;
        self.size = (w, h);
        // Another width, or a resize the foot's top may not have survived (it was further up
        // than the screen now holds): the visible screen is wiped and what fits written again.
        // Another height alone keeps everything where it is: the foot is drawn again.
        let same = !width_changed && !height_changed;
        let wipe =
            !first && (width_changed || height_changed && self.writer.at() >= h || resized && same);
        // The scrollback follows the end, never a window (one the full screen left). Copied: the
        // id, past the borrow of the thread.
        let current = app.current.clone();
        if let Some(id) = &current
            && app.threads.get(id).is_some_and(|t| t.detached())
        {
            app.back_to_end(id);
        }
        let (_, col) = view::inline::column(w);
        let plan = self.written.plan(app, cache, usize::from(col), wipe);
        if plan.revealed
            && let Some(t) = current.and_then(|id| app.threads.get_mut(&id))
        {
            // Written once for good.
            t.reveal = None;
            t.found = None;
        }
        // The palette's "Open a link": what was written lately, and the foot's (no place on
        // screen: the terminal opens them itself, or the palette does).
        app.areas.thread_links = plan
            .links
            .iter()
            .map(|url| (ratatui::layout::Rect::default(), std::sync::Arc::clone(url)))
            .collect();
        let links = app.setup.links;
        let rows = usize::from(h);
        // Wiped, the screen shows again only what fits on it; else everything goes above.
        let max_above = if wipe { rows } else { usize::MAX };
        let above = view::inline::rows(&plan.above, w, links, max_above);
        let pending = view::inline::rows(&plan.pending, w, links, rows);
        // A dialog open is measured first, at the screen's height, then given the rows it takes.
        let dialog = match app.overlay.is_some() {
            true => self.frame((w, h), |f| view::inline::dialog_rows(f, app)).0,
            false => None,
        };
        let written = self.written.wrote();
        let foot = view::inline::Foot::measure(app, pending, plan.empty, written, (w, h), dialog);
        let foot_h = foot.height();
        let (_, buf, caret) = self.frame((w, foot_h), |f| foot.render(f, app));
        let above = match wipe {
            true => view::inline::last_rows(&above, h.saturating_sub(foot_h)),
            false => above,
        };
        self.writer.paint(
            out,
            writer::Paint {
                wipe,
                above: &above,
                foot: buf,
                caret,
                screen: h,
            },
        )
    }

    /// Takes the foot off the screen (a quit, or the full screen taking over).
    pub fn clear(&mut self, out: &mut impl Write) -> io::Result<()> {
        self.writer.clear(out)
    }

    /// Draws `draw` on the off-screen frame at `size`: what it answers, the buffer, and where it
    /// put the text's cursor.
    fn frame<T>(
        &mut self,
        (w, h): (u16, u16),
        draw: impl FnOnce(&mut ratatui::Frame) -> T,
    ) -> (Option<T>, Buffer, Option<(u16, u16)>) {
        self.foot.backend_mut().resize(w, h);
        let _ = self.foot.backend_mut().set_cursor_position(NO_CARET);
        let mut answer = None;
        // A test backend cannot fail to draw: its error type has no value.
        let _ = self.foot.draw(|f| answer = Some(draw(f)));
        let caret = self
            .foot
            .backend_mut()
            .get_cursor_position()
            .ok()
            .filter(|p| *p != NO_CARET)
            .map(|p| (p.x, p.y));
        // Copied: the foot's cells, kept by the writer to tell the next frame's changes.
        let buf = self.foot.backend().buffer().clone();
        (answer, buf, caret)
    }
}

#[cfg(test)]
mod tests;
#[cfg(test)]
pub(crate) mod vt;
