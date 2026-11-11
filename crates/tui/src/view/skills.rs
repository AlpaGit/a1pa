//! The skills' dialog: the conversation the states are of, then each skill (whose, its state
//! with what made it so, and how the user wants it), the row the keys move highlighted; under
//! them, what the highlighted one is for, and the keys.

use alpaa_engine::skills::{State, said};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};

use super::highlighted;
use super::overlay::{Shown, content_width, dialog};
use crate::app::{App, SkillsDialog};
use crate::port::Port;
use crate::{texts, theme, wrap};

const WIDTH: u16 = 76;

pub fn skills<P: Port>(f: &mut Frame, area: Rect, app: &App<P>, d: &SkillsDialog) -> Shown {
    let cw = content_width(area, WIDTH);
    let list = &app.skills.list;
    // Each name with its mark, as drawn: the column after it lines up.
    let named = |s: &alpaa_engine::skills::SkillView| match s.own {
        // Allocated: a name and its mark, a dozen per drawing.
        true => format!("{} ({})", s.name, said::own()),
        false => s.name.clone(),
    };
    let name_w = list
        .iter()
        .map(|s| wrap::width(&named(s)))
        .max()
        .unwrap_or(0)
        + 2;
    let mode_w = alpaa_engine::skills::Mode::ALL
        .iter()
        .map(|m| wrap::width(said::mode(*m)))
        .max()
        .unwrap_or(0);
    // Every line, with the row it chooses (None: a note). Allocated for this drawing, as every
    // dialog's lines are.
    let mut lines: Vec<(Option<usize>, Line<'static>)> = Vec::new();
    let title = app
        .current
        .as_deref()
        .and_then(|id| app.meta(id))
        .map(|m| m.title.as_str())
        .filter(|t| !t.is_empty());
    for l in wrap::wrap_plain(
        &said::states_of(title, app.skills.reaches),
        theme::faint(),
        cw,
        &[],
        &[],
    ) {
        lines.push((None, l));
    }
    lines.push((None, Line::raw("")));
    for (k, s) in list.iter().enumerate() {
        let name = named(s);
        let state_w = cw.saturating_sub(2 + name_w + mode_w + 2);
        let state = wrap::truncate(&said::state_with(s.state, s.reason.as_ref()), state_w);
        let style = match (s.state, app.skills.reaches) {
            (State::Absent, _) | (_, false) => theme::faint(),
            _ => theme::text(),
        };
        let line = Line::from(vec![
            Span::raw("  "),
            Span::styled(name.clone(), theme::text()),
            Span::raw(" ".repeat(name_w.saturating_sub(wrap::width(&name)))),
            Span::styled(state.clone(), style),
            Span::raw(" ".repeat((state_w + 2).saturating_sub(wrap::width(&state)))),
            Span::styled(said::mode(s.mode), theme::faint()),
        ]);
        lines.push((
            Some(k),
            if k == d.sel {
                highlighted(line, cw)
            } else {
                line
            },
        ));
    }
    if let Some(s) = list.get(d.sel) {
        lines.push((None, Line::raw("")));
        for l in wrap::wrap_plain(&s.description, theme::faint(), cw, &[], &[]) {
            lines.push((None, l));
        }
    }
    lines.push((None, Line::raw("")));
    lines.push((
        None,
        Line::from(super::hints(&[
            (texts::key_enter(), texts::hint_change()),
            ("O", texts::hint_open_folder()),
        ])),
    ));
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
