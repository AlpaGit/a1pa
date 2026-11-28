//! The list of conversations, on a surface of its own: a1pa's name at its top, then the engine's
//! sections (the same as the window's and the phone's): the pinned, the projects with their
//! conversations set in under them, the conversations with no folder, then snoozed and settled,
//! folded (Enter on a section's or a project's row folds or unfolds it). Without any project, the
//! conversations by recency go under quiet date groups. The conversation shown has the
//! signature's bar and its title in bold; the row the keys move is highlighted while the list has
//! the focus; a conversation at work shows it, moving, at its row's end, and one whose coding agent
//! waits on the user says so there.

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Style;
use ratatui::text::{Line, Span};

use alpaa_engine::sections::{Section, Urgent};
use alpaa_engine::unseen::Unseen;

use super::{BAR, brand, highlighted, spinner};
use crate::app::{App, Focus};
use crate::items::{self, Family, Listed};
use crate::port::Port;
use crate::{texts, theme, wrap};

/// Cells between the surface's edge and its text.
const PAD: u16 = 2;
/// Cells a conversation is set in by, under its project.
const NEST: usize = 2;

enum Row {
    Group(&'static str),
    Gap,
    /// A family: its row in `App::listed`, the family (its box, moved from there), its title,
    /// and whether it is set in under a project.
    Conversation(usize, Box<Family>, String, bool),
    /// A section's heading: its row, its name, how many it holds, whether it is open.
    Section(usize, &'static str, usize, bool),
    /// A project: its row, its name, how many it holds, whether open, and folded, the mark of the
    /// most pressing of what it holds, with its style.
    Project(usize, String, usize, bool, Option<(String, Style)>),
    /// A project's "Show more": its row and its words.
    More(usize, String),
    /// The highlighted conversation's line under it (its card, in the window): its working
    /// copy's branch and pull request, its last activity.
    Info(String),
}

/// A folded project's mark: the most pressing of what it holds, as the rows say it (the
/// waiting mark in its color, the spinner, a word quietly).
fn project_mark<P: Port>(app: &App<P>, urgent: Urgent, frame: usize) -> (String, Style) {
    // Owned: the row keeps it for this drawing.
    match urgent {
        Urgent::Waiting => ("\u{25b3}".to_string(), theme::warning()),
        Urgent::Failed => (texts::unseen_failed_word().to_string(), theme::faint()),
        Urgent::Working => (
            spinner(if app.setup.still { 0 } else { frame }).to_string(),
            theme::faint(),
        ),
        Urgent::Unseen => (texts::unseen_finished_word().to_string(), theme::faint()),
    }
}

/// The highlighted conversation's line: its working copy's branch and pull request, then when it
/// was last active. Allocated: a few words, for this drawing.
fn info_of(meta: &alpaa_engine::conversations::Meta, now: i64) -> String {
    let mut parts: Vec<String> = Vec::new();
    if let Some(copy) = meta.in_copy() {
        parts.push(copy.branch.clone());
        if let Some(n) = copy.pr {
            parts.push(format!("#{n}"));
        }
    }
    parts.push(alpaa_engine::sections::said::row_time_sentence(
        meta.updated,
        now,
    ));
    parts.join(", ")
}

pub fn render<P: Port>(buf: &mut Buffer, area: Rect, app: &mut App<P>) {
    let surface = theme::sidebar();
    buf.set_style(area, surface);
    if area.width <= PAD * 2 + 4 || area.height < 3 {
        return;
    }
    let inner = Rect::new(
        area.x + PAD,
        area.y + 1,
        area.width - PAD * 2,
        area.height - 1,
    );
    buf.set_line(inner.x, inner.y, &brand::name(), inner.width);
    let body = Rect::new(
        inner.x,
        inner.y + 2,
        inner.width,
        inner.height.saturating_sub(3),
    );
    let listed = app.listed();
    // What calls the user in a track, risen to its row. Owned: the drawing writes into the app
    // while it reads them (a few ids).
    let risen: std::collections::HashSet<String> =
        app.risen().into_iter().map(str::to_string).collect();
    if listed.is_empty() {
        let line = Line::styled(texts::no_conversations(), theme::faint());
        let lines = wrap::wrap(&line.spans, body.width as usize, &[], &[]);
        super::draw_lines(buf, body, &lines);
        return;
    }
    let mut rows: Vec<Row> = Vec::new();
    let mut last: Option<&'static str> = None;
    // Rows still to come under the last section's heading; under a project, every one is set in.
    let (mut left, mut nested) = (0usize, false);
    for (k, l) in listed.into_iter().enumerate() {
        match l {
            Listed::Section {
                section,
                count,
                open,
            } => {
                if !rows.is_empty() {
                    rows.push(Row::Gap);
                }
                nested = false;
                left = if open && section != Section::Projects {
                    count
                } else {
                    0
                };
                rows.push(Row::Section(k, texts::section_label(section), count, open));
            }
            Listed::Project {
                name,
                count,
                open,
                urgent,
                ..
            } => {
                nested = true;
                // Folded: the most pressing of what it holds.
                let mark = urgent
                    .filter(|_| !open)
                    .map(|u| project_mark(app, u, app.frame()));
                rows.push(Row::Project(k, name, count, open, mark));
            }
            Listed::More { hidden, open, .. } => {
                rows.push(Row::More(k, texts::more_label(hidden, open)));
            }
            Listed::Family(f) => {
                let meta = app.family_meta(&f);
                if left > 0 || nested {
                    left = left.saturating_sub(1);
                } else {
                    // The stretch by recency, with no section above it: its date groups.
                    let g = items::group(meta.updated, app.today);
                    if last != Some(g) {
                        if !rows.is_empty() {
                            rows.push(Row::Gap);
                        }
                        rows.push(Row::Group(g));
                        last = Some(g);
                    }
                }
                let title = items::title(meta);
                let info = (app.focus == Focus::List && k == app.list_sel)
                    .then(|| info_of(meta, app.now_ms));
                rows.push(Row::Conversation(k, f, title, nested));
                rows.extend(info.map(Row::Info));
            }
        }
    }
    // The highlighted row stays in view, with its group label when it can.
    let h = body.height as usize;
    let sel_row = rows
        .iter()
        .position(|r| match r {
            Row::Conversation(k, ..)
            | Row::Section(k, ..)
            | Row::Project(k, ..)
            | Row::More(k, _) => *k == app.list_sel,
            _ => false,
        })
        .unwrap_or(0);
    // Its line under it stays in view with it.
    let below = matches!(rows.get(sel_row + 1), Some(Row::Info(_))) as usize;
    let offset = (sel_row + 1 + below).saturating_sub(h);
    let w = body.width as usize;
    let focused = app.focus == Focus::List;
    let frame = app.frame();
    for (k, row) in rows.iter().skip(offset).take(h).enumerate() {
        let y = body.y + k as u16;
        let line = match row {
            Row::Gap => continue,
            Row::Group(g) => Line::styled(wrap::truncate(g, w), theme::faint()),
            Row::Section(row, name, count, open) => {
                // Folded: how many it holds, after its name.
                let text = match open {
                    true => (*name).to_string(),
                    false => format!("{name} ({count})"),
                };
                let line = Line::styled(wrap::truncate(&text, w), theme::faint());
                if focused && *row == app.list_sel {
                    highlighted(line, w)
                } else {
                    line
                }
            }
            Row::Project(row, name, count, open, mark) => {
                // Its initial first, as the window's icon; at its end, how many it holds when
                // closed, then the mark of what it holds; a pinned one with nothing active,
                // quieter.
                let initial = alpaa_engine::project_icon::initial(name);
                // Allocated: a few characters each, for this drawing.
                let count_said = match !open && *count > 0 {
                    true => format!(" {count}"),
                    false => String::new(),
                };
                let (mark, mark_style) = match mark {
                    Some((m, style)) => (format!(" {m}"), *style),
                    None => (String::new(), theme::faint()),
                };
                let style = match *count == 0 {
                    true => theme::faint(),
                    false => theme::text(),
                };
                let lead = wrap::width(&initial) + 1;
                let end = wrap::width(&count_said) + wrap::width(&mark);
                let text = wrap::truncate(name, w.saturating_sub(lead + end));
                let fill = w.saturating_sub(lead + wrap::width(&text) + end);
                let line = Line::from(vec![
                    Span::styled(initial, theme::faint().patch(theme::strong())),
                    Span::raw(" "),
                    Span::styled(text, style),
                    Span::raw(" ".repeat(fill)),
                    Span::styled(count_said, theme::faint()),
                    Span::styled(mark, mark_style),
                ]);
                if focused && *row == app.list_sel {
                    highlighted(line, w)
                } else {
                    line
                }
            }
            Row::More(row, words) => {
                let line = Line::from(vec![
                    Span::raw(" ".repeat(NEST)),
                    Span::styled(
                        wrap::truncate(words, w.saturating_sub(NEST)),
                        theme::faint(),
                    ),
                ]);
                if focused && *row == app.list_sel {
                    highlighted(line, w)
                } else {
                    line
                }
            }
            Row::Info(words) => Line::from(vec![
                Span::raw(" ".repeat(NEST * 2)),
                Span::styled(
                    wrap::truncate(words, w.saturating_sub(NEST * 2)),
                    theme::faint(),
                ),
            ]),
            Row::Conversation(row, fam, title, nested) => {
                // A click opens the branch this row represents (shown, chosen last, or newest).
                // Owned: the row's click target keeps it.
                let opens = app.family_member(fam).clone();
                let meta = app.family_meta(fam);
                let meta_goal_waits = alpaa_engine::goal::waits_for_user(meta.goal.as_ref());
                let meta_question_waits = alpaa_engine::questions::waits_for_user(meta);
                let meta_updated = meta.updated;
                app.areas.rows.push((y, opens.clone()));
                let shown = app
                    .current
                    .as_ref()
                    .is_some_and(|c| fam.members.contains(c));
                let at_work = fam
                    .members
                    .iter()
                    .any(|m| app.threads.get(m).is_some_and(|t| t.at_work()));
                if shown {
                    // The bar at the surface's edge, beside the row: the signature's touch.
                    let bar = Line::styled(BAR, theme::signature());
                    buf.set_line(area.x, y, &bar, 1);
                }
                // Its coding agent waits on the user, or its goal is blocked on the user's
                // answer: said first, it is the user's to act.
                let asking = fam.members.iter().any(|m| app.approvals.contains_key(m))
                    // A failure the user acts on waits for the user too.
                    || fam
                        .members
                        .iter()
                        .any(|m| app.threads.get(m).is_some_and(|t| t.failure.is_some()))
                    || meta_goal_waits
                    || meta_question_waits
                    || fam.members.iter().any(|m| risen.contains(m));
                // At work, quiet as the window's asterisk: the accent is the focus's and the
                // main action's (AGENTS.md §4).
                let (mark, mark_style): (&'static str, _) = if asking {
                    ("△", theme::warning())
                } else if at_work {
                    (
                        spinner(if app.setup.still { 0 } else { frame }),
                        theme::faint(),
                    )
                } else {
                    // A turn of this row's active branch that ended while another conversation
                    // showed: said in a word, quietly (never in the error's color), until shown.
                    match app.seen.of(&opens) {
                        Some(Unseen::Failed) => (texts::unseen_failed_word(), theme::faint()),
                        Some(Unseen::Finished) => (texts::unseen_finished_word(), theme::faint()),
                        None => ("", theme::text()),
                    }
                };
                // No state: when it was last active, quietly, in its place (a few characters,
                // made for this drawing).
                let (mark, mark_style): (std::borrow::Cow<'static, str>, _) = match mark.is_empty()
                {
                    true => (
                        alpaa_engine::sections::said::row_time(meta_updated, app.now_ms).into(),
                        theme::faint(),
                    ),
                    false => (mark.into(), mark_style),
                };
                // The mark and the space before it.
                let mark_w = if mark.is_empty() {
                    0
                } else {
                    wrap::width(&mark) + 1
                };
                // Set in under its project.
                let indent = if *nested { NEST } else { 0 };
                let w = w.saturating_sub(indent);
                let text = wrap::truncate(title, w.saturating_sub(mark_w));
                let style = if shown {
                    theme::text().patch(theme::strong())
                } else {
                    theme::text()
                };
                let mut spans = vec![
                    Span::raw(" ".repeat(indent)),
                    Span::styled(text.clone(), style),
                ];
                if !mark.is_empty() {
                    let fill = w.saturating_sub(wrap::width(&text) + mark_w) + 1;
                    spans.push(Span::raw(" ".repeat(fill)));
                    spans.push(Span::styled(mark, mark_style));
                }
                let line = Line::from(spans);
                if focused && *row == app.list_sel {
                    highlighted(line, w + indent)
                } else {
                    line
                }
            }
        };
        buf.set_line(body.x, y, &line, body.width);
    }
}
