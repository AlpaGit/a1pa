//! The side chat's dialog: its exchanges (the latest at the bottom, what does not fit scrolled
//! away above, the arrows scroll them), the answer being written, a quiet line for a wait or a
//! failure, the field, and its keys. Its words are the engine's (`side::said`), the same in
//! every interface; the keys' verbs are the terminal's.

use std::sync::Arc;

use alpaa_engine::side::said as w;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};

use super::overlay::{Shown, content_width, dialog, field};
use super::{hints, links};
use crate::app::{App, SideChat, SideDialog, Undo};
use crate::markdown::{self, Links};
use crate::port::Port;
use crate::{texts, theme, wrap};

/// The dialog's width at most: a reading column.
const WIDTH: u16 = 84;

/// The dialog; the links on its lines go to `spots`, for a click (they open where the terminal
/// can, as a reply's do).
pub fn dialog_of<P: Port>(
    f: &mut Frame,
    area: Rect,
    app: &App<P>,
    d: &SideDialog,
    spots: &mut Vec<(Rect, Arc<str>)>,
) -> Shown {
    let empty = SideChat::default();
    let chat = app.side_chat().unwrap_or(&empty);
    let text_w = content_width(area, WIDTH).max(10);
    let (lines, links) = exchanges(chat, text_w);
    // Exchanges, a line of air, the state, the field, the keys; holding an exchange, as tall as
    // the screen lets it be, so what streams never moves the field or the keys.
    let rows = if chat.kept.is_empty() {
        lines.len().max(1) + 4
    } else {
        usize::from(area.height)
    };
    let room = dialog(f, area, WIDTH, rows, w::side_title());
    let area = room.area;
    if area.height < 3 {
        return (room.rect, Vec::new());
    }
    // The bottom three rows: the state (or air), the field, the keys.
    let field_y = area.y + area.height - 2;
    let state_y = field_y - 1;
    let shown = (state_y - area.y) as usize;
    // Scrolled up from the end, never past the first line.
    let most = lines.len().saturating_sub(shown);
    d.most.set(most);
    let end = lines.len().saturating_sub(d.up.min(most));
    let skip = end.saturating_sub(shown);
    for (k, line) in lines[skip..end].iter().enumerate() {
        let y = area.y + k as u16;
        f.buffer_mut().set_line(area.x, y, line, area.width);
        if !links.places.is_empty() {
            let at = (area.x, y, area.right());
            let found = links::paint(
                f.buffer_mut(),
                at,
                &links,
                (skip + k, links::SIDE_KEY),
                app.setup.links,
            );
            // Shared: each target, for the click that may come.
            spots.extend(found.into_iter().map(|(r, url)| (r, Arc::clone(url))));
        }
    }
    if let Some(state) = chat.state() {
        let line = Line::styled(wrap::truncate(&state, area.width as usize), theme::faint());
        f.buffer_mut().set_line(area.x, state_y, &line, area.width);
    }
    field(
        f,
        Rect::new(area.x, field_y, area.width, 1),
        &d.input,
        w::side_placeholder(),
    );
    let undo = matches!(app.undo_offered(), Some(Undo::Side { .. }));
    // The keys that do something now, one line.
    let mut pairs = vec![(texts::key_enter(), texts::side_ask())];
    if chat.answering() {
        pairs.push(("Esc", texts::stop()));
    } else if chat.can_bring() {
        pairs.push(("Ctrl+R", texts::side_bring()));
    }
    if undo {
        pairs.push(("Ctrl+Z", texts::undo()));
    } else if !chat.kept.is_empty() {
        pairs.push(("Ctrl+L", texts::side_clear()));
    }
    let keys: Vec<Span> = hints(&pairs);
    f.buffer_mut()
        .set_line(area.x, field_y + 1, &Line::from(keys), area.width);
    (room.rect, Vec::new())
}

/// The exchanges as lines, and their links: each question on its mark, its answer under it (the
/// one being written as far as it came); without any, what the side chat is for.
fn exchanges(chat: &SideChat, width: usize) -> (Vec<Line<'static>>, Links) {
    let mut links = Links::default();
    if chat.kept.is_empty() {
        let lines = wrap::wrap_plain(w::side_empty(), theme::faint(), width, &[], &[]);
        return (lines, links);
    }
    // The dialog's lines, made each time it is drawn (a few exchanges).
    let mut out = Vec::new();
    for (k, a) in chat.kept.iter().enumerate() {
        if k > 0 {
            out.push(Line::default());
        }
        let (question, found) = markdown::plain_linked(
            &a.q,
            theme::text().patch(theme::strong()),
            width,
            &[Span::styled("› ", theme::accent())],
            &[Span::raw("  ")],
        );
        links.put_below(found, out.len(), 0);
        out.extend(question);
        // Its answer, or the one being written when it is this exchange's.
        let answer = if a.a.is_empty() {
            chat.live_of(a.at).unwrap_or_default()
        } else {
            a.a.as_str()
        };
        if !answer.is_empty() {
            let (lines, found) = markdown::render_linked(answer, width);
            links.put_below(found, out.len(), 0);
            out.extend(lines);
        }
    }
    (out, links)
}
