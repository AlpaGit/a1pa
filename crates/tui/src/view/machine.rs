//! The agents' processes (`app::machine`): the machine's memory in use, then each conversation
//! with a process its agents started (its title, how many and the memory they hold, the one
//! picked highlighted, one being stopped faded), its processes as a tree under it (each one step
//! further in than the one that started it), their memory and share of a processor on the right;
//! the keys at its foot.

use alpaa_engine::machine::said;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::Style;
use ratatui::text::{Line, Span};

use super::highlighted;
use super::overlay::{Shown, dialog};
use crate::app::App;
use crate::app::machine::MachineDialog;
use crate::port::Port;
use crate::{texts, theme, wrap};

/// Wide enough for a deep tree and its numbers on a wide terminal; a narrow one cuts the names.
const WIDTH: u16 = 96;
/// The memory's column and the processor's, on the right.
const MEMORY: usize = 10;
const CPU: usize = 7;

/// A row of the dialog, laid out at the dialog's width.
enum Row {
    /// Words on their own: faint, or in the text's color.
    Words(&'static str, bool),
    Blank,
    /// A conversation's head: its title and its count, picked or not, faded or not.
    Head(String, String, bool, bool),
    /// A process: its depth in the tree, its name, its memory and its share of a processor, and
    /// whether its conversation is being stopped (faded).
    Proc(usize, String, String, String, bool),
}

/// The text's style, faint for what is being stopped.
fn text(faded: bool) -> Style {
    if faded { theme::faint() } else { theme::text() }
}

impl Row {
    /// The row laid out at width `w`, its words taken (each row is drawn once).
    fn line(self, w: usize) -> Line<'static> {
        match self {
            Row::Words(words, faint) => Line::styled(wrap::truncate(words, w), text(faint)),
            Row::Blank => Line::raw(""),
            Row::Head(title, count, picked, faded) => {
                // Its title cut first, its count kept.
                let room = w.saturating_sub(count.chars().count());
                let line = Line::from(vec![
                    Span::styled(wrap::truncate(&title, room), text(faded)),
                    Span::styled(count, theme::faint()),
                ]);
                if picked { highlighted(line, w) } else { line }
            }
            Row::Proc(depth, name, memory, cpu, faded) => {
                let indent = 2 * (1 + depth.min(6));
                let room = w.saturating_sub(indent + MEMORY + CPU + 1);
                let name = wrap::truncate(&name, room);
                let pad = w.saturating_sub(indent + name.chars().count() + MEMORY + CPU);
                Line::from(vec![
                    Span::raw(" ".repeat(indent)),
                    Span::styled(name, text(faded)),
                    Span::raw(" ".repeat(pad)),
                    // Allocated: the numbers in their columns, once a row drawn.
                    Span::styled(format!("{memory:>MEMORY$}{cpu:>CPU$}"), theme::faint()),
                ])
            }
        }
    }
}

pub fn dialog_of<P: Port>(f: &mut Frame, area: Rect, app: &App<P>, d: &MachineDialog) -> Shown {
    // Allocated for this drawing, as every dialog's lines are.
    let mut body: Vec<Row> = Vec::new();
    let mut picked_at = 0;
    let sel = d.sel();
    match &d.read {
        None => body.push(Row::Words(said::reading(), true)),
        Some(m) if m.conversations.is_empty() => {
            body.push(Row::Words(said::none(), false));
            body.push(Row::Words(said::none_hint(), true));
        }
        Some(m) => {
            for (k, ran) in m.conversations.iter().enumerate() {
                if k > 0 {
                    body.push(Row::Blank);
                }
                if k == sel {
                    picked_at = body.len();
                }
                let faded = d.ending.contains_key(&ran.id);
                // Copied: the title is drawn past the list's borrow.
                let title = app
                    .meta(&ran.id)
                    .map(|m| m.title.clone())
                    .filter(|t| !t.is_empty())
                    .unwrap_or_else(|| texts::untitled().to_string());
                // Allocated: the head's and the rows' words, once per drawing.
                let count = format!("  {}", said::count(ran.procs.len(), ran.memory()));
                body.push(Row::Head(title, count, k == sel, faded));
                body.extend(ran.tree().into_iter().map(|(depth, p)| {
                    Row::Proc(
                        depth,
                        // Copied: the row is drawn past the read's borrow.
                        p.name.clone(),
                        alpaa_engine::tally::said::bytes(p.memory),
                        said::cpu_of(p.cpu),
                        faded,
                    )
                }));
            }
        }
    }
    let listed = d.read.as_ref().is_some_and(|m| !m.conversations.is_empty());
    // The load and a blank line, the body, then a blank line and the keys.
    let room = dialog(f, area, WIDTH, body.len() + 4, said::title());
    let w = room.area.width as usize;
    let fit = (room.area.height as usize).saturating_sub(4).max(1);
    // The picked conversation's head stays in view, a third down.
    let first = picked_at
        .saturating_sub(fit / 3)
        .min(body.len().saturating_sub(fit));
    let load = said::load_line(d.read.as_ref().and_then(|m| m.load)).unwrap_or_default();
    let mut lines: Vec<Line<'static>> = Vec::with_capacity(fit + 4);
    lines.push(Line::styled(wrap::truncate(&load, w), theme::faint()));
    lines.push(Line::raw(""));
    lines.extend(body.into_iter().skip(first).take(fit).map(|r| r.line(w)));
    lines.push(Line::raw(""));
    if listed {
        lines.push(Line::styled(
            wrap::truncate(said::keys(), w),
            theme::faint(),
        ));
    }
    super::draw_lines(f.buffer_mut(), room.area, &lines);
    // No row takes a click: the arrows pick a conversation.
    (room.rect, Vec::new())
}
