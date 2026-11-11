//! What the terminal is told, in its own scrollback: rows written for good above the foot, and
//! the foot painted again where it changed. Every move is relative to where the foot is (the
//! terminal is never asked where its cursor stands: the answer would come as keys), inside one
//! synchronized update, so a terminal that keeps them never shows half a frame. The last column
//! is never written (a console that wraps there at once would add a line): what shows there is
//! the row's color, erased to the end of the line. The foot never gets shorter on screen: rows
//! of air above it keep the composer where it was until the thread fills them (AGENTS.md §3,
//! nothing moves under the cursor).

use std::io::{self, Write};

use crossterm::Command;
use crossterm::cursor::{Hide, MoveDown, MoveTo, MoveToColumn, MoveUp, Show};
use crossterm::style::{Attribute, Color as CColor, SetAttribute, SetColors};
use crossterm::terminal::{BeginSynchronizedUpdate, Clear, ClearType, EndSynchronizedUpdate};
use ratatui::backend::IntoCrossterm;
use ratatui::buffer::{Buffer, Cell, CellDiffOption, CellWidth};
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier};

/// One frame for the terminal.
pub struct Paint<'a> {
    /// The visible screen wiped first: the terminal's width changed and it may have cut its
    /// lines anew.
    pub wipe: bool,
    /// Rows written for good above the foot.
    pub above: &'a Buffer,
    pub foot: Buffer,
    /// Where the text's cursor stands in the foot (None: hidden).
    pub caret: Option<(u16, u16)>,
    /// The terminal's height: the foot's air never makes it taller.
    pub screen: u16,
}

/// What the terminal shows of the foot, as last told.
#[derive(Default)]
pub struct Writer {
    /// The foot as told, its rows of air above it included.
    shown: Option<Buffer>,
    caret: Option<(u16, u16)>,
    /// The foot's row the terminal's cursor stands on.
    at: u16,
}

impl Writer {
    /// Tells the terminal what changed: nothing at all when nothing did.
    pub fn paint(&mut self, out: &mut impl Write, p: Paint<'_>) -> io::Result<()> {
        let rows = p.above.area.height;
        // The rows the foot held stay its own, less those the thread now takes: air above it.
        let held = match (&self.shown, p.wipe) {
            (Some(old), false) => old.area.height.saturating_sub(rows),
            _ => 0,
        };
        let h = p.foot.area.height;
        let air = held.saturating_sub(h).min(p.screen.saturating_sub(h));
        let foot = with_air(p.foot, air);
        let caret = p.caret.map(|(x, y)| (x, y + air));
        if !p.wipe && rows == 0 && self.shown.as_ref() == Some(&foot) && self.caret == caret {
            return Ok(());
        }
        // Allocated: the frame's sequences, a few kilobytes, written to the terminal at once.
        let mut s = String::new();
        ansi(&mut s, BeginSynchronizedUpdate);
        ansi(&mut s, Hide);
        // Taken while the rows are told, the new foot kept in its place once they are.
        let same_rows = self
            .shown
            .take()
            .filter(|old| !p.wipe && rows == 0 && old.area == foot.area);
        match &same_rows {
            Some(old) => {
                // The foot where it was, at its height: only its rows that changed.
                for y in 0..foot.area.height {
                    if row_of(old, y) != row_of(&foot, y) {
                        self.go(&mut s, y);
                        ansi(&mut s, MoveToColumn(0));
                        row(&mut s, &foot, y);
                    }
                }
            }
            None => {
                if p.wipe {
                    ansi(&mut s, MoveTo(0, 0));
                } else {
                    self.go(&mut s, 0);
                    ansi(&mut s, MoveToColumn(0));
                }
                // The old foot goes; what is written for good takes its place, the foot under it.
                ansi(&mut s, Clear(ClearType::FromCursorDown));
                for y in 0..rows {
                    row(&mut s, p.above, y);
                    s.push_str("\r\n");
                }
                let h = foot.area.height;
                for y in 0..h {
                    row(&mut s, &foot, y);
                    if y + 1 < h {
                        s.push_str("\r\n");
                    }
                }
                self.at = h.saturating_sub(1);
            }
        }
        if let Some((x, y)) = caret {
            self.go(&mut s, y);
            ansi(&mut s, MoveToColumn(x));
            ansi(&mut s, Show);
        }
        ansi(&mut s, EndSynchronizedUpdate);
        out.write_all(s.as_bytes())?;
        out.flush()?;
        // Kept: the foot as told, to tell the next one's changes.
        self.shown = Some(foot);
        self.caret = caret;
        // Where the foot is, for giving the terminal back after a panic too (`term`).
        crate::term::foot_at(Some(self.at));
        Ok(())
    }

    /// Takes the foot off the screen, the cursor where it began: what comes next (the shell's
    /// prompt) follows the thread.
    pub fn clear(&mut self, out: &mut impl Write) -> io::Result<()> {
        if self.shown.is_none() {
            return Ok(());
        }
        // Allocated: a few sequences.
        let mut s = String::new();
        self.go(&mut s, 0);
        ansi(&mut s, MoveToColumn(0));
        ansi(&mut s, Clear(ClearType::FromCursorDown));
        ansi(&mut s, Show);
        self.shown = None;
        self.caret = None;
        crate::term::foot_at(None);
        out.write_all(s.as_bytes())?;
        out.flush()
    }

    /// The rows from the foot's first one to the cursor (0: nothing drawn).
    pub fn at(&self) -> u16 {
        if self.shown.is_some() { self.at } else { 0 }
    }

    /// Moves to the foot's row `y`, from the row the cursor stands on.
    fn go(&mut self, s: &mut String, y: u16) {
        if y < self.at {
            ansi(s, MoveUp(self.at - y));
        } else if y > self.at {
            ansi(s, MoveDown(y - self.at));
        }
        self.at = y;
    }
}

/// `foot` under `air` blank rows.
fn with_air(foot: Buffer, air: u16) -> Buffer {
    if air == 0 {
        return foot;
    }
    let area = foot.area;
    // Allocated: the foot with its air, once per frame the foot is shorter than it was.
    let mut out = Buffer::empty(Rect::new(0, 0, area.width, area.height + air));
    let start = usize::from(air) * usize::from(area.width);
    out.content[start..start + foot.content.len()].clone_from_slice(&foot.content);
    out
}

fn ansi(s: &mut String, command: impl Command) {
    // Written to a String, which never fails.
    let _ = command.write_ansi(s);
}

/// Row `y` of `buf`, its cells, to tell whether it changed.
fn row_of(buf: &Buffer, y: u16) -> &[Cell] {
    let w = usize::from(buf.area.width);
    let start = usize::from(y) * w;
    buf.content.get(start..start + w).unwrap_or_default()
}

/// Row `y` of `buf` as the terminal prints it, from the first column: its cells by runs of one
/// style, a wide one and a link's run over the cells they take; past its last cell that shows
/// something, the terminal's own blank. Never the last column: its color, if it has one, is the
/// line's, erased to its end.
fn row(s: &mut String, buf: &Buffer, y: u16) {
    let cells = row_of(buf, y);
    let blank = |c: &Cell| {
        c.symbol() == " "
            && c.bg == Color::Reset
            && !c
                .modifier
                .intersects(Modifier::REVERSED | Modifier::UNDERLINED | Modifier::CROSSED_OUT)
    };
    let end = cells.iter().rposition(|c| !blank(c)).map_or(0, |x| x + 1);
    let last = cells.len().saturating_sub(1);
    let mut style = None;
    let mut x = 0;
    while x < end.min(last) {
        let c = &cells[x];
        let w = usize::from(c.cell_width().max(1));
        if x + w > last {
            break;
        }
        let now = (c.fg, c.bg, c.modifier);
        if style != Some(now) {
            sgr(s, now);
            style = Some(now);
        }
        // A cell left as it was on screen: on a row written whole, a blank.
        match c.diff_option {
            CellDiffOption::Skip => s.push(' '),
            _ => s.push_str(c.symbol()),
        }
        x += w;
    }
    match cells.get(last).filter(|_| end > last) {
        // The last column's color, as the line's from where the text stopped.
        Some(c) => sgr(s, (c.fg, c.bg, c.modifier)),
        None => ansi(s, SetAttribute(Attribute::Reset)),
    }
    ansi(s, Clear(ClearType::UntilNewLine));
    ansi(s, SetAttribute(Attribute::Reset));
}

/// A run's style, from nothing: its attributes, then its colors.
fn sgr(s: &mut String, (fg, bg, m): (Color, Color, Modifier)) {
    ansi(s, SetAttribute(Attribute::Reset));
    for (bit, attr) in [
        (Modifier::BOLD, Attribute::Bold),
        (Modifier::DIM, Attribute::Dim),
        (Modifier::ITALIC, Attribute::Italic),
        (Modifier::UNDERLINED, Attribute::Underlined),
        (Modifier::REVERSED, Attribute::Reverse),
        (Modifier::CROSSED_OUT, Attribute::CrossedOut),
    ] {
        if m.contains(bit) {
            ansi(s, SetAttribute(attr));
        }
    }
    let (fg, bg): (CColor, CColor) = (fg.into_crossterm(), bg.into_crossterm());
    if fg != CColor::Reset || bg != CColor::Reset {
        ansi(s, SetColors(crossterm::style::Colors::new(fg, bg)));
    }
}
