//! What floats: the model list and the palette, in the dialogs' common frame (a surface set in
//! the upper part of the screen, its title and Escape on top; an edge only where surfaces have
//! no color of their own). The keys and the modes are in `dialogs`, the model's panel in
//! `panel`.

use alpaa_engine::connect::Offering;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Clear};

use super::bottom::{gauge, usage_detail};
use super::{dialogs, highlighted, spans_width};
use crate::app::{App, Entry, Overlay, PickRow, Picker};
use crate::composer::Composer;
use crate::port::Port;
use crate::{items, texts, theme, wrap};

/// Where a dialog was drawn, and its rows on screen with what each one chooses (for the mouse).
pub type Shown = (Rect, Vec<(u16, usize)>);

pub fn render<P: Port>(f: &mut Frame, area: Rect, app: &mut App<P>) {
    // Owned: the places that choose something, and the dialog's links, kept for the next input.
    let (mut spots, mut links) = (Vec::new(), Vec::new());
    let shown = match &app.overlay {
        Some(Overlay::Panel) => super::panel::panel(f, area, app, &mut spots),
        Some(Overlay::Picker(p)) => picker(f, area, app, p),
        Some(Overlay::Palette(_)) => palette(f, area, app),
        Some(Overlay::Help(top)) => dialogs::help(f, area, *top),
        Some(Overlay::Modes(m)) => super::agent_modes::render(f, area, app, m),
        Some(Overlay::Signatures(s)) => dialogs::signatures(f, area, s),
        Some(Overlay::Shells(s)) => super::shells::shells(f, area, app, s),
        Some(Overlay::Providers(p)) => super::providers::providers(f, area, app, p),
        Some(Overlay::Server(d)) => super::server::dialog(f, area, d),
        Some(Overlay::Instance(d)) => super::instance::dialog(f, area, d),
        Some(Overlay::Registry(d)) => super::registry::dialog(f, area, d),
        Some(Overlay::Side(d)) => super::side::dialog_of(f, area, app, d, &mut links),
        Some(Overlay::Fresh(d)) => super::fresh::dialog_of(f, area, app, d),
        Some(Overlay::Context(p)) => super::adds::context(f, area, app, p),
        Some(Overlay::Folders(d)) => super::adds::folders(f, area, d),
        Some(Overlay::Phone(d)) => super::phone::dialog(f, area, app, d),
        Some(Overlay::Usage(u)) => super::usage::usage(f, area, app, u),
        Some(Overlay::Switch(d)) => super::switch::switch(f, area, app, d),
        Some(Overlay::Redirects(d)) => super::redirects::redirects(f, area, app, d),
        Some(Overlay::Skills(d)) => super::skills::skills(f, area, app, d),
        Some(Overlay::Mcp(d)) => super::mcp::mcp(f, area, app, d),
        Some(Overlay::Scripts(d)) => super::scripts::scripts(f, area, app, d),
        Some(Overlay::Goal(d)) => super::goal::goal(f, area, app, d),
        Some(Overlay::Decisions(d)) => super::decisions::decisions(f, area, app, d),
        Some(Overlay::Spread(top, call)) => super::spread::dialog_of(f, area, app, *top, *call),
        Some(Overlay::Analytics(a)) => super::usage::analytics(f, area, app, a),
        Some(Overlay::Import(p)) => super::imports::dialog_of(f, area, p),
        Some(Overlay::Track(d)) => super::track::track(f, area, app, d.sel),
        Some(Overlay::Agent(d)) => super::agent_thread::thread(f, area, app, d),
        Some(Overlay::Tasks(d)) => super::tasks::tasks(f, area, app, d.sel),
        Some(Overlay::Presets(d)) => super::presets::presets(f, area, app, d),
        Some(Overlay::Settings(d)) => super::settings::settings(f, area, app, d),
        Some(Overlay::SubagentLimits(d)) => super::subagent_limits::render(f, area, app, d),
        Some(Overlay::Ready(d)) => super::ready::ready(f, area, app, d),
        Some(Overlay::Worklists(d)) => super::worklists::worklists(f, area, app, d),
        Some(Overlay::Links(d)) => super::link_list::dialog_of(f, area, d),
        Some(Overlay::Unfinished(d)) => super::unfinished::dialog_of(f, area, d),
        Some(Overlay::Machine(d)) => super::machine::dialog_of(f, area, app, d),
        Some(Overlay::Browser(d)) => super::browser::render(f, area, d),
        Some(Overlay::Bench(_)) => super::bench::render(f, area, app),
        Some(Overlay::Recall(d)) => super::recall::dialog_of(f, area, app, d),
        Some(Overlay::Goto(d)) => super::goto::goto_of(f, area, app, d),
        Some(Overlay::EditSent(d)) => super::goto::edit_of(f, area, d),
        Some(Overlay::Export(d)) => super::export::dialog_of(f, area, app, d),
        None => Shown::default(),
    };
    (app.areas.dialog, app.areas.dialog_rows) = shown;
    app.areas.dialog_spots = spots;
    // Under a dialog, the thread's links are out of reach: only the dialog's open.
    if app.overlay.is_some() {
        app.areas.links = links;
    }
}

/// The room a dialog's content has, and the dialog's own place.
pub struct Room {
    pub area: Rect,
    pub rect: Rect,
}

/// A dialog's frame for `content` rows of `width` cells (cut to the screen): the surface, its
/// title and Escape on top, a line of air under them. Answers the room for the content.
pub fn dialog(f: &mut Frame, area: Rect, width: u16, content: usize, title: &str) -> Room {
    let panels = theme::has_panels();
    let edge = u16::from(!panels);
    let w = width.min(area.width.saturating_sub(2)).max(10);
    // A line of air (or the edge), the title, its air, the content, a line of air; the edge.
    let h = (content as u16 + 4 + edge)
        .min(area.height.saturating_sub(1))
        .max(4);
    let x = area.x + (area.width - w) / 2;
    let y = area.y + ((area.height - h) / 4).max(1).min(area.height - h);
    let rect = Rect::new(x, y, w, h);
    // What is under steps back while the dialog is there (its shadow, in a terminal).
    theme::step_back(f.buffer_mut(), area);
    let inner = if panels {
        f.render_widget(Clear, rect);
        f.buffer_mut()
            .set_style(rect, theme::float().patch(theme::text()));
        rect
    } else {
        // A cell of air on each side: what is under never touches its edge.
        let air = Rect::new(
            x.saturating_sub(1).max(area.x),
            y,
            (w + 2).min(area.x + area.width - x.saturating_sub(1).max(area.x)),
            h,
        );
        f.render_widget(Clear, air);
        f.buffer_mut()
            .set_style(air, theme::float().patch(theme::text()));
        let block = Block::bordered()
            .border_type(BorderType::Rounded)
            .border_style(theme::edge());
        let inner = block.inner(rect);
        f.render_widget(block, rect);
        inner
    };
    let pad = pad_for(inner.width);
    let content = Rect::new(
        inner.x + pad,
        inner.y,
        inner.width.saturating_sub(pad * 2),
        inner.height,
    );
    let cw = content.width as usize;
    let esc = texts::key_esc();
    let title = wrap::truncate(title, cw.saturating_sub(wrap::width(esc) + 2));
    let fill = cw.saturating_sub(wrap::width(&title) + wrap::width(esc));
    let head = Line::from(vec![
        Span::styled(title, theme::text().patch(theme::strong())),
        Span::raw(" ".repeat(fill)),
        Span::styled(esc, theme::faint()),
    ]);
    f.buffer_mut().set_line(
        content.x,
        content.y + u16::from(panels),
        &head,
        content.width,
    );
    let top = content.y + 2 + u16::from(panels);
    let bottom = (inner.y + inner.height).saturating_sub(1);
    let body = Rect::new(content.x, top, content.width, bottom.saturating_sub(top));
    Room { area: body, rect }
}

/// A one-line field: its text or what it is for, the cursor at its place. A text longer than
/// the field shows the part around the cursor.
pub(super) fn field(f: &mut Frame, at: Rect, input: &Composer, placeholder: &str) {
    let room = (at.width as usize).saturating_sub(3).max(1);
    let mark = Span::styled("› ", theme::accent());
    if input.text.is_empty() {
        let line = Line::from(vec![
            mark,
            Span::styled(placeholder.to_string(), theme::faint()),
        ]);
        f.buffer_mut().set_line(at.x, at.y, &line, at.width);
        f.set_cursor_position((at.x + 2, at.y));
        return;
    }
    // A line break shows as a space (the same byte, the cursor stays where it is): the field is
    // one line. Allocated only for a text that holds one (a list's rules).
    let text: std::borrow::Cow<str> = if input.text.contains('\n') {
        input.text.replace('\n', " ").into()
    } else {
        input.text.as_str().into()
    };
    // From the start, unless the cursor would fall past the field's end.
    let before = &text[..input.cursor];
    let mut start = 0;
    while wrap::width(&before[start..]) > room - 1 {
        start += before[start..].chars().next().map_or(1, char::len_utf8);
    }
    let shown = wrap::truncate(&text[start..], room);
    let line = Line::from(vec![mark, Span::styled(shown, theme::text())]);
    f.buffer_mut().set_line(at.x, at.y, &line, at.width);
    let col = wrap::width(&before[start..]);
    f.set_cursor_position((at.x + 2 + col as u16, at.y));
}

/// A list's rows under a field, scrolled so that the highlighted one (`sel`) shows. Answers
/// the rows on screen that choose something, and what.
pub(super) fn list(
    f: &mut Frame,
    room: &Room,
    lines: Vec<(Line<'static>, Option<usize>)>,
    sel: usize,
) -> Vec<(u16, usize)> {
    let area = Rect::new(
        room.area.x,
        room.area.y + 2,
        room.area.width,
        room.area.height.saturating_sub(2),
    );
    let sel_end = lines
        .iter()
        .rposition(|(_, k)| *k == Some(sel))
        .unwrap_or(0);
    let skip = (sel_end + 1).saturating_sub(area.height as usize);
    let mut rows = Vec::new();
    let mut shown = Vec::new();
    for (j, (line, k)) in lines.into_iter().skip(skip).enumerate() {
        if j >= area.height as usize {
            break;
        }
        if let Some(k) = k {
            rows.push((area.y + j as u16, k));
        }
        shown.push(line);
    }
    super::draw_lines(f.buffer_mut(), area, &shown);
    rows
}

/// A row, highlighted across the content's width when it is the one the keys move.
pub(super) fn row(line: Line<'static>, sel: bool, w: usize) -> Line<'static> {
    if sel { highlighted(line, w) } else { line }
}

/// `left`, then `right` against the row's right end (dropped if both do not fit).
pub(super) fn split(
    mut left: Vec<Span<'static>>,
    right: Vec<Span<'static>>,
    w: usize,
) -> Line<'static> {
    let (lw, rw) = (spans_width(&left), spans_width(&right));
    if rw > 0 && lw + 2 + rw <= w {
        left.push(Span::raw(" ".repeat(w - lw - rw)));
        left.extend(right);
    }
    Line::from(left)
}

/// A group's name over its rows, a line of air above all but the first.
fn label(lines: &mut Vec<(Line<'static>, Option<usize>)>, text: &str) {
    if !lines.is_empty() {
        lines.push((Line::default(), None));
    }
    lines.push((Line::styled(text.to_string(), theme::faint()), None));
}

fn picker<P: Port>(f: &mut Frame, area: Rect, app: &App<P>, p: &Picker) -> Shown {
    let width = 64;
    let inner_w = content_width(area, width);
    let mut lines: Vec<(Line<'static>, Option<usize>)> = Vec::new();
    if app.connectors.is_empty() {
        for l in wrap::wrap_plain(
            texts::no_connector_body(),
            theme::faint(),
            inner_w,
            &[],
            &[],
        ) {
            lines.push((l, None));
        }
    }
    let current = app.pick();
    let rows = p.rows(&app.connectors);
    if rows.is_empty() && !app.connectors.is_empty() {
        lines.push((Line::styled(texts::picker_nothing(), theme::faint()), None));
    }
    let now = app.now_ms;
    let mut k = 0usize;
    let mut first_k = 0usize;
    for r in rows {
        match r {
            PickRow::Presets => {
                let head = Span::styled(
                    alpaa_engine::presets::presets_title(),
                    theme::faint().patch(theme::strong()),
                );
                lines.push((Line::from(head), None));
            }
            PickRow::Preset(at) => {
                let pr = &p.order.presets[at];
                let sel = k == p.sel;
                // Its note on the highlighted line, as the window shows it under the list;
                // what it sets on the others.
                let what = match pr.when.trim() {
                    note if sel && !note.is_empty() => note.to_string(),
                    _ => {
                        alpaa_engine::presets::summary(pr, &app.connectors, crate::app::mode_label)
                    }
                };
                let room = inner_w.saturating_sub(2);
                let name = wrap::truncate(&pr.name, room);
                let what_room = room.saturating_sub(wrap::width(&name) + 2);
                // Allocated: the line's words, once per row drawn while the picker is open.
                let what = if what_room > 3 {
                    format!("  {}", wrap::truncate(&what, what_room))
                } else {
                    String::new()
                };
                let left = vec![
                    Span::raw("  "),
                    Span::styled(name, theme::text()),
                    Span::styled(what, theme::faint()),
                ];
                lines.push((row(split(left, Vec::new(), inner_w), sel, inner_w), Some(k)));
                k += 1;
            }
            PickRow::Connector(ci) => {
                let c = &app.connectors[ci];
                let name = c.config.name.clone();
                let detail = usage_detail(c, now);
                let mut right: Vec<Span<'static>> = Vec::new();
                let used = if c.limited.is_some_and(|at| at > now) {
                    Some(1.0)
                } else {
                    c.usage.top_window(now).map(|(_, w)| w.used)
                };
                if let Some(u) = used {
                    right.extend(gauge(u));
                    right.push(Span::raw(" "));
                }
                let room = inner_w.saturating_sub(wrap::width(&name) + 2 + spans_width(&right));
                right.push(Span::styled(wrap::truncate(&detail, room), theme::faint()));
                if !lines.is_empty() {
                    lines.push((Line::default(), None));
                }
                let head = vec![Span::styled(name, theme::faint().patch(theme::strong()))];
                lines.push((split(head, right, inner_w), None));
                if let Some(who) = c
                    .usage
                    .identity
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    // Owned by the drawn line, clipped to the available terminal width.
                    lines.push((
                        Line::styled(wrap::truncate(who, inner_w), theme::faint()),
                        None,
                    ));
                }
            }
            PickRow::Model(pick) => {
                let view = app.connector_view(&pick.connector);
                let on = current.as_ref().is_some_and(|c| {
                    c.connector == pick.connector
                        && view.is_some_and(|v| Offering::of(v).same(&c.model, &pick.model))
                });
                let mark = if on { "* " } else { "  " };
                // The conversation's connector's first nine: Alt and their digit pick them.
                let digit = (p.first.as_ref() == Some(&pick.connector))
                    .then_some(first_k)
                    .filter(|k| *k < 9)
                    .map(|k| format!("Alt+{}", k + 1));
                if p.first.as_ref() == Some(&pick.connector) {
                    first_k += 1;
                }
                // This model at its own limit, past the account's (its line says when all of it
                // is back): when it is back, on its row. It can still be picked.
                let back = app
                    .connectors
                    .iter()
                    .find(|c| c.config.id == pick.connector)
                    .and_then(|c| {
                        c.limited_for(&pick.model)
                            .filter(|&at| at > now && c.limited.is_none_or(|all| at > all))
                    })
                    .map(|at| texts::model_back_in().replace("{in}", &texts::duration(at - now)));
                // Faint only while the model is at its limit; its digit is a key, not a state.
                let style = if back.is_some() {
                    theme::faint()
                } else {
                    theme::text()
                };
                let back = back.or(digit).unwrap_or_default();
                let room = inner_w.saturating_sub(2 + wrap::width(&back) + 2);
                let label = wrap::truncate(&app.model_name(&pick), room);
                // What its provider says of it, faint after its name, in the room left.
                let about_room = room.saturating_sub(wrap::width(&label) + 2);
                let about = view
                    .and_then(|v| Offering::of(v).about(&pick.model))
                    .filter(|_| about_room > 3)
                    .map(|a| format!("  {}", wrap::truncate(&a, about_room)))
                    .unwrap_or_default();
                let sel = k == p.sel;
                // On the highlighted row, the mark takes the row's colors.
                let mark_style = if sel { theme::text() } else { theme::accent() };
                let left = vec![
                    Span::styled(mark, mark_style),
                    Span::styled(label, style),
                    Span::styled(about, theme::faint()),
                ];
                let right = vec![Span::styled(back, theme::faint())];
                lines.push((row(split(left, right, inner_w), sel, inner_w), Some(k)));
                k += 1;
            }
        }
    }
    let room = dialog(f, area, width, lines.len() + 2, texts::model());
    field(f, room.area, &p.filter, texts::picker_placeholder());
    (room.rect, list(f, &room, lines, p.sel))
}

fn palette<P: Port>(f: &mut Frame, area: Rect, app: &App<P>) -> Shown {
    let Some(Overlay::Palette(s)) = &app.overlay else {
        return Shown::default();
    };
    let width = 84;
    let inner_w = content_width(area, width);
    let entries = s.entries(&app.family_rows(), &app.actions(), &app.model_entries());
    // Each result: its lines, and whether it is the one highlighted.
    let mut lines: Vec<(Line<'static>, Option<usize>)> = Vec::new();
    let mut group = 0;
    for (k, e) in entries.iter().enumerate() {
        let sel = k == s.sel;
        match e {
            Entry::Action(a) => {
                if group != 1 {
                    label(&mut lines, texts::palette_actions());
                    group = 1;
                }
                let left = vec![Span::styled(a.words().into_owned(), theme::text())];
                // Ctrl+R reconnects while a card asks for it: the history shows no key then.
                let key = match a {
                    crate::app::Action::Recall if app.reconnectable().is_some() => "",
                    a => a.key(),
                };
                let right = vec![Span::styled(key.to_string(), theme::faint())];
                lines.push((row(split(left, right, inner_w), sel, inner_w), Some(k)));
            }
            // The model's speeds and its connector's other models, among the actions.
            Entry::Pick(_, words)
            | Entry::Speed(_, words)
            | Entry::Profile(_, words)
            | Entry::Preset(_, words)
            | Entry::Wake(_, words)
            | Entry::PauseWake(_, _, words)
            | Entry::Job(_, words)
            | Entry::Script(_, words)
            | Entry::Instance(_, words)
            | Entry::Rotation(_, words)
            | Entry::Room(_, words)
            | Entry::ImageOrder(_, words)
            | Entry::CommitModel(_, words)
            | Entry::Rules(_, words, _)
            | Entry::Optimize(_, words) => {
                if group != 1 {
                    label(&mut lines, texts::palette_actions());
                    group = 1;
                }
                let line = Line::styled(wrap::truncate(words, inner_w), theme::text());
                lines.push((row(line, sel, inner_w), Some(k)));
            }
            // The field's `/` commands, by their names and what they do.
            Entry::Slash(cmd, _) => {
                if group != 1 {
                    label(&mut lines, texts::palette_actions());
                    group = 1;
                }
                // Allocated: the command's name as typed, once per line drawn.
                let left = vec![Span::styled(format!("/{}", cmd.name()), theme::text())];
                let right = vec![Span::styled(cmd.about(), theme::faint())];
                lines.push((row(split(left, right, inner_w), sel, inner_w), Some(k)));
            }
            Entry::Conversation(m) => {
                if group != 2 {
                    label(&mut lines, texts::search_conversations());
                    group = 2;
                }
                let title = wrap::truncate(&items::title(m), inner_w);
                lines.push((
                    row(Line::styled(title, theme::text()), sel, inner_w),
                    Some(k),
                ));
            }
            Entry::Message(hit) => {
                if group != 3 {
                    label(&mut lines, texts::search_messages());
                    group = 3;
                }
                let line = snippet(&hit.snippet, &hit.found, inner_w);
                lines.push((row(line, sel, inner_w), Some(k)));
                let title = app
                    .meta(&hit.conversation)
                    .map(items::title)
                    .unwrap_or_default();
                let title = wrap::truncate(&title, inner_w.saturating_sub(2));
                lines.push((
                    row(
                        Line::styled(format!("  {title}"), theme::faint()),
                        sel,
                        inner_w,
                    ),
                    Some(k),
                ));
            }
        }
    }
    let asked = !s.query().is_empty() && s.sent == s.query() && s.found.is_some();
    if entries.is_empty() && asked {
        lines.push((Line::styled(texts::search_nothing(), theme::faint()), None));
    }
    if asked && s.found.as_ref().is_some_and(|f| f.partial) {
        lines.push((Line::default(), None));
        lines.push((Line::styled(texts::search_indexing(), theme::faint()), None));
    }
    let room = dialog(f, area, width, lines.len() + 2, texts::palette());
    field(f, room.area, &s.input, texts::palette_placeholder());
    (room.rect, list(f, &room, lines, s.sel))
}

/// An excerpt, the words `found` in it in bold, cut to `w` cells (a message found, a text the
/// history recalls).
pub(super) fn snippet(text: &str, found: &[std::ops::Range<usize>], w: usize) -> Line<'static> {
    let mut spans = Vec::new();
    let mut at = 0;
    // Copied: the ranges sorted, a few.
    let mut ranges = found.to_vec();
    ranges.sort_by_key(|r| r.start);
    for r in ranges {
        if r.start < at || r.end > text.len() || !text.is_char_boundary(r.start) {
            continue;
        }
        if !text.is_char_boundary(r.end) {
            continue;
        }
        spans.push(Span::styled(text[at..r.start].to_string(), theme::text()));
        spans.push(Span::styled(
            text[r.start..r.end].to_string(),
            theme::found(),
        ));
        at = r.end;
    }
    spans.push(Span::styled(text[at..].to_string(), theme::text()));
    // Cut to the width, styles kept.
    let mut out = Vec::new();
    let mut used = 0;
    for s in spans {
        let sw = wrap::width(&s.content);
        if used + sw <= w {
            used += sw;
            out.push(s);
        } else {
            let cut = wrap::truncate(&s.content, w - used);
            out.push(Span::styled(cut, s.style));
            break;
        }
    }
    Line::from(out)
}

/// The cells between a dialog's edge (or its surface's side) and its content.
fn pad_for(inner: u16) -> u16 {
    if inner > 30 { 3 } else { 1 }
}

/// The width a dialog of `width` cells gives its content on `area`.
pub fn content_width(area: Rect, width: u16) -> usize {
    let edge = u16::from(!theme::has_panels());
    let inner = width.min(area.width.saturating_sub(2)).max(10) - edge * 2;
    inner.saturating_sub(pad_for(inner) * 2) as usize
}
