//! The status line under the composer: what the conversation does (a turn at work, waiting on
//! the user, a limit, an undo offered), with the key to know on its right.

use alpaa_engine::TurnState;
use ratatui::text::{Line, Span};

use super::{INSET, hint, spans_width, spinner};
use crate::app::{App, Undo};
use crate::port::Port;
use crate::{texts, theme, wrap};

/// The microphone's level: one bar per reading, the newest last, as tall as the sound was loud.
fn meter(levels: &[f32]) -> impl Iterator<Item = Span<'static>> + '_ {
    const BARS: [&str; 8] = [
        "\u{2581}", "\u{2582}", "\u{2583}", "\u{2584}", "\u{2585}", "\u{2586}", "\u{2587}",
        "\u{2588}",
    ];
    levels.iter().map(|&level| {
        let h = alpaa_engine::dictation::mic::bar(level);
        let style = if h > 0.05 {
            theme::text()
        } else {
            theme::faint()
        };
        Span::styled(BARS[(h * 7.0).round() as usize], style)
    })
}

/// What the conversation does (at work, waiting to ask again, at a limit), else where its coding
/// agent works; a key to know on the right.
pub(super) fn status_line<P: Port>(app: &App<P>, width: usize) -> Line<'static> {
    let t = app.thread();
    let mut left: Vec<Span<'static>> = Vec::new();
    // The machine's memory said on the left (its Ctrl+K with it).
    let mut pressed = false;
    // Borrowed: the state is only read, at each draw.
    match t.and_then(|t| t.turn.as_ref()) {
        // Dictation, while the user speaks here, the words are written or a model is offered:
        // while it listens, a few bars of how loud the sound comes, before its words.
        _ if let Some((metered, line)) = app.dictation_line() => {
            left.push(Span::raw(" ".repeat(INSET)));
            if metered {
                left.extend(meter(&app.dictation_levels()));
                left.push(Span::raw("  "));
            }
            left.push(Span::styled(line, theme::faint()));
        }
        // A copy just made: said a moment, before the turn's state (Ctrl+C copies instead of
        // stopping it: this says so).
        _ if app.just_copied() => {
            left.push(Span::styled(
                format!("{}{}", " ".repeat(INSET), texts::copied()),
                theme::faint(),
            ));
        }
        // A line that starts with `!`: where Enter runs it (`bang`), during a turn too, as it
        // runs at once.
        _ if let Some(line) = app.command_hint() => {
            left.push(Span::styled(
                format!("{}{line}", " ".repeat(INSET)),
                theme::faint(),
            ));
        }
        // Its agent waits on the user: said as it is, not as a reply being written.
        Some(TurnState::Running) if app.approval().is_some() => {
            left.push(Span::styled(" △  ", theme::warning()));
            left.push(Span::styled(texts::waiting_you(), theme::text()));
            left.push(Span::raw("   "));
            left.extend(hint(texts::key_esc(), texts::stop()));
        }
        Some(TurnState::Running) => {
            left.push(Span::styled(
                format!(" {} ", spinner(app.frame())),
                theme::accent(),
            ));
            left.push(Span::styled(
                format!(" {}", texts::running()),
                theme::text(),
            ));
            left.push(Span::raw("   "));
            left.extend(hint(texts::key_esc(), texts::stop()));
        }
        Some(TurnState::Settling) => {
            left.push(Span::styled(
                format!(" {} ", spinner(app.frame())),
                theme::faint(),
            ));
            left.push(Span::styled(
                format!(" {}", texts::settling()),
                theme::faint(),
            ));
        }
        Some(TurnState::Waiting {
            limit: true, until, ..
        }) => {
            let text = match *until {
                Some(at) if at > app.now_ms => {
                    texts::limit_wait().replace("{in}", &texts::duration(at - app.now_ms))
                }
                _ => texts::limit_wait_soon().to_string(),
            };
            left.push(Span::styled(" △  ", theme::warning()));
            left.push(Span::styled(text, theme::faint()));
            // A banked reset lifts it: the palette spends one; asked, its seconds and Ctrl+Z to
            // keep it, then what it came to.
            if let Some((_, name, secs)) = app.reset_countdown() {
                let what = alpaa_engine::usage::said::reset_soon_in()
                    .replace("{name}", name)
                    .replace("{s}", &secs.to_string());
                left.push(Span::styled(format!("   {what}   "), theme::text()));
                left.extend(hint("Ctrl+Z", texts::undo()));
            } else if let Some(line) = app.reset_line() {
                left.push(Span::styled(format!("   {line}"), theme::faint()));
            } else if app.resettable().is_some() {
                left.push(Span::raw("   "));
                left.extend(hint("Ctrl+K", alpaa_engine::usage::said::use_reset()));
            }
        }
        // A folder that cannot be opened: named first, the line cut at its end where narrow.
        Some(TurnState::Waiting {
            folder: Some(folder),
            ..
        }) => {
            left.push(Span::styled(" △  ", theme::warning()));
            left.push(Span::styled(
                alpaa_engine::waiting::folder_line(folder),
                theme::faint(),
            ));
        }
        Some(TurnState::Waiting { .. }) => {
            left.push(Span::styled(" △  ", theme::warning()));
            left.push(Span::styled(texts::retrying(), theme::faint()));
        }
        // The version installed did not start: said once, until the first key.
        _ if app.put_back => {
            left.push(Span::styled(
                format!(
                    "{}{}",
                    " ".repeat(INSET),
                    alpaa_engine::versions::put_back_said()
                ),
                theme::faint(),
            ));
        }
        // What dictation says once it is done: after what the conversation itself says.
        _ if let Some(line) = app.dictation_note() => {
            left.push(Span::styled(
                format!("{}{line}", " ".repeat(INSET)),
                theme::faint(),
            ));
        }
        // A banked reset about to be spent: its seconds, and Ctrl+Z to keep it.
        _ if let Some((_, name, secs)) = app.reset_countdown() => {
            let what = alpaa_engine::usage::said::reset_soon_in()
                .replace("{name}", name)
                .replace("{s}", &secs.to_string());
            left.push(Span::styled(
                format!("{}{what}   ", " ".repeat(INSET)),
                theme::text(),
            ));
            left.extend(hint("Ctrl+Z", texts::undo()));
        }
        // What spending a reset came to, a moment.
        _ if let Some(line) = app.reset_line() => {
            left.push(Span::styled(
                format!("{}{line}", " ".repeat(INSET)),
                theme::faint(),
            ));
        }
        // What was just done can be undone, a moment (AGENTS.md §3: undo rather than confirm).
        _ if app.undo_offered().is_some() => {
            // Allocated: the count of presets removed in a row, said once per drawing.
            let many;
            let what = match app.undo_offered() {
                Some(
                    Undo::Folder { said, .. }
                    | Undo::Import { said, .. }
                    | Undo::Tidied { said, .. }
                    | Undo::Always { said, .. }
                    | Undo::Rules { said, .. }
                    | Undo::ReadyAgent { said, .. }
                    | Undo::Room { said, .. },
                ) => said.as_str(),
                Some(Undo::Detached { .. }) => alpaa_engine::subchats::track::track_detached(),
                Some(Undo::Wake { .. }) => alpaa_engine::wake::said::wake_stopped(),
                Some(Undo::Schedule { .. }) => alpaa_engine::schedules::said::schedule_removed(),
                Some(Undo::Preset(kept)) if kept.len() > 1 => {
                    many = alpaa_engine::presets::presets_removed_many()
                        .replace("{n}", &kept.len().to_string());
                    many.as_str()
                }
                Some(Undo::Preset(_)) => alpaa_engine::presets::preset_removed(),
                Some(Undo::Side { .. }) => alpaa_engine::side::said::side_cleared(),
                Some(Undo::File { .. }) => texts::file_removed(),
                Some(
                    Undo::Rest { said, .. } | Undo::Goal { said, .. } | Undo::Worklist { said, .. },
                ) => said,
                Some(Undo::Project { .. }) => texts::project_unpinned(),
                _ => texts::unpinned(),
            };
            left.push(Span::styled(
                format!("{}{what}   ", " ".repeat(INSET)),
                theme::text(),
            ));
            left.extend(hint("Ctrl+Z", texts::undo()));
        }
        // The editor's selection was asked and nothing came: why.
        // Why the last `/wake` set nothing, a preset saved.
        _ if let Some(line) = app.said_line.as_deref() => {
            left.push(Span::styled(
                format!("{}{line}", " ".repeat(INSET)),
                theme::faint(),
            ));
        }
        // A conversation's export on its way (`app::export`).
        _ if app.exporting => {
            left.push(Span::styled(
                format!(
                    "{}{}",
                    " ".repeat(INSET),
                    alpaa_engine::export::said::export_reading()
                ),
                theme::faint(),
            ));
        }
        // An item of a work list finished, a moment (`worklists`).
        _ if let Some(line) = app.worklist_note() => {
            left.push(Span::styled(
                format!("{}{line}", " ".repeat(INSET)),
                theme::faint(),
            ));
        }
        _ if let Some(line) = app.editor_line() => {
            left.push(Span::styled(
                format!("{}{line}", " ".repeat(INSET)),
                theme::faint(),
            ));
        }
        // "Work in a copy": being made, made, or why it could not be.
        _ if let Some(line) = app.copy_line() => {
            left.push(Span::styled(
                format!("{}{line}", " ".repeat(INSET)),
                theme::faint(),
            ));
            // A held setup: where its Prepare is (the palette).
            if app.copy_held() {
                left.push(Span::raw("   "));
                left.extend(hint("Ctrl+K", alpaa_engine::copies::said::prepare()));
            }
        }
        // A sync with no gesture of the conversation's repository: what it came to.
        _ if let Some(line) = app.sync_line() => {
            left.push(Span::styled(
                format!("{}{line}", " ".repeat(INSET)),
                theme::faint(),
            ));
        }
        // "Optimize the instructions": its files prepared, why it did nothing, or put back.
        _ if let Some(line) = app.optimize_line() => {
            left.push(Span::styled(
                format!("{}{line}", " ".repeat(INSET)),
                theme::faint(),
            ));
        }
        // An issue or a pull request being read (`/issue`), or why it could not be.
        _ if let Some(line) = app.forge_line() => {
            // Allocated: the line drawn, once per frame it shows.
            left.push(Span::styled(
                format!("{}{line}", " ".repeat(INSET)),
                theme::faint(),
            ));
        }
        // Another conversation's context, being read, or with nothing to give yet.
        _ if let Some(line) = app.context_line() => {
            left.push(Span::styled(
                format!("{}{line}", " ".repeat(INSET)),
                theme::faint(),
            ));
        }
        // The last call ran slower than the speed the conversation still asks for: why.
        _ if let Some(line) = app.slower_line() => {
            left.push(Span::styled(
                format!("{}{line}", " ".repeat(INSET)),
                theme::faint(),
            ));
        }
        // The machine's memory almost full: said, with where to see what the agents run.
        _ if let Some(line) = alpaa_engine::machine::said::pressed_line(app.load.load) => {
            pressed = true;
            left.push(Span::styled(
                format!("{}{line}   ", " ".repeat(INSET)),
                theme::faint(),
            ));
            left.extend(hint("Ctrl+K", alpaa_engine::machine::said::title()));
        }
        // The instructions offering themselves: a file too large, or one that grows fast.
        _ if let Some(line) = app.optimize_offer() => {
            left.push(Span::styled(
                format!("{}{line}", " ".repeat(INSET)),
                theme::faint(),
            ));
        }
        _ => {
            if let Some(folder) = app.folders().first() {
                left.push(Span::styled(
                    format!("{}{}", " ".repeat(INSET), folder.display()),
                    theme::faint(),
                ));
            }
        }
    }
    // The key of the one main action: queue what is typed while a reply is written (or send it
    // now), send now what waits, else the palette.
    let waiting = t.is_some_and(|t| !t.elsewhere) && !app.queue().is_empty();
    let typed = app.composer().is_some_and(|c| !c.is_empty());
    let calling = t.is_some_and(|t| {
        matches!(
            t.turn,
            Some(
                TurnState::Running | TurnState::Settling | TurnState::Waiting { in_call: true, .. }
            )
        )
    });
    // A card that waits on the user takes a message as its answer: Enter sends it then, and
    // declines the card for it (docs/CONNECTORS.md §6.3).
    let answers = calling && typed && app.card_takes_message(app.now);
    let right = if app.command_hint().is_some() {
        // Enter runs the line at once, whatever the turn does (`bang`).
        hint(texts::key_enter(), alpaa_engine::bang::said::run())
    } else if answers {
        hint(texts::key_enter(), texts::hint_by_message())
    } else if calling && typed {
        let both = super::hints(&[
            (texts::key_enter(), texts::hint_queue()),
            ("Ctrl+S", texts::hint_send_now()),
        ]);
        // A card that takes no message yet: Ctrl+S queues too, so it is not said.
        if app.approval().is_none() && spans_width(&left) + spans_width(&both) + 2 <= width {
            both
        } else {
            hint(texts::key_enter(), texts::hint_queue())
        }
    } else if waiting {
        hint("Ctrl+S", texts::hint_send_now())
    } else if pressed {
        // Ctrl+K is said on the left already, with where it leads.
        Vec::new()
    } else {
        hint("Ctrl+K", texts::hint_commands())
    };
    // Too narrow for both: what the conversation does comes first.
    let lw = spans_width(&left);
    let rw = spans_width(&right);
    if lw + rw + 2 > width {
        let mut used = 0;
        let mut out = Vec::new();
        for s in left {
            let sw = wrap::width(&s.content);
            if used + sw <= width {
                used += sw;
                out.push(s);
            } else {
                out.push(Span::styled(
                    wrap::truncate(&s.content, width - used),
                    s.style,
                ));
                break;
            }
        }
        return Line::from(out);
    }
    let mut spans = left;
    spans.push(Span::raw(" ".repeat(width - lw - rw)));
    spans.extend(right);
    Line::from(spans)
}
