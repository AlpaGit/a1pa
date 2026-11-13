//! The scripts' dialog (`alpaa_engine::scripts`), as the window's git panel shows them: the
//! folder they run in, then each script (its name, "service" for a service, where it stands; a
//! failure in the alert's color), the row the keys move highlighted; under them, the end of the
//! highlighted one's output, and the keys. A list longer than the screen scrolls with the
//! highlighted row: the head and the foot stay.

use alpaa_engine::scripts::said;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};

use super::highlighted;
use super::overlay::{Shown, content_width, dialog};
use crate::app::{App, ScriptsDialog};
use crate::port::Port;
use crate::{texts, theme, wrap};

const WIDTH: u16 = 76;
/// Rows a dialog spends around its lines: its title and margins.
const CHROME: usize = 4;
/// The lines of an output shown: its end.
const TAIL_LINES: usize = 8;

pub fn scripts<P: Port>(f: &mut Frame, area: Rect, app: &App<P>, d: &ScriptsDialog) -> Shown {
    let cw = content_width(area, WIDTH);
    // The head, the rows and the foot, apart: the rows scroll between the two. Allocated for
    // this drawing, as every dialog's lines are.
    let mut head: Vec<Line<'static>> = Vec::new();
    let mut rows: Vec<Line<'static>> = Vec::new();
    let mut foot: Vec<Line<'static>> = Vec::new();
    let quiet = |out: &mut Vec<Line<'static>>, text: &str| {
        out.extend(wrap::wrap_plain(text, theme::faint(), cw, &[], &[]));
    };
    let scripts = app.declared();
    match app.scripts_shown() {
        None => quiet(&mut rows, said::reading()),
        Some(Err(why)) => quiet(&mut rows, &said::unoffered(why)),
        Some(Ok(listed)) => {
            let root = listed.root.to_string_lossy();
            head.push(Line::styled(
                wrap::truncate_start(&root, cw),
                theme::faint(),
            ));
            head.push(Line::raw(""));
            if listed.scripts.is_empty() {
                quiet(&mut rows, said::none());
            }
        }
    }
    let name_w = scripts
        .iter()
        .map(|s| {
            wrap::width(&s.name)
                + if s.service {
                    2 + wrap::width(said::service())
                } else {
                    0
                }
        })
        .max()
        .unwrap_or(0)
        + 2;
    for (k, s) in scripts.iter().enumerate() {
        let run = app.script_run(&s.name);
        let state = run.map(said::state).unwrap_or_default();
        let style = match run.is_some_and(|r| r.state.failed()) {
            true => theme::alert(),
            false => theme::faint(),
        };
        let mut used = wrap::width(&s.name);
        // Allocated: the row's spans (its name copied, its padding), a few per drawing.
        let mut spans = vec![Span::raw("  "), Span::styled(s.name.clone(), theme::text())];
        if s.service {
            // Allocated: the word set apart, once per service drawn.
            spans.push(Span::styled(
                format!("  {}", said::service()),
                theme::faint(),
            ));
            used += 2 + wrap::width(said::service());
        }
        spans.push(Span::raw(" ".repeat(name_w.saturating_sub(used))));
        spans.push(Span::styled(
            wrap::truncate(&state, cw.saturating_sub(2 + name_w)),
            style,
        ));
        let line = Line::from(spans);
        rows.push(match k == d.sel {
            true => highlighted(line, cw),
            false => line,
        });
    }
    let chosen = scripts.get(d.sel);
    let chosen_run = chosen.and_then(|s| app.script_run(&s.name));
    if chosen_run.is_some() {
        foot.push(Line::raw(""));
        let same = app
            .scripts
            .out_of
            .as_ref()
            .is_some_and(|(_, name)| chosen.is_some_and(|s| s.name == *name));
        match app.scripts.out.as_ref().filter(|_| same) {
            // Under the rows, set in as they are: the output of the one highlighted.
            Some(Some(text)) if !text.trim().is_empty() => {
                let end = alpaa_engine::jobs::tail(text, TAIL_LINES);
                foot.extend(end.lines().map(|l| {
                    // Allocated: the line set in, a tab as four columns (a cell holds no tab),
                    // once per drawing (eight at most).
                    let l = l.replace('\t', "    ");
                    let line = format!("  {}", wrap::truncate(&l, cw.saturating_sub(2)));
                    Line::styled(line, theme::faint())
                }));
            }
            _ => quiet(&mut foot, said::no_output()),
        }
    }
    foot.push(Line::raw(""));
    let act = match chosen_run.is_some_and(|r| r.state.running()) {
        true => texts::script_stop_key(),
        false => texts::script_run_key(),
    };
    // Escape is said at the dialog's head.
    if chosen.is_some() {
        foot.push(Line::from(super::hints(&[(texts::key_enter(), act)])));
    }
    // The rows that fit between the head and the foot, the highlighted one among them.
    let room = usize::from(area.height)
        .saturating_sub(CHROME + head.len() + foot.len())
        .max(1);
    let first = match scripts.is_empty() {
        true => 0,
        false => (d.sel + 1)
            .saturating_sub(room)
            .min(rows.len().saturating_sub(room)),
    };
    let shown_rows = rows.len().min(room);
    // Every line drawn, with the row it chooses (None: a note).
    let lines: Vec<(Option<usize>, Line<'static>)> = head
        .into_iter()
        .map(|l| (None, l))
        .chain(
            rows.into_iter()
                .enumerate()
                .skip(first)
                .take(shown_rows)
                .map(|(k, l)| ((!scripts.is_empty()).then_some(k), l)),
        )
        .chain(foot.into_iter().map(|l| (None, l)))
        .collect();
    let room = dialog(f, area, WIDTH, lines.len(), said::title());
    // Cloned: the frame draws its own copy of the lines, as every dialog's.
    let drawn: Vec<Line<'static>> = lines.iter().map(|(_, l)| l.clone()).collect();
    super::draw_lines(f.buffer_mut(), room.area, &drawn);
    let shown = lines
        .iter()
        .take(room.area.height as usize)
        .enumerate()
        .filter_map(|(y, (k, _))| k.map(|k| (room.area.y + y as u16, k)))
        .collect();
    (room.rect, shown)
}
