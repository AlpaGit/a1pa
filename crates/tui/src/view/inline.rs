//! The terminal in its own scrollback (`crate::inline`): the thread's pieces laid out as rows of
//! the terminal (`rows`), and the live foot under them (`Foot`): what still changes in the
//! thread, then the composer and its status line; a dialog open shows above the composer, the
//! list of conversations in their place.

use ratatui::Frame;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;

pub use super::thread::written::{Again, Piece, Plan, Written};

use super::{READING, bottom, brand, links, list, overlay};
use crate::app::{App, Focus};
use crate::port::Port;
use crate::theme;

/// The empty state's rows at most, under which the composer shows.
const EMPTY_ROWS: u16 = 16;

/// The reading column on a terminal `width` cells wide: from its first column, as wide as on
/// the full screen at most, its last column left free (the writer never writes there). In the
/// terminal's own scrollback the thread starts at the margin, as the shell's lines do: a
/// selection copies no margin.
pub fn column(width: u16) -> (u16, u16) {
    (0, width.saturating_sub(1).min(READING))
}

/// The last `max` rows of `pieces`, laid out from the top of a buffer `width` cells wide, in the
/// reading column, a line of air before those that ask for it, on the terminal's own background;
/// their links open where the terminal can (`links_on`).
pub fn rows(pieces: &[Piece], width: u16, links_on: bool, max: usize) -> Buffer {
    let (x, w) = column(width);
    let n: usize = pieces
        .iter()
        .map(|p| p.lines.len() + usize::from(p.air))
        .sum();
    let skip = n.saturating_sub(max);
    let height = u16::try_from(n - skip).unwrap_or(u16::MAX);
    // Allocated: the rows, once per frame that has some (cut to what shows).
    let mut buf = Buffer::empty(Rect::new(0, 0, width, height));
    buf.set_style(buf.area, theme::text());
    let mut k = 0usize;
    for p in pieces {
        k += usize::from(p.air);
        for (j, line) in p.lines.iter().enumerate() {
            let Some(y) = k.checked_sub(skip).and_then(|y| u16::try_from(y).ok()) else {
                k += 1;
                continue;
            };
            if y >= height {
                return buf;
            }
            buf.set_line(x, y, line, w);
            if !p.links.places.is_empty() {
                links::paint(&mut buf, (x, y, x + w), &p.links, (j, p.key), links_on);
            }
            k += 1;
        }
    }
    buf
}

/// What the foot shows above the composer.
enum Top {
    /// What still changes in the thread: its last rows that fit.
    Thread(Buffer),
    /// The conversation's empty state.
    Empty,
    /// The dialog open, in this many rows.
    Dialog(u16),
    /// The list of conversations, in this many rows, without the composer.
    List(u16),
}

/// The foot, measured for a terminal `width` by `height`: its rows and what they hold.
pub struct Foot {
    top: Top,
    bottom: bottom::Bottom,
    /// A line of air between what is above and the composer.
    air: bool,
    width: u16,
    height: u16,
}

impl Foot {
    /// `pending`: the thread's pieces that still change, laid out (`rows`). `written`: something
    /// is written above. `dialog`: the rows the dialog open takes, once measured (`Foot::dialog`).
    pub fn measure<P: Port>(
        app: &mut App<P>,
        pending: Buffer,
        plan_empty: bool,
        written: bool,
        (width, height): (u16, u16),
        dialog: Option<u16>,
    ) -> Foot {
        let (_, w) = column(width);
        let bottom = bottom::Bottom::measure(app, w as usize, height);
        let b = bottom.height().min(height);
        let room = height.saturating_sub(b + 1);
        let top = if app.focus == Focus::List && app.overlay.is_none() {
            Top::List((height * 2 / 3).max(10).min(height))
        } else if let Some(rows) = dialog.filter(|_| app.overlay.is_some()) {
            Top::Dialog(rows.min(room))
        } else if plan_empty && pending.area.height == 0 {
            Top::Empty
        } else {
            Top::Thread(last_rows(&pending, room))
        };
        let top_h = match &top {
            Top::Thread(buf) => buf.area.height,
            Top::Empty => EMPTY_ROWS.min(room),
            Top::Dialog(rows) => *rows,
            Top::List(rows) => *rows,
        };
        let air = !matches!(top, Top::List(_)) && (written || top_h > 0);
        let total = match top {
            Top::List(rows) => rows,
            _ => top_h + u16::from(air) + b,
        };
        Foot {
            top,
            bottom,
            air,
            width,
            height: total.min(height).max(1),
        }
    }

    pub fn height(&self) -> u16 {
        self.height
    }

    /// Draws the foot on a frame of its size.
    pub fn render<P: Port>(self, f: &mut Frame, app: &mut App<P>) {
        let area = f.area();
        // The terminal's own background: the foot goes into its scrollback with the thread.
        f.buffer_mut().set_style(area, theme::text());
        reset_areas(app);
        let (x, w) = column(self.width);
        let b = self.bottom.height().min(area.height);
        let top_h = match &self.top {
            Top::List(rows) => {
                app.areas.list = Rect::new(0, 0, area.width, *rows);
                list::render(f.buffer_mut(), app.areas.list, app);
                overlay::render(f, area, app);
                return;
            }
            Top::Thread(buf) => {
                let h = buf.area.height.min(area.height);
                for y in 0..h {
                    for cx in 0..buf.area.width.min(area.width) {
                        // Copied: a cell of the rows laid out, into the frame.
                        f.buffer_mut()[(cx, y)] = buf[(cx, y)].clone();
                    }
                }
                h
            }
            Top::Empty => {
                let h = EMPTY_ROWS.min(area.height.saturating_sub(b + 1));
                let no_connector = app.connectors.is_empty();
                brand::empty_state(
                    f.buffer_mut(),
                    Rect::new(x, 0, w, h),
                    no_connector,
                    app.found.as_deref(),
                );
                h
            }
            Top::Dialog(rows) => *rows,
        };
        let y = top_h + u16::from(self.air);
        let bottom_area = Rect::new(x, y.min(area.height - b), w, b);
        app.areas.model_at = self.bottom.render(f, bottom_area, app);
        // A dialog above the composer, in its own rows: it never covers what is typed.
        let dialog_area = Rect::new(0, 0, area.width, top_h);
        overlay::render(f, dialog_area, app);
    }
}

/// The rows a dialog open takes, measured on a frame of the screen's size (the dialog sizes itself
/// to the room it is given): itself, a line of air above it and one under it.
pub fn dialog_rows<P: Port>(f: &mut Frame, app: &mut App<P>) -> u16 {
    let area = f.area();
    overlay::render(f, area, app);
    let d = app.areas.dialog;
    // The dialog in its own rows, a line of air above it (where it places itself) and under it.
    (d.height + 2).min(area.height)
}

/// The last `n` rows of `buf` (all of them when it has fewer).
pub fn last_rows(buf: &Buffer, n: u16) -> Buffer {
    let h = buf.area.height;
    let n = n.min(h);
    let mut out = Buffer::empty(Rect::new(0, 0, buf.area.width, n));
    for y in 0..n {
        for x in 0..buf.area.width {
            // Copied: a cell, the rows kept are the frame's own.
            out[(x, y)] = buf[(x, h - n + y)].clone();
        }
    }
    out
}

/// What the full screen's drawing resets each frame: only what this frame draws is reached.
fn reset_areas<P: Port>(app: &mut App<P>) {
    let a = &mut app.areas;
    a.list = Rect::default();
    a.rows.clear();
    a.answers.clear();
    a.links.clear();
    a.thread_links.clear();
    a.thread = Rect::default();
    a.selection_shown = false;
}
