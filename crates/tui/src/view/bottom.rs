//! Under the thread: the messages waiting (a dock behind a quiet bar), the composer (a card with
//! the accent's bar: the text, then what the conversation runs on), and one status line saying
//! what the conversation does, with the key to know on its right. Every part keeps its place
//! whether a turn runs or not, so nothing moves when one starts or ends (AGENTS.md §3).

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::Style;
use ratatui::text::{Line, Span};

mod mention;
mod meta;

use super::{BAR, INSET, jobs, on_surface};
use crate::app::{App, Focus};
use crate::port::Port;
use crate::{texts, theme, wrap};

use meta::meta_line;
pub(crate) use meta::{gauge, usage_detail};

/// Queued messages shown at most; the others are counted.
const QUEUE: usize = 3;
/// From this height, the composer's card has a line of air above and below its text.
const AIRY: u16 = 20;

pub struct Bottom {
    queue: Vec<Line<'static>>,
    /// A line of air around the composer's text, and between the dock and the card.
    airy: bool,
    /// The composer's rows shown: byte ranges of its text.
    rows: Vec<(usize, usize)>,
    /// The cursor, as row among those shown and column.
    cursor: (usize, usize),
    /// The files joined to the draft, a line above the text (`files_line`).
    files: Option<Vec<Span<'static>>>,
}

impl Bottom {
    pub fn measure<P: Port>(app: &mut App<P>, width: usize, height: u16) -> Bottom {
        // One cell stays free after the text for the cursor.
        let cw = width.saturating_sub(INSET + 2 + 1).max(1);
        app.areas.composer_width = cw;
        let airy = height >= AIRY;
        let empty = crate::composer::Composer::default();
        let c = app.composer().unwrap_or(&empty);
        let all = c.rows(cw);
        let (row, col) = c.cursor_at(&all);
        // Under the thread: half the screen at most; the card's frame and a row of text always;
        // the queue gives way first, then the composer's other rows.
        let files = files_line(app, width.saturating_sub(INSET + 2));
        let frame = if airy { 5 } else { 3 } + usize::from(files.is_some());
        let budget = (height as usize / 2).max(frame + 1);
        let max = (height as usize / 3).max(3).min(budget - frame);
        let first_row = row
            .saturating_sub(max - 1)
            .min(all.len().saturating_sub(max));
        let rows: Vec<(usize, usize)> = all.iter().copied().skip(first_row).take(max).collect();
        let room = budget.saturating_sub(frame + rows.len().max(1));

        let queue_texts = app.queue();
        let total = queue_texts.len();
        // As many messages as fit (QUEUE at most), with a line counting the others: the count
        // stays when room runs short, the messages give way.
        let fit = room.saturating_sub(usize::from(airy && total > 0));
        let lines = |k: usize| k + usize::from(k < total);
        let shown_n = (0..=total.min(QUEUE))
            .rev()
            .find(|&k| lines(k) <= fit)
            .unwrap_or(0);
        let mut queue = Vec::new();
        let bar = Span::styled(BAR, theme::edge());
        let surface = theme::panel();
        // While a `/` command is typed, its list takes the queue's place: as many lines as fit,
        // the one chosen always among them.
        if let Some(list) = app.slash_list() {
            let sel = app.slash.sel.min(list.len() - 1);
            let fit = room.max(1).min(list.len());
            for (k, o) in list
                .iter()
                .enumerate()
                .skip(sel.saturating_sub(fit - 1))
                .take(fit)
            {
                // Allocated: the line's words, once per line drawn.
                let name = format!("/{}", o.name);
                // Where it comes from (a saved prompt, the CLI's name), at the line's end.
                let tag = alpaa_engine::slash::said::tag(&o.kind).unwrap_or("");
                let tag_w = if tag.is_empty() {
                    0
                } else {
                    tag.chars().count() + 2
                };
                let about = width.saturating_sub(INSET + 4 + name.chars().count() + tag_w);
                let style = if k == sel {
                    theme::selected()
                } else {
                    theme::text()
                };
                let mut spans = vec![
                    bar.clone(),
                    Span::raw(" ".repeat(INSET - 1)),
                    Span::styled(name, style),
                    Span::raw("  "),
                    Span::styled(wrap::truncate(&o.about, about), theme::faint()),
                ];
                if !tag.is_empty() {
                    spans.push(Span::raw("  "));
                    // Allocated: the line owns its words.
                    spans.push(Span::styled(tag.to_string(), theme::faint()));
                }
                queue.push(on_surface(Line::from(spans), width, surface));
            }
            return Bottom {
                queue,
                airy,
                rows,
                cursor: (row - first_row, col),
                files,
            };
        }
        // While an `@` is typed, the files and conversations it finds take the queue's place as
        // well.
        if let Some(found) = app.mention_list() {
            queue.extend(mention::lines(found, app.mention.sel, room, width));
            return Bottom {
                queue,
                airy,
                rows,
                cursor: (row - first_row, col),
                files,
            };
        }
        // The conversation's goal, first in the dock: what it is and where it stands.
        if let Some(line) = goal_line(app, width) {
            queue.push(on_surface(line, width, surface));
        }
        // A plan answered in Plan mode, and how to carry it out (`plus::plan`).
        if let Some(line) = plan_line(app, width) {
            queue.push(on_surface(line, width, surface));
        }
        // Who started it, then the children it started: what each does, in words (the palette
        // opens one, tidies, stops them).
        let (fresh_from, fresh_next) = fresh_lines(app, width);
        // A hard cutover on, said quietly (`alpaa_engine::cutover`).
        let cutover = alpaa_engine::cutover::reminder(app.cutover().cut)
            .map(|words| dock_line(words, theme::faint(), width));
        for line in
            [
                cutover,
                lineage_line(app, width),
                fresh_from,
                fresh_next,
                track_line(app, width),
                app.bench.windows.iter().any(|w| w.waiting).then(|| {
                    dock_line(alpaa_engine::bench::said::waiting(), theme::faint(), width)
                }),
                app.room_members_line()
                    .map(|words| dock_line(&words, theme::faint(), width)),
            ]
            .into_iter()
            .flatten()
        {
            queue.push(on_surface(line, width, surface));
        }
        // Its wake-ups, one quiet line each (the palette stops one).
        if let Some(m) = app.current.as_deref().and_then(|id| app.meta(id)) {
            for w in &m.wakes {
                let words = alpaa_engine::wake::said::line(w, alpaa_engine::wake::said::moment);
                queue.push(on_surface(
                    dock_line(&words, theme::faint(), width),
                    width,
                    surface,
                ));
            }
        }
        // Its background work, one quiet line each, more counted; the output the palette opened
        // beneath its line (`jobs`).
        for line in jobs::lines(app, width) {
            queue.push(on_surface(line, width, surface));
        }
        for text in queue_texts.iter().take(shown_n) {
            let first = text
                .lines()
                .map(str::trim)
                .find(|l| !l.is_empty())
                .unwrap_or("");
            let shown = wrap::truncate(first, width.saturating_sub(INSET + 4));
            queue.push(on_surface(
                Line::from(vec![
                    bar.clone(),
                    Span::raw(" ".repeat(INSET - 1)),
                    Span::styled("› ", theme::faint()),
                    Span::styled(shown, theme::faint()),
                ]),
                width,
                surface,
            ));
        }
        if total > shown_n && lines(shown_n) <= fit {
            let more = texts::more_queued().replace("{n}", &(total - shown_n).to_string());
            queue.push(on_surface(
                Line::from(vec![
                    bar.clone(),
                    Span::raw(" ".repeat(INSET + 1)),
                    Span::styled(more, theme::faint()),
                ]),
                width,
                surface,
            ));
        }
        Bottom {
            queue,
            airy,
            rows,
            cursor: (row - first_row, col),
            files,
        }
    }

    fn gap(&self) -> usize {
        usize::from(self.airy && !self.queue.is_empty())
    }

    pub fn height(&self) -> u16 {
        let air = if self.airy { 2 } else { 0 };
        // Files, text, air, what it runs on, the card's edge, the status line.
        let files = usize::from(self.files.is_some());
        (self.queue.len() + self.gap() + files + self.rows.len().max(1) + air + 3) as u16
    }

    /// Draws the composer's card; answers where its model's name is (a click opens its panel).
    pub fn render<P: Port>(&self, f: &mut Frame, area: Rect, app: &App<P>) -> Rect {
        let width = area.width as usize;
        let mut y = area.y;
        let buf = f.buffer_mut();
        for line in &self.queue {
            buf.set_line(area.x, y, line, area.width);
            y += 1;
        }
        y += self.gap() as u16;
        let focused = app.focus == Focus::Composer && app.overlay.is_none();
        // The accent, not the signature: the bar sits in the column of a failure card's.
        let bar = if focused {
            theme::accent()
        } else {
            theme::edge()
        };
        let surface = theme::panel();
        let row = |spans: Vec<Span<'static>>| {
            let mut all = vec![Span::styled(BAR, bar), Span::raw(" ".repeat(INSET - 1))];
            all.extend(spans);
            on_surface(Line::from(all), width, surface)
        };
        if self.airy {
            buf.set_line(area.x, y, &row(Vec::new()), area.width);
            y += 1;
        }
        if let Some(files) = &self.files {
            // Copied: the line is drawn from the spans measured with it.
            buf.set_line(area.x, y, &row(files.clone()), area.width);
            y += 1;
        }
        let text_y = y;
        let text = app.composer().map(|c| c.text.as_str()).unwrap_or("");
        let room = app.in_room();
        if text.is_empty() {
            // A room's field says how to speak to its members.
            let hint = match room {
                true => alpaa_engine::rooms::said::room_hint(),
                false => texts::composer_placeholder(),
            };
            let line = row(vec![Span::styled(hint, theme::faint())]);
            buf.set_line(area.x, y, &line, area.width);
            y += 1;
        } else {
            for &(s, e) in &self.rows {
                let line = row(vec![Span::styled(text[s..e].to_string(), theme::text())]);
                buf.set_line(area.x, y, &line, area.width);
                y += 1;
            }
        }
        if self.airy {
            buf.set_line(area.x, y, &row(Vec::new()), area.width);
            y += 1;
        }
        // A room has no model, account nor mode: its row stays, empty, for the card's height.
        let (meta, model_w) = match room {
            true => (Vec::new(), 0),
            false => meta_line(app, width.saturating_sub(INSET + 2)),
        };
        buf.set_line(area.x, y, &row(meta), area.width);
        let model_at = Rect::new(area.x + INSET as u16, y, model_w as u16, 1);
        y += 1;
        // The card's edge: the bar ends, the surface's lower half closes it.
        let mut edge = vec![Span::styled("╹", bar)];
        if let Some(bg) = surface.bg {
            edge.push(Span::styled(
                "▀".repeat(width.saturating_sub(1)),
                Style::new().fg(bg),
            ));
        }
        buf.set_line(area.x, y, &Line::from(edge), area.width);
        if focused {
            let (r, c) = self.cursor;
            let x = area.x + (INSET + c) as u16;
            f.set_cursor_position((x.min(area.x + area.width - 1), text_y + r as u16));
        }
        let status_y = area.y + area.height - 1;
        let line = super::status::status_line(app, width);
        f.buffer_mut().set_line(area.x, status_y, &line, area.width);
        model_at
    }
}

/// A line of the dock, its words cut to the width.
fn dock_line(words: &str, style: ratatui::style::Style, width: usize) -> Line<'static> {
    let room = width.saturating_sub(INSET + 1);
    Line::from(vec![
        Span::styled(BAR, theme::edge()),
        Span::raw(" ".repeat(INSET - 1)),
        Span::styled(wrap::truncate(words, room), style),
    ])
}

/// A child's line: the conversation that started it.
fn lineage_line<P: Port>(app: &App<P>, width: usize) -> Option<Line<'static>> {
    use alpaa_engine::subchats::said;
    let by = app.launched_by()?;
    let title = match by.title.trim() {
        "" => said::subchat_untitled().to_string(),
        t => alpaa_engine::words::plain(t),
    };
    let words = said::subchat_started_by().replace("{title}", &title);
    Some(dock_line(&words, theme::faint(), width))
}

/// A fresh start's lines: the conversation the one shown carries on from, the one that carries
/// it on (the palette opens each).
fn fresh_lines<P: Port>(
    app: &App<P>,
    width: usize,
) -> (Option<Line<'static>>, Option<Line<'static>>) {
    use alpaa_engine::fresh::said;
    let line = |words: &str, m: &alpaa_engine::conversations::Meta| {
        // Allocated: the line's words (the title made plain), once per drawing.
        let title = match m.title.trim() {
            "" => said::fresh_untitled().to_string(),
            t => alpaa_engine::words::plain(t),
        };
        dock_line(&words.replace("{title}", &title), theme::faint(), width)
    };
    let (from, next) = app.fresh_links();
    (
        from.map(|m| line(said::fresh_from(), m)),
        next.map(|m| line(said::fresh_next(), m)),
    )
}

/// The track's line: the children of the conversation and its CLI's own subagents, what they do,
/// in words ("2 au travail, 1 attend"), as the window's button says it.
fn track_line<P: Port>(app: &App<P>, width: usize) -> Option<Line<'static>> {
    use alpaa_engine::subchats::track;
    let id = app.current.as_deref()?;
    // Allocated: the states, a few at most, once per drawing.
    let states: Vec<track::State> = app.track_of(id).into_iter().map(|(_, s)| s).collect();
    let limits = app
        .subagent_limits
        .as_ref()
        .filter(|(target, _)| target == id)
        .and_then(|(_, status)| alpaa_engine::subchats::limits::said::line(*status));
    let words =
        limits.or_else(|| track::agents::line(track::line(&states), &app.agents_shown(id)))?;
    Some(dock_line(&words, theme::text(), width))
}

/// A plan answered in Plan mode: it is ready, and the palette's first action carries it out.
fn plan_line<P: Port>(app: &App<P>, width: usize) -> Option<Line<'static>> {
    use alpaa_engine::plus::{plan_ready, plan_run};
    if !app.plan_offered() {
        return None;
    }
    let ready = plan_ready();
    // The palette opens on it, first: Ctrl+K, then Enter.
    // Allocated: the keys' words, once per drawing while the plan waits.
    let keys = format!("Ctrl+K, {}", texts::key_enter());
    let room =
        width.saturating_sub(INSET + 1 + ready.chars().count() + 3 + keys.chars().count() + 1);
    // Allocated: the line's spans and its cut words, once per drawing while the plan waits.
    let mut spans = vec![
        Span::styled(BAR, theme::edge()),
        Span::raw(" ".repeat(INSET - 1)),
        Span::styled(ready, theme::text()),
        Span::raw("   "),
    ];
    spans.extend(super::hint(&keys, &wrap::truncate(plan_run(), room)));
    Some(Line::from(spans))
}

/// The goal's line: its name, the objective's first line, and its state on the right.
fn goal_line<P: Port>(app: &App<P>, width: usize) -> Option<Line<'static>> {
    use alpaa_engine::goal::said;
    let id = app.current.as_deref()?;
    let goal = app.meta(id)?.goal.as_ref()?;
    let turn = app.threads.get(id).and_then(|t| t.turn.as_ref());
    let shown = said::shown(goal, turn, app.approvals_waiting() > 0);
    let state = said::line_state(goal, shown, said::clock);
    let name = said::goal_title();
    let first = goal
        .text
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or("");
    let room = width.saturating_sub(INSET + 4 + name.chars().count());
    let state_w = state.chars().count();
    let text_w = room.saturating_sub(if state_w > 0 { state_w + 2 } else { 0 });
    let text = wrap::truncate(first, text_w);
    let pad = room.saturating_sub(text.chars().count() + state_w);
    let mut spans = vec![
        Span::styled(BAR, theme::edge()),
        Span::raw(" ".repeat(INSET - 1)),
        Span::styled(name, theme::faint()),
        Span::raw(" "),
        Span::styled(text, theme::text()),
    ];
    if state_w > 0 {
        spans.push(Span::raw(" ".repeat(pad.max(2))));
        spans.push(Span::styled(state, theme::faint()));
    }
    Some(Line::from(spans))
}

/// The files joined to the draft, at the top of the composer's card: their names, those being
/// added, and a line when one could not be. None: none.
fn files_line<P: Port>(app: &App<P>, width: usize) -> Option<Vec<Span<'static>>> {
    let files = app.files();
    let joining = app.joining_shown();
    let failed = app.join_failed.is_some() && app.join_failed == app.current;
    if files.is_empty() && joining == 0 && !failed {
        return None;
    }
    // Allocated: the line's text, measured once per frame for the card.
    // A piece of a file is named by its path (`src/main.rs:12-18`): its end is shown.
    let mut names: Vec<&str> = files
        .iter()
        .map(|f| f.name.rsplit('/').next().unwrap_or(&f.name))
        .collect();
    if joining > 0 {
        names.push(texts::files_adding());
    }
    let label = format!("{} ", texts::files_joined());
    let mut spans = vec![Span::styled(label.clone(), theme::faint())];
    let mut room = width.saturating_sub(wrap::width(&label));
    // After the names: a file that could not be joined, or a send that waits for them.
    let said = if failed {
        Some((texts::files_failed(), theme::warning()))
    } else if app.sends_after_files() {
        Some((texts::files_send_after(), theme::faint()))
    } else {
        None
    };
    // Allocated: the sentence with its gap, measured and drawn.
    let said = said.map(|(text, style)| (format!("  {text}"), style));
    if let Some((text, _)) = &said {
        room = room.saturating_sub(wrap::width(text));
    }
    spans.push(Span::styled(
        wrap::truncate(&names.join(", "), room),
        theme::text(),
    ));
    if let Some((text, style)) = said {
        spans.push(Span::styled(text, style));
    }
    Some(spans)
}
