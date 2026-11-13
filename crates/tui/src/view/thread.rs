//! The conversation: its messages as lines, scrolled by whole lines. At the end it follows what
//! comes; scrolled up, it holds the line the user reads, whatever arrives above or below
//! (AGENTS.md §3: nothing moves under the reader). The reply being written shows whole words
//! only, never half-formed Markdown.
//!
//! A message of the user's rises on a surface with the accent's bar; the replies' text lines up
//! with its text, a few cells in; what steps back (memory looked up, a thought, a switch) is one
//! quiet line with its mark; a failure and an approval are cards at the end.

mod blocks;
mod cache;
mod select;
mod tail;
pub(super) mod written;

use std::sync::Arc;

use alpaa_engine::{Failure, FailureKind, TurnState};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};

use super::{INSET, brand, links};
use crate::app::{App, Scroll, Thread};
use crate::items::Item;
use crate::markdown::Links;
use crate::port::Port;
use crate::{texts, theme, wrap};
pub use cache::Cache;
use cache::{Around, quiet_linked};
use tail::{Ends, elsewhere_lines, ends, notes_of, turn_lines};

/// The finished turns of conversation `id` folded (the setting "Thread"), unless every step
/// shows (`unfolded`, Ctrl+O): from the first turn seen at work while it shows on, every turn
/// stays whole until it shows again (`App::fold_whole`); a message a search brings is in view,
/// its turn whole.
fn folds_of<P: Port>(app: &mut App<P>, id: &str, unfolded: bool) -> Vec<alpaa_engine::fold::Fold> {
    use alpaa_engine::fold::{self, Part, ThreadView};
    let Some(t) = app.threads.get(id) else {
        return Vec::new();
    };
    let at_work = matches!(
        t.turn,
        Some(TurnState::Running | TurnState::Settling | TurnState::Waiting { .. })
    );
    if app.thread_view != ThreadView::Turns && !at_work {
        return Vec::new();
    }
    // Built per drawing in the folded view, or while a turn works: a tag per item, the
    // engine's rule.
    let parts: Vec<(u64, Part)> = t
        .items
        .iter()
        .map(|i| {
            let part = match i {
                Item::User { .. } => Part::Opens,
                Item::Agent { .. } => Part::Reply,
                Item::Steps { .. } => Part::Other,
                Item::Other { kind, text, .. } => fold::part(*kind, text),
            };
            (i.first(), part)
        })
        .collect();
    let mine = app
        .fold_whole
        .as_ref()
        .filter(|(k, _)| k == id)
        .map(|(_, f)| *f);
    if at_work {
        let opener = t.began.as_ref().and_then(|b| b.opener).or_else(|| {
            parts
                .iter()
                .rev()
                .find(|(_, p)| *p == Part::Opens)
                .map(|(f, _)| *f)
        });
        let whole = fold::whole_from(mine, opener);
        if whole != mine {
            // Owned: kept past this drawing, a conversation's id, once per turn seen at work.
            app.fold_whole = whole.map(|f| (id.to_string(), f));
        }
    }
    if app.thread_view != ThreadView::Turns || unfolded {
        return Vec::new();
    }
    let whole = app
        .fold_whole
        .as_ref()
        .filter(|(k, _)| k == id)
        .map(|(_, f)| *f);
    let mut folds = fold::folds(&parts, whole);
    // The message a search brings shows, its turn whole.
    if let Some(at) = t.reveal {
        folds.retain(|f| fold::hiding(std::slice::from_ref(f), at).is_none());
    }
    folds
}

/// The links of what has none.
static NO_LINKS: Links = Links {
    urls: Vec::new(),
    places: Vec::new(),
    cuts: Vec::new(),
    leads: Vec::new(),
    tabs: Vec::new(),
};

/// What a piece of the thread is: an item (by its first message), or a line about the thread;
/// its lines and their links.
type Piece<'a> = (Option<u64>, &'a [Line<'static>], &'a Links);

pub fn render<P: Port>(buf: &mut Buffer, area: Rect, app: &mut App<P>, cache: &mut Cache) {
    if app.other_build.is_some() {
        brand::centered(
            buf,
            area,
            wrap::wrap_plain(
                texts::other_build(),
                theme::faint(),
                64.min(area.width as usize),
                &[],
                &[],
            ),
        );
        return;
    }
    let Some(id) = app.current.clone() else {
        return;
    };
    // The end asked for under a window around a far message ("Go to bottom", a message sent):
    // the end loads again.
    if app
        .threads
        .get(&id)
        .is_some_and(|t| t.detached() && t.scroll.follow)
    {
        app.back_to_end(&id);
    }
    let width = area.width as usize;
    let window = app.threads.get(&id).map_or(0, |t| t.window);
    cache.reset_for(&id, width, window);
    let no_connector = app.connectors.is_empty();
    let Ends {
        failure,
        approval,
        decisions,
        queued,
    } = ends(app, &id, width);
    // Cloned: the changes are placed once the thread is borrowed, a dozen bytes each.
    let turned = app
        .meta(&id)
        .map(|m| m.smart.turned.clone())
        .unwrap_or_default();
    // Laid out before the list and the threads are borrowed apart below.
    let steps_open = app.steps_open;
    let folds = folds_of(app, &id, steps_open);
    // The list and the threads apart: the folders are read while the thread is drawn.
    let folders = app
        .list
        .iter()
        .find(|m| m.id == id)
        .map_or(&[][..], |m| &m.folders[..]);
    let unfolded = app.steps_open;
    // The waiting line's clock and step, and whether links open, read before the thread is
    // borrowed.
    let (now_ms, frame, still) = (app.now_ms, app.frame(), app.setup.still);
    // Under a dialog, links stay text: a piece drawn at its width would print over the dialog.
    let links_open = app.setup.links && app.overlay.is_none();
    // A selection with the button held keeps the thread where it was drawn last.
    let (selection, held_top) = (app.selection, app.areas.thread_top);
    let Some(t) = app.threads.get_mut(&id) else {
        return;
    };
    // A window around a far message: what is being written is past it, a quiet line says what
    // follows; the cards of the end (what waits now) come after that line.
    let (detached, held) = (t.detached(), t.held());
    let (live, live_links) = match detached {
        true => (Vec::new(), Links::default()),
        false => cache.live(t, width),
    };
    let clock = (now_ms, frame, still);
    let (thinking, thinking_links) =
        turn_lines(t, &id, live.is_empty(), approval.is_some(), clock, width);
    let elsewhere = elsewhere_lines(t, queued, width);
    let nothing_yet = t.items.is_empty() && live.is_empty() && thinking.is_empty();
    if nothing_yet && elsewhere.is_empty() && failure.is_none() && approval.is_none() {
        if t.count == Some(0) {
            brand::empty_state(buf, area, no_connector, app.found.as_deref());
        }
        // Not opened yet: a local read, at once; nothing to wait for on screen.
        return;
    }
    let last_reply = t.items.iter().rev().find_map(|i| match i {
        Item::Agent { first, .. } => Some(*first),
        _ => None,
    });
    let around = Around {
        roots: &t.roots,
        folders,
        data: app.port.data(),
        unfolded,
        // Under a window, its last reply's turn may go on past it.
        over: matches!(t.turn, None | Some(TurnState::Idle)) && !detached,
        begans: &t.begans,
        last_reply,
        edge: last_reply.filter(|_| detached),
    };
    for item in &t.items {
        cache.item(item, &around, width);
    }
    let notes = notes_of(t, &turned, width);

    // The line in place of a finished turn's details, folded: drawn once per drawing that folds
    // a turn, shared by each.
    let fold_line = if folds.is_empty() {
        (Vec::new(), Links::default())
    } else {
        quiet_linked(
            "◇",
            &format!("{} (Ctrl+O)", alpaa_engine::fold::turn_details()),
            width,
        )
    };
    // None opened one by one: Ctrl+O shows every turn whole, as it unfolds every step.
    let none_open = std::collections::HashSet::new();
    let mut pieces: Vec<Piece<'_>> = Vec::new();
    let mut noted = 0;
    for item in &t.items {
        while let Some((at, (lines, links))) = notes.get(noted)
            && item.first() >= *at
        {
            pieces.push((None, lines, links));
            noted += 1;
        }
        match alpaa_engine::fold::place(&folds, &none_open, item.first()) {
            alpaa_engine::fold::Place::Hidden => {}
            alpaa_engine::fold::Place::Line { .. } => {
                pieces.push((Some(item.first()), &fold_line.0, &fold_line.1));
            }
            alpaa_engine::fold::Place::Shown => {
                if let Some((_, lines, links)) = cache.items.get(&item.first()) {
                    pieces.push((Some(item.first()), lines, links));
                }
            }
        }
    }
    for (_, (lines, links)) in &notes[noted..] {
        pieces.push((None, lines, links));
    }
    // Under a window: how many messages follow it, before what waits now. Allocated: one line,
    // drawn under a window only.
    let newer = match t.loaded_to {
        Some(to) => {
            let n = t.count.unwrap_or(to).saturating_sub(to);
            quiet_linked("◇", &texts::newer_below(n), width)
        }
        None => (Vec::new(), Links::default()),
    };
    // The agent's own list in the turn at work, under what it writes.
    let todos = if t.turn.is_some() { &t.todos[..] } else { &[] };
    let todo_lines = super::todos::lines(todos, unfolded, width);
    for (extra, links) in [
        (&newer.0, &newer.1),
        (&live, &live_links),
        (&thinking, &thinking_links),
        (&todo_lines, &NO_LINKS),
        (&elsewhere, &NO_LINKS),
    ] {
        if !extra.is_empty() {
            pieces.push((None, extra, links));
        }
    }
    // A card's lines of air, and what only decorates it, are no part of a copy.
    if let Some((lines, links)) = &failure {
        pieces.push((None, lines, links));
    }
    if let Some(asked) = &approval {
        pieces.push((None, &asked.lines, &asked.links));
    }
    if let Some((lines, links)) = &decisions {
        pieces.push((None, lines, links));
    }

    let mut starts = Vec::with_capacity(pieces.len());
    let mut total = 0usize;
    for (k, (_, lines, _)) in pieces.iter().enumerate() {
        if k > 0 {
            total += 1;
        }
        starts.push(total);
        total += lines.len();
    }
    let h = area.height as usize;
    // The selection's ends among the lines drawn now (anchored to their pieces).
    let ends = selection.map(|s| select::ends(&s, &pieces, &starts));
    let top = match selection {
        // The button held, or just let go and copied now: nothing moves under the selection
        // (AGENTS.md §3).
        Some(s) if s.held || s.copy => held_top.min(total.saturating_sub(1)),
        _ => place(
            &mut t.scroll,
            &mut t.reveal,
            (t.loaded_from, held),
            &pieces,
            &starts,
            total,
            h,
        ),
    };

    // Where "Go to bottom" shows, if it does: no link runs under it.
    let pill_w = wrap::width(texts::jump_to_bottom()) as u16 + 2;
    let pill_at = (!t.scroll.follow && pill_w < area.width).then(|| area.right() - pill_w);
    // Where the links are on screen, for a click (owned: kept for the next input).
    let mut spots: Vec<(Rect, Arc<str>)> = Vec::new();
    // Each row's piece and line, for the next selection (a buffer kept from frame to frame).
    app.areas.thread_rows.clear();
    app.areas.thread_rows.resize(h, (None, 0));
    let mut selection_shown = false;
    // Lines [top, top + h), piece by piece; a link opens where the terminal can.
    for (k, (key, lines, links)) in pieces.iter().enumerate() {
        let start = starts[k];
        for (j, line) in lines.iter().enumerate() {
            let at = start + j;
            if at >= top + h {
                break;
            }
            if at >= top {
                let y = area.y + (at - top) as u16;
                buf.set_line(area.x, y, line, area.width);
                app.areas.thread_rows[at - top] = (*key, j);
                // The selection, before the links: a link's run is cut where it starts or ends.
                // Shown where it is copied from: past the line's decoration.
                if let Some((c0, c1)) = ends.and_then(|e| select::cells(e, at, area.width))
                    && let Some(lead) = select::lead(links, j)
                    && let c0 = c0.max(lead)
                    && c0 < c1
                {
                    selection_shown = true;
                    let cells = Rect::new(area.x + c0, y, c1 - c0, 1);
                    buf.set_style(cells, theme::selected());
                }
                if !links.places.is_empty() {
                    // The reply being written has no key: one out of any message's reach.
                    let key = key.unwrap_or(links::LIVE_KEY);
                    let right = match pill_at {
                        Some(x) if y + 1 == area.bottom() => x,
                        _ => area.right(),
                    };
                    let found = links::paint(buf, (area.x, y, right), links, (j, key), links_open);
                    // Shared: each target, for the click that may come.
                    spots.extend(found.into_iter().map(|(r, url)| (r, Arc::clone(url))));
                }
            }
        }
    }
    app.areas.links = spots;
    // Kept apart for the palette, the same targets shared again: a dialog drawn over the
    // thread takes `links` for its own. Its buffer reused from frame to frame.
    app.areas.thread_links.clone_from(&app.areas.links);
    app.areas.thread_top = top;
    app.areas.selection_shown = selection_shown;
    // Released (or asked again): its text, as the screen shows it, goes to the clipboard (none:
    // nothing is copied). A view that followed the end stays where the selection was made.
    if let Some(s) = app.selection.as_mut().filter(|s| s.copy) {
        s.copy = false;
        let text = ends.map(|e| select::text(e, &pieces, &starts, area.width));
        app.copied = text.filter(|t| !t.is_empty());
        if t.scroll.follow
            && let Some(k) = starts.partition_point(|s| *s <= top).checked_sub(1)
            && let Some((Some(first), ..)) = pieces.get(k)
        {
            t.scroll.follow = false;
            t.scroll.anchor = Some((*first, top - starts[k]));
        }
    }
    let follow = t.scroll.follow;
    let near_top = top < h && t.loaded_from > 0 && !t.loading_older && !t.roots.is_empty();
    // A window's end within a screen of the bottom: its next page loads.
    let near_end = detached && t.asked.is_none() && top + 2 * h >= total;
    // The approval's answers, where they show: for the mouse.
    if let Some(asked) = &approval
        && let Some(start) = starts.last()
    {
        // Each answer's line in the thread, and on screen if it shows (else out of reach).
        app.areas.answers = asked
            .answers
            .iter()
            .map(|&(line, x, w)| {
                let at = start + line;
                if at >= top && at < top + h {
                    Rect::new(area.x + x as u16, area.y + (at - top) as u16, w as u16, 1)
                } else {
                    Rect::default()
                }
            })
            .collect();
    }
    if !follow {
        let pill = texts::jump_to_bottom();
        let pw = wrap::width(pill) as u16 + 2;
        if pw < area.width {
            let line = Line::styled(format!(" {pill} "), theme::element().patch(theme::faint()));
            buf.set_line(
                area.x + area.width - pw,
                area.y + area.height - 1,
                &line,
                pw,
            );
        }
    }
    if near_top {
        app.load_older();
    }
    if near_end {
        app.load_newer();
    }
}

/// The first line to show, and where the thread now stands: following the end, or held on the
/// line the user reads (always, under a window around a far message: its end is not the
/// conversation's).
fn place(
    s: &mut Scroll,
    reveal: &mut Option<u64>,
    (loaded_from, detached): (u64, bool),
    pieces: &[Piece<'_>],
    starts: &[usize],
    total: usize,
    h: usize,
) -> usize {
    // The end: the last line at the bottom; or, for a turn sent from here, its message at the
    // top (a line of air above) while what follows it fits, the screen empty below it.
    let turn_top = s.turn.and_then(|turn| {
        pieces
            .iter()
            .position(|(k, ..)| k.is_some_and(|k| k >= turn))
            .map(|p| starts[p].saturating_sub(1))
    });
    let max_top = total.saturating_sub(h).max(turn_top.unwrap_or(0));
    let anchored = s.anchor.and_then(|(key, off)| {
        pieces
            .iter()
            .position(|(k, ..)| *k == Some(key))
            .map(|p| starts[p] + off)
    });
    let mut top = match (s.follow, anchored) {
        (false, Some(at)) => at,
        _ => max_top,
    };
    // A search hit: its message at the top, a line of air above it.
    if let Some(index) = *reveal
        && index >= loaded_from
        && let Some(p) = pieces
            .iter()
            .rposition(|(k, ..)| k.is_some_and(|k| k <= index))
    {
        top = starts[p].saturating_sub(1);
        *reveal = None;
        s.follow = false;
    }
    // A gesture moves from what is on screen, never past the end.
    top = (top as isize)
        .saturating_add(s.delta)
        .clamp(0, max_top as isize) as usize;
    s.delta = 0;
    s.follow = !detached && top >= max_top;
    s.anchor = if s.follow {
        None
    } else {
        // The keyed piece at or before the top line.
        let p = starts.iter().rposition(|&st| st <= top).unwrap_or(0);
        (0..=p)
            .rev()
            .find_map(|q| pieces[q].0.map(|key| (key, top - starts[q])))
    };
    if s.anchor.is_none() {
        s.follow = !detached && top >= max_top;
    }
    top
}

/// The failure to show: a passing one only once the engine stopped retrying it, none while a
/// call runs.
fn shown_failure(t: &Thread) -> Option<&Failure> {
    let f = t.failure.as_ref()?;
    let retrying = matches!(t.turn, Some(TurnState::Waiting { .. }));
    let shown = match f.kind {
        FailureKind::Limit | FailureKind::Down | FailureKind::Unknown => !retrying,
        _ => true,
    };
    (shown && !matches!(t.turn, Some(TurnState::Running))).then_some(f)
}

/// While the model thinks: its latest thought, on one quiet line behind a quiet bar.
fn thought_line(thinking: &str, width: usize) -> Vec<Line<'static>> {
    let Some(last) = thinking
        .lines()
        .rev()
        .map(str::trim)
        .find(|l| !l.is_empty())
    else {
        return Vec::new();
    };
    let label = format!("{} ", texts::thought_label());
    let room = width.saturating_sub(INSET + 2 + wrap::width(&label));
    vec![Line::from(vec![
        Span::raw(" ".repeat(INSET)),
        Span::styled("│ ", theme::edge()),
        Span::styled(label, theme::faint()),
        Span::styled(
            wrap::truncate(last, room),
            theme::faint().patch(theme::italic()),
        ),
    ])]
}
