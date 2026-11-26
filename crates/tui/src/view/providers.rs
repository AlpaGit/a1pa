//! The providers' dialog: one line per provider, as the window's settings list them (the ones
//! set up first, then the others under their groups' titles), each with where it stands and, on
//! the highlighted line or where it repairs something, the action Enter runs.

use alpaa_engine::ConnectorView;
use alpaa_engine::providers::{Action, Row, said, signed};
use alpaa_engine::servers::Listing;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};

use super::highlighted;
use super::overlay::{Shown, content_width, dialog};
use crate::app::{App, Providers, provider_runs};
use crate::port::Port;
use crate::{texts, theme, wrap};

const WIDTH: u16 = 88;

/// What a provider set up says beside its name: each connector's state, plan and fullest
/// window, its name first when it is not the row's.
fn set_up_detail(row: &Row, views: &[ConnectorView], now: i64) -> String {
    let name = said::name(row);
    // Built for the line drawn: a few words per connector.
    let parts: Vec<String> = row
        .connectors
        .iter()
        .filter_map(|&k| views.get(k))
        .map(|v| {
            let window = v
                .usage
                .top_window(now)
                .map(|(_, w)| format!("{:.0} %", w.used * 100.0));
            [
                (v.config.name != *name).then(|| v.config.name.clone()),
                Some(said::standing(v, false)),
                // Signed in as another account of it: named.
                signed::twin(v, views)
                    .map(|t| signed::same_as_fact().replace("{name}", &t.other.config.name)),
                // An agent being read, fetched, or why it could not be: a1pa's words, else the
                // agent's own.
                v.listing.as_ref().and_then(|l| match l {
                    Listing::Reading => Some(texts::server_reading().to_string()),
                    Listing::Failed(why) => Some(texts::server_failed().replace("{why}", why)),
                    other => other.said(),
                }),
                v.usage.plan.as_deref().map(said::plan),
                window,
            ]
            .into_iter()
            .flatten()
            .filter(|f| !f.is_empty())
            .collect::<Vec<_>>()
            .join(", ")
        })
        .filter(|p| !p.is_empty())
        .collect();
    parts.join(" ; ")
}

/// What a1pa sees of the programs of `row`'s connectors (`providers::seen`), the dialog's foot
/// while it is asked (Ctrl+D) or a program was not found: each line wrapped whole (the PATH
/// too), under the connector's name when the row has several; "Reading the program…" until it
/// comes. Empty: nothing to show.
fn seen_lines<P: Port>(row: &Row, app: &App<P>, p: &Providers, width: usize) -> Vec<Line<'static>> {
    use alpaa_engine::providers::seen;
    let shown: Vec<&ConnectorView> = row
        .connectors
        .iter()
        .filter_map(|&i| app.connectors.get(i))
        .filter(|v| seen::has_program(&v.config))
        .filter(|v| p.diagnostic || seen::missing(v))
        .collect();
    // Built per drawing: a few lines for the highlighted row.
    let mut out = Vec::new();
    for v in &shown {
        if shown.len() > 1 {
            out.extend(wrap::wrap_plain(
                &v.config.name,
                theme::text(),
                width,
                &[],
                &[],
            ));
        }
        match app.programs.get(&v.config.id) {
            Some(Some(s)) => {
                for text in seen::lines(s).iter().filter(|t| !t.is_empty()) {
                    out.extend(wrap::wrap_plain(text, theme::faint(), width, &[], &[]));
                }
            }
            // Asked, not in yet.
            None if p.asked.contains(&v.config.id) => out.push(Line::styled(
                alpaa_engine::providers::said::seen_reading(),
                theme::faint(),
            )),
            _ => {}
        }
    }
    out
}

pub fn providers<P: Port>(f: &mut Frame, area: Rect, app: &App<P>, p: &Providers) -> Shown {
    let rows = app.provider_rows();
    // The app's clock: the one its other lines are drawn by.
    let now = app.now_ms;
    // A provider set up while the dialog is open stays among the others until it opens again.
    let here = |row: &Row| row.set_up() && !p.stayed.contains(&row.id);
    let any_set_up = rows.iter().any(here);
    // Every line of the list, with the row each chooses (None: a title); built per drawing.
    let mut lines: Vec<(Option<usize>, Line<'static>)> = Vec::new();
    let room_w = content_width(area, WIDTH);
    let mut last_group = None;
    for (k, row) in rows.iter().enumerate() {
        if !here(row) && last_group != Some(row.group) {
            let first = last_group.is_none();
            last_group = Some(row.group);
            if first && any_set_up {
                lines.push((None, Line::raw("")));
                lines.push((None, Line::styled(said::add_provider(), theme::text())));
            }
            if let Some(title) = said::group(row.group) {
                lines.push((None, Line::raw("")));
                lines.push((None, Line::styled(title, theme::faint())));
            }
        }
        let mut detail = if row.set_up() {
            set_up_detail(row, &app.connectors, now)
        } else {
            said::hint(row).into_owned()
        };
        // Installing a CLI and pasting a key are the window's: the row says how to install it
        // by hand, and offers no action Enter would not run.
        if let Some(Action::Install(kind)) = row.action
            && let Some(command) = alpaa_engine::detect::install_command(kind)
        {
            detail = said::by_hand()
                .replace("{hint}", &detail)
                .replace("{command}", command);
        }
        // A login apart under way: its line says so, and Enter has nothing more to start.
        let under_way = row
            .action
            .as_ref()
            .is_some_and(|a| signed::under_way(a, &app.connectors));
        let runs = provider_runs(row) && !under_way;
        let quiet = (!row.set_up()
            && matches!(row.action, Some(Action::Open | Action::AddAgent(_))))
            || row.action.is_none();
        let action = said::row_action(row)
            .or_else(|| (row.action.is_none() && runs).then(texts::provider_add_account))
            .filter(|_| runs && (k == p.sel || !quiet));
        let name = said::name(row).into_owned();
        // The name, its detail cut to what is left, the action at the right edge.
        let action_w = action.map_or(0, |a| wrap::width(a) + 2);
        let name_w = wrap::width(&name);
        let left = room_w.saturating_sub(action_w + name_w + 3);
        let detail = wrap::truncate(&detail, left);
        let used = name_w + 3 + wrap::width(&detail);
        let pad = room_w.saturating_sub(used + action_w);
        let needs = !under_way
            && matches!(
                row.state,
                alpaa_engine::providers::State::Reconnect | alpaa_engine::providers::State::Missing
            );
        let mut spans = vec![
            Span::styled(name, theme::text()),
            Span::raw("   "),
            Span::styled(
                detail,
                if needs {
                    theme::warning()
                } else {
                    theme::faint()
                },
            ),
        ];
        if let Some(action) = action {
            spans.push(Span::raw(" ".repeat(pad + 2)));
            spans.push(Span::styled(action, theme::accent()));
        }
        lines.push((Some(k), Line::from(spans)));
    }
    // The foot: the highlighted provider's programs as a1pa sees them (its diagnostic), after a
    // line of air, then the key that asks it. It keeps the most lines it took since the dialog
    // opened: the rows above stay where they are as the highlight moves.
    let mut foot = rows
        .get(p.sel)
        .map(|row| seen_lines(row, app, p, room_w))
        .unwrap_or_default();
    if !foot.is_empty() {
        foot.insert(0, Line::raw(""));
    }
    foot.push(Line::raw(""));
    foot.push(Line::styled(texts::seen_key(), theme::faint()));
    let foot_h = foot.len().max(p.foot.get());
    p.foot.set(foot_h);
    let room = dialog(
        f,
        area,
        WIDTH,
        lines.len() + foot_h,
        texts::action_providers(),
    );
    let w = room.area.width as usize;
    // The foot never takes more than half the room: the list keeps the rest.
    let foot_h = foot_h.min(room.area.height as usize / 2);
    let h = (room.area.height as usize).saturating_sub(foot_h);
    // The highlighted row kept in view, the list scrolled under it where it does not all fit.
    let at = lines
        .iter()
        .position(|(k, _)| *k == Some(p.sel))
        .unwrap_or(0);
    let top = at
        .saturating_sub(h.saturating_sub(1))
        .min(lines.len().saturating_sub(h));
    let shown: Vec<Line<'static>> = lines
        .iter()
        .skip(top)
        .take(h)
        .map(|(k, line)| {
            if *k == Some(p.sel) {
                highlighted(line.clone(), w)
            } else {
                line.clone()
            }
        })
        .collect();
    super::draw_lines(f.buffer_mut(), room.area, &shown);
    // The foot at the room's bottom, its first lines when it does not all fit.
    let foot_at = Rect::new(
        room.area.x,
        room.area.y + h as u16,
        room.area.width,
        foot_h as u16,
    );
    let pad = foot_h.saturating_sub(foot.len());
    let mut drawn: Vec<Line<'static>> = vec![Line::raw(""); pad.min(foot_h)];
    drawn.extend(foot.into_iter().take(foot_h - pad.min(foot_h)));
    super::draw_lines(f.buffer_mut(), foot_at, &drawn);
    let picks = lines
        .iter()
        .skip(top)
        .take(h)
        .enumerate()
        .filter_map(|(y, (k, _))| k.map(|k| (room.area.y + y as u16, k)))
        .collect();
    (room.rect, picks)
}
