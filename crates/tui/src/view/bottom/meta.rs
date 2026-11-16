//! The composer card's line of what the conversation runs on: the model, its effort and
//! speed, its account, how much of its window is used; and the usage gauge and its words,
//! which the usage dialog draws too.

use alpaa_engine::{ConnectorView, Link};
use ratatui::text::Span;

use crate::app::{App, mode_label};
use crate::port::Port;
use crate::view::spans_width;
use crate::{texts, theme, wrap};

/// Cells of a usage gauge.
const GAUGE: usize = 8;

/// What the conversation runs on, in the composer's card: the model, its effort and speed, its
/// account (when there are several), how much of its window is used; the coding agent's mode on
/// the right. Answers the spans and the width of the model's part (its name, effort, speed).
pub(super) fn meta_line<P: Port>(app: &App<P>, width: usize) -> (Vec<Span<'static>>, usize) {
    let mut left: Vec<Span<'static>> = Vec::new();
    let mut model_w = 0;
    let mut usage: Vec<Vec<Span<'static>>> = Vec::new();
    match app.pick() {
        None if app.connectors.is_empty() => {}
        None => left.push(Span::styled(texts::pick_model(), theme::faint())),
        Some(p) => {
            let connector = app.connectors.iter().find(|c| c.config.id == p.connector);
            let model = if p.model.is_empty() {
                texts::model().to_string()
            } else {
                app.model_name(&p)
            };
            left.push(Span::styled(model, theme::text()));
            // The effort in force and the speed when it is not normal, quieter.
            for word in app.pick_words(&p) {
                left.push(Span::styled(format!(" {word}"), theme::faint()));
            }
            // The agent's profile in force, where it offers more than one (Kiro's agents).
            if let Some(c) = connector
                && alpaa_engine::profile::offered(&c.config).len() > 1
            {
                let chosen = app
                    .current
                    .as_deref()
                    .and_then(|id| app.meta(id))
                    .and_then(|m| m.profile.as_ref());
                if let Some(at) = alpaa_engine::profile::in_force(&c.config, chosen) {
                    // Allocated: the profile's name with its gap, once a drawing.
                    left.push(Span::styled(format!(" {}", at.label()), theme::faint()));
                }
            }
            model_w = spans_width(&left);
            if let Some(c) = connector {
                if app.connectors.len() > 1 {
                    left.push(Span::styled(format!("  {}", c.config.name), theme::faint()));
                }
                usage = usage_spans(c, app.now_ms);
            }
        }
    }
    let right: Vec<Span<'static>> = if app.python_only() {
        // Owned by this frame, as the ordinary mode label below is.
        vec![Span::styled(
            format!(
                "{}, {}",
                alpaa_engine::python::said::title(),
                mode_label(alpaa_core::Mode::Full)
            ),
            theme::faint(),
        )]
    } else if app.modes().is_empty() {
        Vec::new()
    } else {
        vec![Span::styled(
            mode_label(app.mode()).to_string(),
            theme::faint(),
        )]
    };
    // What does not fit goes: the usage's words (when it resets first), then its gauge, then
    // the account.
    let rw = spans_width(&right);
    let fits = |l: &[Span<'_>], u: &[Span<'_>]| {
        let uw = spans_width(u);
        spans_width(l) + if uw > 0 { 3 + uw } else { 0 } + if rw > 0 { 2 + rw } else { 0 } <= width
    };
    let mut usage = usage
        .into_iter()
        .find(|u| fits(&left, u))
        .unwrap_or_default();
    if !fits(&left, &usage) && left.len() > 1 {
        usage.clear();
        left.truncate(1);
        model_w = spans_width(&left);
    }
    let mut spans = left;
    if !usage.is_empty() {
        spans.push(Span::raw("   "));
        spans.extend(usage);
    }
    let used = spans_width(&spans);
    if rw > 0 && used + 2 + rw <= width {
        spans.push(Span::raw(" ".repeat(width - used - rw)));
        spans.extend(right);
    } else if used > width
        && let Some(first) = spans.first_mut()
    {
        first.content = wrap::truncate(&first.content, width).into();
        spans.truncate(1);
    }
    (spans, model_w.min(width))
}

/// A connector's usage: a gauge of its fullest window, then its state in a few words.
/// Its usage, from the most said to the least: the gauge and its words, the gauge and how much
/// is used, the gauge alone.
fn usage_spans(c: &ConnectorView, now: i64) -> Vec<Vec<Span<'static>>> {
    let limited = c.limited.is_some_and(|at| at > now);
    let window = c.usage.top_window(now).map(|(_, w)| w.used);
    let used = if limited { Some(1.0) } else { window };
    let mut out = Vec::new();
    let with = |words: String| {
        let mut spans = used.map(gauge).unwrap_or_default();
        if !words.is_empty() {
            if !spans.is_empty() {
                spans.push(Span::raw(" "));
            }
            spans.push(Span::styled(words, theme::faint()));
        }
        spans
    };
    out.push(with(usage_detail(c, now)));
    if let (false, Some(u)) = (limited, window) {
        let percent = format!("{:.0}", u * 100.0);
        out.push(with(texts::usage_used().replace("{used}", &percent)));
    }
    if let Some(u) = used {
        out.push(gauge(u));
    }
    out
}

/// How full a window is, in `GAUGE` cells: the used part in the text's color (attention past
/// four fifths, failure when full), the rest quiet.
pub(crate) fn gauge(used: f32) -> Vec<Span<'static>> {
    let used = used.clamp(0.0, 1.0);
    let full = ((used * GAUGE as f32).round() as usize).min(GAUGE);
    let style = if used >= 1.0 {
        theme::alert()
    } else if used >= 0.8 {
        theme::warning()
    } else {
        theme::text()
    };
    vec![
        Span::styled("━".repeat(full), style),
        Span::styled("─".repeat(GAUGE - full), theme::edge()),
    ]
}

/// A connector's state in a few words: its limit, its sign-in, how much of its window or of
/// today's budget is used.
pub(crate) fn usage_detail(c: &ConnectorView, now: i64) -> String {
    // A server's model list being read, or why it could not be: what its row has to say, while
    // it has no model to offer (one added by name runs whatever its list says).
    let unlisted = c.config.server.as_ref().is_none_or(|s| s.models.is_empty());
    match &c.listing {
        Some(alpaa_engine::servers::Listing::Reading) => {
            return texts::server_reading().to_string();
        }
        Some(alpaa_engine::servers::Listing::Failed(why)) if unlisted => {
            return texts::server_failed().replace("{why}", why);
        }
        // An agent that could not be read, in a1pa's own words.
        Some(other) => {
            if let Some(said) = other.said() {
                return said;
            }
        }
        _ => {}
    }
    if let Some(at) = c.limited.filter(|&at| at > now) {
        return texts::limited_until().replace("{in}", &texts::duration(at - now));
    }
    if c.link == Link::Disconnected {
        return texts::disconnected().to_string();
    }
    if c.link == Link::Missing {
        return texts::not_installed().to_string();
    }
    let used = |u: f32| format!("{:.0}", u * 100.0);
    match c.usage.top_window(now) {
        Some((_, w)) => match w.resets_at {
            Some(at) => texts::usage_resets()
                .replace("{used}", &used(w.used))
                .replace("{in}", &texts::duration(at - now)),
            None => texts::usage_used().replace("{used}", &used(w.used)),
        },
        None if c.usage.today_micros > 0 => {
            texts::usage_today().replace("{cost}", &texts::dollars(c.usage.today_micros))
        }
        None => String::new(),
    }
}
