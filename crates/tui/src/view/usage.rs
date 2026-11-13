//! The Usage and Analytics pages, drawn as dialogs. Usage: each account and key, its windows
//! with a bar, what is left, the next reset and the week's pace, its banked resets; a key's
//! spending today and this month. Analytics: the grouping, a row of block characters for the
//! cells (the chosen one in the accent), the period's total and parts, by model, the agents' time
//! (`time`), and the conversations that used the most or built and tested longest, each with its
//! agents' time as a small bar, the highlighted one's said part by part.
//!
//! Allocations: every `format!` and `String` here is a span of the frame being drawn (ratatui's
//! lines own their text), a few words each, built only while the dialog shows.

use alpaa_engine::ConnectorView;
use alpaa_engine::config::ConnectorKind;
use alpaa_engine::tally::{self, Grouping, said as asaid};
use alpaa_engine::timing::{Part, Rank, said as tsaid};
use alpaa_engine::usage::{self, said as usaid};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};

use super::bottom::gauge;
use super::highlighted;
use super::overlay::{Shown, content_width, dialog};
use crate::app::{AnalyticsDialog, App, UsageDialog};
use crate::port::Port;
use crate::{texts, theme, wrap};

const WIDTH: u16 = 88;

/// The columns of a conversation's bar of time in the ranking, at its longest.
const BAR: usize = 12;

/// The lines of one account or key: its name and what stands beside it, then a line per window,
/// or its spending.
fn connector_lines(v: &ConnectorView, app_now: i64, in_use: bool) -> Vec<Line<'static>> {
    let mut out = Vec::new();
    // Built per drawing: a few words.
    let mut head: Vec<Span<'static>> = vec![Span::styled(v.config.name.clone(), theme::text())];
    let facts: Vec<String> = [
        v.usage.identity.clone(),
        v.usage
            .plan
            .as_deref()
            .map(alpaa_engine::providers::said::plan),
        in_use.then(|| usaid::in_use().to_string()),
    ]
    .into_iter()
    .flatten()
    .collect();
    if !facts.is_empty() {
        head.push(Span::styled(
            format!("   {}", facts.join(", ")),
            theme::faint(),
        ));
    }
    out.push(Line::from(head));
    if v.config.kind.is_account() {
        // Every live window: the account's first, then each model's or family's.
        let mut windows: Vec<(&str, &usage::Window)> = v
            .usage
            .windows
            .iter()
            .filter(|(n, w)| !usage::stand_in(n) && w.resets_at.is_none_or(|r| r > app_now))
            .map(|(n, w)| (n.as_str(), w))
            .collect();
        windows.sort_by_key(|(n, _)| (usage::scope(n).is_some(), usage::window_length(n)));
        if windows.is_empty() {
            out.push(Line::styled(
                format!("  {}", usaid::unread()),
                theme::faint(),
            ));
        }
        for (name, w) in windows {
            let name_w = wrap::width(&usaid::window(name));
            let label = format!(
                "{}{}",
                usaid::window(name),
                " ".repeat(18usize.saturating_sub(name_w))
            );
            let left = usaid::left().replace(
                "{left}",
                &format!("{:.0}", (1.0 - w.used.clamp(0.0, 1.0)) * 100.0),
            );
            let mut spans = vec![Span::styled(format!("  {label}"), theme::faint())];
            spans.extend(gauge(w.used));
            spans.push(Span::styled(format!("  {left}"), theme::text()));
            if let Some(at) = w.resets_at {
                let resets = usaid::resets_in().replace("{in}", &texts::duration(at - app_now));
                spans.push(Span::styled(format!(", {resets}"), theme::faint()));
            }
            out.push(Line::from(spans));
            // The week's pace under it, as the window says it (none once it is used up).
            let pace = usage::pace(name, w, app_now).filter(|_| w.used < usage::SPENT_SHOWN);
            if let Some(p) = pace {
                let said = match p.runs_out_at {
                    Some(at) => usaid::pace_out().replace("{in}", &texts::duration(at - app_now)),
                    None => usaid::pace_left()
                        .replace("{left}", &format!("{:.0}", p.left_at_reset * 100.0)),
                };
                let mut spans = vec![Span::styled(format!("  {said}"), theme::faint())];
                if usage::ahead(name, w, app_now) {
                    spans.push(Span::styled(
                        format!(", {}", usaid::ahead()),
                        theme::warning(),
                    ));
                }
                out.push(Line::from(spans));
            }
        }
        if let Some(n) = v.usage.resets.filter(|n| *n > 0) {
            out.push(Line::from(vec![Span::styled(
                format!("  {}", usaid::resets(n)),
                theme::text(),
            )]));
        }
    } else {
        let spend = |micros: u64, speeds: u64| match speeds {
            0 => texts::dollars(micros),
            fast => format!(
                "{} ({})",
                texts::dollars(micros),
                usaid::fast_share().replace("{fast}", &texts::dollars(fast))
            ),
        };
        let today: u64 = v.usage.today_speed_micros.values().sum();
        let month: u64 = v.usage.month.speeds.values().sum();
        let tokens = v.usage.today.prefix() + v.usage.today.output;
        let line = if v.usage.today_micros > 0 || v.usage.month.micros > 0 {
            format!(
                "  {} {}, {} {}",
                usaid::today(),
                spend(v.usage.today_micros, today),
                usaid::month(),
                spend(v.usage.month.micros, month)
            )
        } else if tokens > 0 {
            format!(
                "  {}",
                usaid::tokens_today().replace("{tokens}", &asaid::tokens(tokens))
            )
        } else {
            format!("  {}", usaid::nothing_today())
        };
        out.push(Line::styled(line, theme::faint()));
    }
    out
}

pub fn usage<P: Port>(f: &mut Frame, area: Rect, app: &App<P>, u: &UsageDialog) -> Shown {
    let rows = app.usage_rows();
    let now = app.now_ms;
    let shown = app.pick().map(|p| p.connector);
    let w = content_width(area, WIDTH);
    // Every line, with the row it belongs to (None: air).
    let mut lines: Vec<(Option<usize>, Line<'static>)> = Vec::new();
    if rows.is_empty() {
        lines.push((None, Line::styled(usaid::empty(), theme::faint())));
    }
    for (k, v) in rows.iter().enumerate() {
        if k > 0 {
            lines.push((None, Line::raw("")));
        }
        let in_use = shown.as_deref() == Some(v.config.id.as_str());
        let mut block = connector_lines(v, now, in_use);
        // The account's reset: the countdown, or its key where it has some in reserve.
        let resets =
            v.config.kind == ConnectorKind::ChatgptAccount && v.usage.resets.is_some_and(|n| n > 0);
        if resets && let Some(last) = block.last_mut() {
            match app.reset_countdown() {
                Some((id, name, secs)) if id == v.config.id => {
                    last.spans.push(Span::styled(
                        format!(
                            "   {}",
                            usaid::reset_soon_in()
                                .replace("{name}", name)
                                .replace("{s}", &secs.to_string())
                        ),
                        theme::warning(),
                    ));
                    last.spans.push(Span::raw("   "));
                    last.spans.extend(super::hint("Ctrl+Z", texts::undo()));
                }
                _ if k == u.sel => {
                    last.spans.push(Span::raw("   "));
                    last.spans
                        .extend(super::hint(texts::key_enter(), usaid::use_reset()));
                }
                _ => {}
            }
        }
        lines.extend(block.into_iter().map(|l| (Some(k), l)));
    }
    // The automatic switch's moves of the day, under the rows: nothing on a day without one.
    let moves = usaid::moves(&app.connectors);
    if !moves.is_empty() {
        lines.push((None, Line::raw("")));
        lines.push((None, Line::styled(usaid::moves_title(), theme::strong())));
        for line in moves {
            for l in wrap::wrap_plain(&line, theme::faint(), w, &[], &[]) {
                lines.push((None, l));
            }
        }
    }
    let room = dialog(
        f,
        area,
        WIDTH,
        lines.len(),
        alpaa_engine::usage::said::title(),
    );
    let h = room.area.height as usize;
    let at = lines
        .iter()
        .position(|(k, _)| *k == Some(u.sel))
        .unwrap_or(0);
    let top = at
        .saturating_sub(h.saturating_sub(1))
        .min(lines.len().saturating_sub(h));
    let drawn: Vec<Line<'static>> = lines
        .iter()
        .skip(top)
        .take(h)
        .map(|(k, line)| {
            // The highlighted row's head line only: the rest of its block stays as it is.
            let first = lines.iter().position(|(r, _)| r == k);
            if *k == Some(u.sel) && first.is_some_and(|i| lines[i].1 == *line) {
                highlighted(line.clone(), w)
            } else {
                line.clone()
            }
        })
        .collect();
    super::draw_lines(f.buffer_mut(), room.area, &drawn);
    let picks = lines
        .iter()
        .skip(top)
        .take(h)
        .enumerate()
        .filter_map(|(y, (k, _))| k.map(|k| (room.area.y + y as u16, k)))
        .collect();
    (room.rect, picks)
}

/// The block characters of a row of cells, from nothing to the most.
const BLOCKS: [&str; 9] = [" ", "▁", "▂", "▃", "▄", "▅", "▆", "▇", "█"];

pub fn analytics<P: Port>(f: &mut Frame, area: Rect, app: &App<P>, a: &AnalyticsDialog) -> Shown {
    let w = content_width(area, WIDTH);
    let mut lines: Vec<(Option<usize>, Line<'static>)> = Vec::new();
    // The grouping's three words, the one in force in the accent; Tab changes it.
    let mut tabs: Vec<Span<'static>> = Vec::new();
    for g in [Grouping::Days, Grouping::Weeks, Grouping::Months] {
        let style = if g == a.grouping {
            theme::accent()
        } else {
            theme::faint()
        };
        tabs.push(Span::styled(asaid::grouping(g).to_string(), style));
        tabs.push(Span::raw("   "));
    }
    tabs.extend(super::hint("Tab", ""));
    lines.push((None, Line::from(tabs)));
    lines.push((None, Line::raw("")));
    let Some(data) = &a.data else {
        lines.push((None, Line::styled(asaid::reading(), theme::faint())));
        return finish(f, area, lines, a.sel);
    };
    if data.days.is_empty() {
        lines.push((None, Line::styled(asaid::empty(), theme::faint())));
        return finish(f, area, lines, a.sel);
    }
    // The cells that fit the width, the latest kept: the chosen one in the accent.
    let cells = tally::cells(data, a.grouping);
    let gap = usize::from(a.grouping == Grouping::Months);
    let fit = (w / (1 + gap)).max(1);
    let first = cells.len().saturating_sub(fit);
    let most = cells[first..]
        .iter()
        .map(|c| c.share.tokens.total())
        .max()
        .unwrap_or(0)
        .max(1);
    let mut row: Vec<Span<'static>> = Vec::new();
    for (k, c) in cells.iter().enumerate().skip(first) {
        let t = c.share.tokens.total();
        let level = if t == 0 {
            0
        } else {
            1 + ((t as f64 / most as f64) * 7.0).round() as usize
        };
        let style = if a.chosen == Some(k) {
            theme::accent()
        } else {
            theme::text()
        };
        row.push(Span::styled(BLOCKS[level.min(8)].to_string(), style));
        if gap > 0 {
            row.push(Span::raw(" "));
        }
    }
    lines.push((None, Line::from(row)));
    let chosen = a.chosen.and_then(|k| cells.get(k)).map(|c| (c.from, c.to));
    let mut title = vec![Span::styled(
        asaid::period(chosen, a.grouping),
        theme::text(),
    )];
    title.push(Span::raw("   "));
    title.extend(super::hints(&[("←→", ""), (texts::key_backspace(), "")]));
    lines.push((None, Line::raw("")));
    lines.push((None, Line::from(title)));
    // The period's total, its cost where known, and its parts.
    let t = data.total.tokens;
    let mut total = asaid::tokens_n().replace("{n}", &asaid::tokens(t.total()));
    if data.total.micros > 0 {
        total.push_str(&format!(", {}", texts::dollars(data.total.micros)));
    }
    lines.push((None, Line::styled(total, theme::text())));
    if data.saved_micros >= asaid::SAVED_FROM {
        // Built for the drawing: a few words, while the dialog shows.
        let saved = asaid::saved_by_cache().replace("{cost}", &texts::dollars(data.saved_micros));
        lines.push((None, Line::styled(saved, theme::faint())));
    }
    if t.total() == 0 {
        lines.push((None, Line::styled(asaid::nothing_then(), theme::faint())));
        return finish(f, area, lines, a.sel);
    }
    lines.push((
        None,
        Line::styled(
            format!(
                "{} {}   {} {}   {} {}",
                asaid::part_input(),
                asaid::tokens(t.fresh_input()),
                asaid::part_cache(),
                asaid::tokens(t.cache_read),
                asaid::part_output(),
                asaid::tokens(t.output)
            ),
            theme::faint(),
        ),
    ));
    lines.push((
        None,
        Line::styled(
            format!(
                "{} {}   {} {}   {} {}",
                asaid::purpose_turns(),
                asaid::tokens(data.turns.tokens.total()),
                asaid::purpose_summaries(),
                asaid::tokens(data.summaries.tokens.total()),
                asaid::purpose_other(),
                asaid::tokens(data.other.tokens.total())
            ),
            theme::faint(),
        ),
    ));
    lines.push((None, Line::raw("")));
    lines.push((None, Line::styled(asaid::by_model(), theme::text())));
    for m in data.by_model.iter().take(5) {
        let name = format!(
            "  {}, {}",
            texts::model_label(&m.model),
            app_connector_name(app, &m.connector)
        );
        let mut figure = asaid::tokens(m.share.tokens.total());
        if m.share.micros > 0 {
            figure.push_str(&format!(", {}", texts::dollars(m.share.micros)));
        }
        if m.saved_micros >= asaid::SAVED_FROM {
            // Built for the drawing, as the figure is.
            let saved = asaid::saved().replace("{cost}", &texts::dollars(m.saved_micros));
            figure.push_str(&format!(", {saved}"));
        }
        lines.push((None, two_sides(&name, &figure, w)));
    }
    lines.push((None, Line::raw("")));
    lines.extend(
        super::time::period(&data.time, w)
            .into_iter()
            .map(|l| (None, l)),
    );
    lines.push((None, Line::raw("")));
    // The two orders of the ranking, the one in force in the accent; Shift+Tab changes it.
    let mut orders: Vec<Span<'static>> = Vec::new();
    for (r, name) in [
        (Rank::Tokens, tsaid::rank_tokens()),
        (Rank::Build, tsaid::rank_build()),
    ] {
        let style = if r == a.rank {
            theme::accent()
        } else {
            theme::faint()
        };
        orders.push(Span::styled(name, style));
        orders.push(Span::raw("   "));
    }
    orders.extend(super::hint(texts::key_shift_tab(), ""));
    lines.push((None, Line::from(orders)));
    let title = match data.rank {
        Rank::Tokens => asaid::top(),
        Rank::Build => tsaid::top_build(),
    };
    lines.push((None, Line::styled(title, theme::text())));
    // The highlighted conversation's time, part by part: each part's mark (the legend's above)
    // and its time.
    let said = match data.top.get(a.sel) {
        Some(c) if c.time.is_empty() => Line::styled(tsaid::nothing(), theme::faint()),
        Some(c) => Line::from(super::time::marks(&c.time)),
        None => Line::raw(""),
    };
    lines.push((None, said));
    if data.top.is_empty() && data.rank == Rank::Build {
        lines.push((None, Line::styled(tsaid::none_built(), theme::faint())));
    }
    let longest = data.top.iter().map(|c| c.time.total()).max().unwrap_or(0);
    for (k, c) in data.top.iter().enumerate() {
        let title = match (c.title.is_empty(), c.trashed) {
            (true, _) => asaid::gone().to_string(),
            (false, true) => format!("{}, {}", c.title, asaid::in_trash()),
            (false, false) => c.title.clone(),
        };
        let mut figure = match data.rank {
            Rank::Tokens => asaid::tokens(c.share.tokens.total()),
            Rank::Build => tsaid::duration(c.time.of(Part::Build)),
        };
        if c.share.micros > 0 {
            figure.push_str(&format!(", {}", texts::dollars(c.share.micros)));
        }
        // The bar of its time, as long as its share of the longest, in a column of its own.
        let cols = match longest {
            0 => 0,
            l => ((c.time.total() as f64 / l as f64) * BAR as f64).ceil() as usize,
        };
        let mut bar = vec![Span::raw("  ")];
        bar.extend(super::time::bar(&c.time, cols));
        bar.push(Span::raw(" ".repeat(BAR - cols.min(BAR) + 2)));
        let mut left = two_sides(&format!("  {title}"), &figure, w.saturating_sub(BAR + 4));
        let mut right = Line::from(left.spans.split_off(left.spans.len().saturating_sub(1)));
        if k == a.sel {
            // The row the keys are on: its words highlighted, its bar keeping its marks (reversed,
            // a full block would vanish), on the highlight's surface where it has one.
            let (lw, rw) = (left.width(), right.width());
            left = highlighted(left, lw);
            right = highlighted(right, rw);
            if let Some(bg) = theme::selected().bg {
                bar.iter_mut().for_each(|s| s.style.bg = Some(bg));
            }
        }
        left.spans.extend(bar);
        left.spans.extend(right.spans);
        lines.push((Some(k), left));
    }
    lines.extend(
        super::reviews::period(&data.reviews, w)
            .into_iter()
            .map(|l| (None, l)),
    );
    finish(f, area, lines, a.sel)
}

/// A connector's name, by its id (one removed since keeps its id).
fn app_connector_name<P: Port>(app: &App<P>, id: &str) -> String {
    app.connectors
        .iter()
        .find(|v| v.config.id == id)
        // Owned: the line is built for the drawing.
        .map_or_else(|| id.to_string(), |v| v.config.name.clone())
}

/// `left` cut to the room, `right` at the right edge.
fn two_sides(left: &str, right: &str, w: usize) -> Line<'static> {
    let rw = wrap::width(right);
    let left = wrap::truncate(left, w.saturating_sub(rw + 2));
    let pad = w.saturating_sub(wrap::width(&left) + rw);
    Line::from(vec![
        Span::styled(left, theme::text()),
        Span::raw(" ".repeat(pad)),
        Span::styled(right.to_string(), theme::faint()),
    ])
}

/// The dialog drawn with its lines (the ranking's row the keys are on highlighted already), that
/// row kept in view.
fn finish(
    f: &mut Frame,
    area: Rect,
    lines: Vec<(Option<usize>, Line<'static>)>,
    sel: usize,
) -> Shown {
    let room = dialog(
        f,
        area,
        WIDTH,
        lines.len(),
        alpaa_engine::tally::said::title(),
    );
    let h = room.area.height as usize;
    let at = lines.iter().position(|(k, _)| *k == Some(sel)).unwrap_or(0);
    let top = at
        .saturating_sub(h.saturating_sub(1))
        .min(lines.len().saturating_sub(h));
    let drawn: Vec<Line<'static>> = lines
        .iter()
        .skip(top)
        .take(h)
        .map(|(_, line)| line.clone())
        .collect();
    super::draw_lines(f.buffer_mut(), room.area, &drawn);
    (room.rect, Vec::new())
}
