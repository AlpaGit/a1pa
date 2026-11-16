//! A CLI's own subagent's thread, read only (`app::subagents`): its title and what it does now,
//! then what it was asked, its replies, its tool calls with the first line of what they gave
//! back; the latest at the bottom, what does not fit scrolled away above; under it, the keys. No
//! field: nothing is written to it.

use alpaa_core::Kind;
use alpaa_engine::subchats::track::agents as w;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};

use super::hints;
use super::overlay::{Shown, content_width, dialog};
use crate::app::{AgentDialog, App};
use crate::markdown;
use crate::port::Port;
use crate::{texts, theme, wrap};

/// The dialog's width at most: a reading column.
const WIDTH: u16 = 84;

pub fn thread<P: Port>(f: &mut Frame, area: Rect, app: &App<P>, d: &AgentDialog) -> Shown {
    let text_w = content_width(area, WIDTH).max(10);
    let row = (app.threads.get(&d.id)).and_then(|t| t.agents.iter().find(|a| a.call == d.call));
    // Allocated: the head's few lines, made each time it is drawn (its row's state moves).
    let mut head = Vec::new();
    if let Some(a) = row {
        let title = wrap::truncate(&w::title(a), text_w);
        head.push(Line::styled(title, theme::text().patch(theme::strong())));
        head.push(Line::styled(
            wrap::truncate(&w::state(a), text_w),
            theme::faint(),
        ));
        head.push(Line::default());
        if !a.traffic.is_empty() {
            head.extend(markdown::render_linked(&w::traffic(a), text_w).0);
            head.push(Line::default());
        }
    }
    // The thread's lines, rendered again only when what they show changed.
    let len = d.entries.as_ref().map_or(0, Vec::len);
    let key = (len, d.unreadable, text_w);
    let stale = d
        .drawn
        .borrow()
        .as_ref()
        .is_none_or(|(n, u, w, _)| (*n, *u, *w) != key);
    if stale {
        *d.drawn.borrow_mut() = Some((len, d.unreadable, text_w, entries(d, text_w)));
    }
    let drawn = d.drawn.borrow();
    let body = drawn.as_ref().map_or(&[][..], |(.., l)| l.as_slice());
    // Borrowed: the head's lines, then the thread's, as one list to scroll.
    let lines: Vec<&Line<'static>> = head.iter().chain(body).collect();
    // Allocated: whose it is and that it is read only, once per drawing (its CLI's name in them).
    let title = row.map_or_else(|| w::agent_read_only().to_string(), w::head);
    let room = dialog(f, area, WIDTH, usize::from(area.height), &title);
    let area = room.area;
    if area.height < 2 {
        return (room.rect, Vec::new());
    }
    // The last row: the keys.
    let keys_y = area.y + area.height - 1;
    let shown = (keys_y - area.y) as usize;
    // Scrolled up from the end, never past the first line.
    let most = lines.len().saturating_sub(shown);
    d.most.set(most);
    let end = lines.len().saturating_sub(d.up.min(most));
    let skip = end.saturating_sub(shown);
    for (k, line) in lines[skip..end].iter().copied().enumerate() {
        f.buffer_mut()
            .set_line(area.x, area.y + k as u16, line, area.width);
    }
    let keys = match app.agent_job(&d.id, &d.call) {
        Some(_) => hints(&[
            ("↑ ↓", texts::scroll()),
            (texts::key_delete(), w::agent_stop()),
        ]),
        None => hints(&[("↑ ↓", texts::scroll())]),
    };
    f.buffer_mut()
        .set_line(area.x, keys_y, &Line::from(keys), area.width);
    (room.rect, Vec::new())
}

/// The thread as lines: its task under a quiet word, its replies as Markdown, each step on one
/// quiet line; while it is read, nothing; unreadable, a quiet line that says so.
fn entries(d: &AgentDialog, width: usize) -> Vec<Line<'static>> {
    let Some(list) = &d.entries else {
        return Vec::new();
    };
    if d.unreadable {
        return vec![Line::styled(w::agent_unreadable(), theme::faint())];
    }
    // The dialog's lines, made each time it is drawn (a thread of a few dozen entries).
    let mut out = Vec::new();
    for (k, e) in list.iter().enumerate() {
        match e.kind {
            Kind::User => {
                if k > 0 {
                    out.push(Line::default());
                }
                out.push(Line::styled(w::agent_task(), theme::faint()));
                out.extend(markdown::render_linked(&e.text, width).0);
                out.push(Line::default());
            }
            Kind::Agent => {
                out.extend(markdown::render_linked(&e.text, width).0);
                out.push(Line::default());
            }
            _ => {
                let line = e.text.lines().find(|l| !l.trim().is_empty());
                let line = wrap::truncate(line.unwrap_or_default().trim(), width);
                out.push(Line::from(Span::styled(line, theme::faint())));
            }
        }
    }
    out
}
