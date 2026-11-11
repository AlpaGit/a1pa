//! The automatic switch's dialog: on or off, then its strategy, its two lines and its list,
//! each row's name and its value, the row the keys move highlighted; under them, what the
//! strategy does and the keys.

use alpaa_engine::Strategy;
use alpaa_engine::rotation::said;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};

use super::highlighted;
use super::overlay::{Shown, content_width, dialog};
use crate::app::{App, SwitchDialog, SwitchRow, pct, switch_rows};
use crate::port::Port;
use crate::{texts, theme, wrap};

const WIDTH: u16 = 64;

pub fn switch<P: Port>(f: &mut Frame, area: Rect, app: &App<P>, d: &SwitchDialog) -> Shown {
    let cfg = app.switch_settings();
    let s = &cfg.switch;
    let rows = switch_rows(&cfg);
    let cw = content_width(area, WIDTH);
    let name = |row: &SwitchRow| -> String {
        match row {
            SwitchRow::Enabled => said::auto_switch().to_string(),
            SwitchRow::Strategy => said::switch_strategy().to_string(),
            SwitchRow::Short => said::switch_line_short().to_string(),
            SwitchRow::Long => said::switch_line_long().to_string(),
            // Owned: the row's words, once per drawing.
            SwitchRow::Connector(id) => cfg.connector(id).map_or(id.clone(), |c| c.name.clone()),
        }
    };
    let value = |row: &SwitchRow| -> String {
        // Owned: the row's words, once per drawing.
        match row {
            SwitchRow::Enabled if s.enabled => said::switch_on().into(),
            SwitchRow::Enabled => said::switch_off().into(),
            SwitchRow::Strategy => said::strategy(s.strategy).0.into(),
            SwitchRow::Short => said::switch_pct().replace("{pct}", &pct(s.short_line).to_string()),
            SwitchRow::Long => match s.week_line {
                Some(l) => said::switch_pct().replace("{pct}", &pct(l).to_string()),
                None => said::switch_week_follows().into(),
            },
            SwitchRow::Connector(id) => match cfg.connector(id) {
                Some(c) if c.kind.costs_money() => match s.paid.contains(id) {
                    true => said::switch_key_in().into(),
                    false => said::switch_key_out().into(),
                },
                _ => {
                    let rotation = match s.out.contains(id) {
                        true => said::switch_out(),
                        false => said::switch_in(),
                    };
                    let own = match s.window.get(id) {
                        Some(l) => said::switch_own_line().replace("{pct}", &pct(*l).to_string()),
                        None => said::switch_own_follows().into(),
                    };
                    format!("{rotation}, {}", own.to_lowercase())
                }
            },
        }
    };
    let name_w = rows
        .iter()
        .map(|r| wrap::width(&name(r)))
        .max()
        .unwrap_or(0)
        + 3;
    // Every line, with the row it chooses (None: air or a note). Allocated for this drawing,
    // as every dialog's lines are.
    let mut lines: Vec<(Option<usize>, Line<'static>)> = Vec::new();
    for (k, row) in rows.iter().enumerate() {
        if matches!(row, SwitchRow::Connector(_)) && !matches!(rows[k - 1], SwitchRow::Connector(_))
        {
            lines.push((None, Line::raw("")));
        }
        let label = name(row);
        let pad = name_w.saturating_sub(wrap::width(&label));
        let line = Line::from(vec![
            Span::raw("  "),
            Span::styled(wrap::truncate(&label, name_w), theme::text()),
            Span::raw(" ".repeat(pad)),
            Span::styled(
                wrap::truncate(&value(row), cw.saturating_sub(name_w + 2)),
                theme::faint(),
            ),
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
    if s.enabled {
        lines.push((None, Line::raw("")));
        for l in wrap::wrap_plain(said::strategy(s.strategy).1, theme::faint(), cw, &[], &[]) {
            lines.push((None, l));
        }
    }
    lines.push((None, Line::raw("")));
    let on_account = matches!(rows.get(d.sel), Some(SwitchRow::Connector(id))
        if cfg.connector(id).is_some_and(|c| c.kind.is_account()));
    let keys = match (s.enabled && s.strategy == Strategy::MyOrder, on_account) {
        (true, true) => super::hints(&[
            (texts::key_enter(), texts::hint_change()),
            (texts::key_left_right(), said::switch_threshold()),
            (texts::key_shift_arrows(), said::switch_move()),
        ]),
        (true, false) => super::hints(&[
            (texts::key_enter(), texts::hint_change()),
            (texts::key_shift_arrows(), said::switch_move()),
        ]),
        (false, true) => super::hints(&[
            (texts::key_enter(), texts::hint_change()),
            (texts::key_left_right(), said::switch_threshold()),
        ]),
        (false, false) => super::hint(texts::key_enter(), texts::hint_change()),
    };
    lines.push((None, Line::from(keys)));
    let room = dialog(f, area, WIDTH, lines.len(), said::auto_switch());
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
