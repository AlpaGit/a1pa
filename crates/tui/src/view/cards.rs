//! What rises on a surface in the thread, a bar at its left: a message of the user's (the
//! accent's bar), a failure that needs the user (the failure's bar), an approval the coding agent
//! waits on (the accent's bar, its answers at the bottom).

use alpaa_core::{Approval, Need};
use alpaa_engine::{ConnectorView, Failure, FailureKind};
use ratatui::style::Style;
use ratatui::text::{Line, Span};

use super::{BAR, INSET, hint, hints, on_surface, spans_width};
use crate::app::ANSWERS;
use crate::markdown::{self, Links};
use crate::{texts, theme, wrap};

/// Lines of an approval's action shown at most; the others are counted.
const WHAT: usize = 8;

/// `body` on a surface, `bar` at its left, a line of air above and below. The body's lines are
/// already cut to `width - INSET - 2`.
pub fn card(body: Vec<Line<'static>>, width: usize, bar: Style) -> Vec<Line<'static>> {
    let surface = theme::panel();
    let row = |spans: Vec<Span<'static>>| {
        let mut all = vec![Span::styled(BAR, bar), Span::raw(" ".repeat(INSET - 1))];
        all.extend(spans);
        on_surface(Line::from(all), width, surface)
    };
    let mut out = vec![row(Vec::new())];
    out.extend(body.into_iter().map(|l| row(l.spans)));
    out.push(row(Vec::new()));
    out
}

/// What a copy leaves out of a card of `lines` lines (`card`): its lines of air, which hold its
/// bar only.
pub fn air(lines: usize) -> Links {
    Links {
        // Owned: two leads.
        leads: vec![(0, u16::MAX), (lines.saturating_sub(1), u16::MAX)],
        ..Links::default()
    }
}

/// `text` cut for the card's room `w`, added to `body`, and where it was cut kept in `cuts`, as
/// lines of `body`, for a copy to join again.
fn wrapped_into(
    body: &mut Vec<Line<'static>>,
    cuts: &mut Vec<wrap::Cut>,
    text: &str,
    style: Style,
    w: usize,
) {
    // Allocated: the text as a span, owned by the lines.
    let span = Span::styled(text.to_string(), style);
    let wrapped = wrap::wrap_tagged([(&span, None)], w, &[], &[]);
    let base = body.len();
    cuts.extend(wrapped.cuts.into_iter().map(|c| wrap::Cut {
        line: c.line + base,
        ..c
    }));
    body.extend(wrapped.lines);
}

/// What a copy leaves out of a card of `lines` lines whose body lines `decor` only decorate, where
/// its other body lines start past their decoration (`leads`), and where its body was cut
/// (`cuts`), all as lines of the body: its air, those lines, the cuts joined.
fn card_links(
    lines: usize,
    decor: Vec<usize>,
    leads: Vec<(usize, u16)>,
    cuts: Vec<wrap::Cut>,
) -> Links {
    let mut links = air(lines);
    // The body's lines are one further down the card, past its bar and inset.
    let inset = INSET as u16;
    links
        .leads
        .extend(decor.into_iter().map(|b| (b + 1, u16::MAX)));
    links.leads.extend(
        leads
            .into_iter()
            .map(|(b, c)| (b + 1, c.saturating_add(inset))),
    );
    links.cuts = cuts
        .into_iter()
        .map(|c| wrap::Cut {
            line: c.line + 1,
            ..c
        })
        .collect();
    links
}

/// The room for a card's text.
pub fn room(width: usize) -> usize {
    width.saturating_sub(INSET + 2).max(1)
}

/// A message of the user's, and its links (the web addresses in it).
pub fn user(text: &str, width: usize) -> (Vec<Line<'static>>, Links) {
    let (body, found) =
        markdown::plain_linked(text.trim_end(), theme::text(), room(width), &[], &[]);
    // On the card: under its line of air, after its bar and inset.
    let lines = card(body, width, theme::accent());
    let mut links = air(lines.len());
    links.put_below(found, 1, INSET as u16);
    (lines, links)
}

/// A failure in place (AGENTS.md §3): a sentence, the provider's own words, what to do; and what
/// a copy leaves out of it (its air, the key that acts and the line above it), its sentences cut
/// for the width joined again.
pub fn failure(
    f: &Failure,
    connectors: &[ConnectorView],
    width: usize,
) -> (Vec<Line<'static>>, Links) {
    let several = connectors.len() > 1;
    let account = f
        .connector
        .as_ref()
        .and_then(|id| connectors.iter().find(|c| &c.config.id == id))
        .is_some_and(|c| c.config.kind.signs_in());
    let pick = ("Ctrl+P", texts::hint_pick());
    let (text, action): (&str, Option<(&str, &str)>) = match f.kind {
        FailureKind::Auth if account => (
            texts::failure_auth(),
            Some(("Ctrl+R", texts::hint_reconnect())),
        ),
        FailureKind::Auth => (texts::failure_auth(), Some(pick)),
        FailureKind::Limit => (texts::failure_limit(), several.then_some(pick)),
        FailureKind::Credit => (texts::failure_credit(), several.then_some(pick)),
        FailureKind::Down => (texts::failure_down(), None),
        FailureKind::Unknown => (texts::failure_unknown(), None),
        FailureKind::Cut => (texts::failure_cut(), None),
        FailureKind::Refused => (texts::failure_refused(), Some(pick)),
        FailureKind::NoConnector if connectors.is_empty() => (texts::failure_no_connector(), None),
        FailureKind::NoConnector => (texts::failure_no_connector(), Some(pick)),
        FailureKind::Disk => (texts::failure_disk(), None),
        FailureKind::Unreadable => (texts::failure_unreadable(), None),
        FailureKind::Missing => (texts::failure_missing(), several.then_some(pick)),
    };
    // A folder of the conversation that cannot be opened, its wait stopped: named, its dialog
    // the action (another folder, or none). a1pa's own sentence: no words under it.
    // Allocated: the sentence with its folder, once per drawing.
    let gone = f
        .folder
        .as_deref()
        .map(alpaa_engine::waiting::folder_gone_line);
    let (text, action) = match &gone {
        Some(line) => (line.as_str(), Some(("Ctrl+D", texts::hint_folder()))),
        None => (text, action),
    };
    let w = room(width);
    // Allocated: the card's lines, and for a copy where they were cut and which only decorate.
    let mut body = Vec::new();
    let mut cuts = Vec::new();
    let mut decor = Vec::new();
    let strong = theme::text().patch(theme::strong());
    wrapped_into(&mut body, &mut cuts, text, strong, w);
    let words = match gone.is_some() {
        true => String::new(),
        false => texts::clean(f.text.trim()),
    };
    if !words.is_empty() {
        wrapped_into(&mut body, &mut cuts, &words, theme::faint(), w);
    }
    if f.kind == FailureKind::NoConnector && connectors.is_empty() {
        let add = texts::hint_add_connector();
        wrapped_into(&mut body, &mut cuts, add, theme::faint(), w);
    }
    // The connector's CLI at a version a1pa cannot work with: said on the turn it failed, with
    // its update.
    let cli = f
        .connector
        .as_ref()
        .and_then(|id| connectors.iter().find(|c| &c.config.id == id))
        .and_then(|c| c.cli.as_ref());
    if let Some(view) = cli {
        let said = alpaa_engine::clis::said(view);
        wrapped_into(&mut body, &mut cuts, &said, theme::text(), w);
    }
    // Built for the hint below: the update names its CLI.
    let updating = cli.is_some_and(|v| v.state == alpaa_engine::clis::CliState::Updating);
    let update = cli.filter(|v| v.update.is_some()).map(|v| match updating {
        true => texts::cli_updating().replace("{cli}", &v.name),
        false => texts::action_update_cli().replace("{cli}", &v.name),
    });
    if let Some(update) = &update {
        body.push(Line::default());
        // Under way, said in its place: no key to press. A key to press only decorates a copy.
        if !updating {
            decor.extend([body.len() - 1, body.len()]);
        }
        body.push(match updating {
            true => Line::styled(update.clone(), theme::faint()),
            false => Line::from(hint("Ctrl+K", update)),
        });
    } else if let Some((key, what)) = action {
        decor.extend([body.len(), body.len() + 1]);
        body.push(Line::default());
        // Signed out with other connectors: signing in again, or another account at once
        // (docs/CONNECTORS.md §5.3).
        body.push(Line::from(match f.kind {
            FailureKind::Auth if account && several => {
                hints(&[(key, what), ("Ctrl+P", texts::hint_other_account())])
            }
            _ => hint(key, what),
        }));
    }
    let lines = card(body, width, theme::alert());
    let links = card_links(lines.len(), decor, Vec::new(), cuts);
    (lines, links)
}

/// An approval the coding agent waits on, drawn: its lines, where each answer sits (its line among
/// the card's, its first cell and its width), and what a copy leaves out.
pub struct Asked {
    pub lines: Vec<Line<'static>>,
    pub answers: Vec<(usize, usize, usize)>,
    pub links: Links,
}

/// An approval the coding agent waits on: what it would do, why, and the answers, the one
/// `choice` highlighted. `waiting`: approvals behind it. `reachable`: its keys answer it now
/// (else the hint says how to reach it). A copy takes what it would do and why: its mark, its
/// title, a command's `$`, the lines counted, the answers and their keys are left out, a line
/// cut for the width joined again.
pub fn approval(
    a: &Approval,
    waiting: usize,
    choice: usize,
    reachable: bool,
    // Its call runs: a message written now declines it (none kept for background work, none
    // posed again after a restart).
    answered_by_message: bool,
    width: usize,
) -> Asked {
    let w = room(width);
    let title = match a.need {
        Need::Command => texts::approval_command(),
        Need::Edit => texts::approval_edit(),
        Need::Read => texts::approval_read(),
        Need::Other => texts::approval_other(),
    };
    let mut head = vec![
        Span::styled("△ ", theme::warning()),
        Span::styled(title.to_string(), theme::text().patch(theme::strong())),
    ];
    let mut right = a.tool.clone();
    if waiting > 0 {
        let more = texts::approval_more().replace("{n}", &waiting.to_string());
        right = if right.is_empty() {
            more
        } else {
            format!("{right}   {more}")
        };
    }
    let used = spans_width(&head);
    if used + 2 + wrap::width(&right) <= w {
        head.push(Span::raw(" ".repeat(w - used - wrap::width(&right))));
        head.push(Span::styled(right, theme::faint()));
    }
    let mut body = vec![Line::from(head), Line::default()];
    // For a copy, as lines of `body`: those of decoration only (the title and the air under it,
    // the lines counted, the answers), where the others start past their decoration, the lines
    // cut for the width. Owned: a few numbers a line, a dozen lines at most.
    let mut decor: Vec<usize> = vec![0, 1];
    let mut leads: Vec<(usize, u16)> = Vec::new();
    let mut cuts: Vec<wrap::Cut> = Vec::new();
    let lines: Vec<&str> = a.what.trim_end().lines().collect();
    // A command as one types it at a prompt; a change in the diff's colors.
    // Allocated: the command's prompt mark, and the indents of its next lines, made once.
    let lead: Vec<Span<'static>> = match a.need {
        Need::Command => vec![Span::styled("$ ", theme::faint())],
        _ => Vec::new(),
    };
    let aligned = [Span::raw(" ".repeat(super::spans_width(&lead)))];
    let rest = [Span::raw(" ".repeat(super::spans_width(&lead) + 2))];
    for (k, line) in lines.iter().take(WHAT).enumerate() {
        // The diff's colors on its signs: the text stays the text's, readable on every palette.
        // Allocated: the line with its tabs as spaces, moved into its spans.
        let line = line.replace('\t', "    ");
        let sign = match line.chars().next() {
            Some('+') if !line.starts_with("+++") => Some(theme::diff_add()),
            Some('-') if !line.starts_with("---") => Some(theme::diff_remove()),
            _ => None,
        };
        let spans = match sign {
            Some(style) => vec![
                Span::styled(line[..1].to_string(), style.patch(theme::strong())),
                Span::styled(line[1..].to_string(), theme::text()),
            ],
            None if line.starts_with("@@") => vec![Span::styled(line, theme::faint())],
            None => vec![Span::styled(line, theme::text())],
        };
        // A command's next lines line up after its "$ "; a line cut goes on a little further in.
        let first: &[Span<'static>] = if k == 0 { &lead } else { &aligned };
        let wrapped = wrap::wrap_tagged(spans.iter().map(|s| (s, None)), w, first, &rest);
        let base = body.len();
        let start = u16::try_from(super::spans_width(&lead)).unwrap_or(0);
        for j in 0..wrapped.lines.len() {
            leads.push((base + j, if j == 0 { start } else { start + 2 }));
        }
        cuts.extend(wrapped.cuts.into_iter().map(|c| wrap::Cut {
            line: c.line + base,
            ..c
        }));
        body.extend(wrapped.lines);
    }
    if lines.len() > WHAT {
        // Copied too: a command cut short never pastes as if it were whole.
        let more = texts::more_lines().replace("{n}", &(lines.len() - WHAT).to_string());
        body.push(Line::styled(format!("… {more}"), theme::faint()));
    }
    if let Some(why) = a.why.as_ref().map(|w| texts::clean(w.trim()))
        && !why.is_empty()
    {
        body.push(Line::default());
        wrapped_into(&mut body, &mut cuts, &why, theme::faint(), w);
    }
    // What its turn's leave would cover when a1pa knows it, then that a message written now
    // answers it too, declined: a1pa's words, left out of a copy as the answers are.
    let words = body.len();
    if let Some(covers) = alpaa_engine::approval::covers(a) {
        body.push(Line::default());
        wrapped_into(&mut body, &mut cuts, &covers, theme::faint(), w);
    }
    if answered_by_message {
        body.push(Line::default());
        wrapped_into(
            &mut body,
            &mut cuts,
            alpaa_engine::approval::approval_instead(),
            theme::faint(),
            w,
        );
    }
    decor.extend(words..body.len());
    body.push(Line::default());
    // The answers on one line, one under the other where they do not fit; then the keys.
    let pills: Vec<Span<'static>> = [
        texts::answer_allow(),
        texts::answer_turn(),
        texts::answer_deny(),
    ]
    .iter()
    .take(ANSWERS.len())
    .enumerate()
    .map(|(k, label)| {
        let style = if k == choice {
            theme::chosen()
        } else {
            theme::text()
        };
        Span::styled(format!(" {label} "), style)
    })
    .collect();
    let in_line = spans_width(&pills) + 2 * (pills.len() - 1) <= w;
    let mut at = Vec::new();
    let mut rows: Vec<Vec<Span<'static>>> = Vec::new();
    for pill in pills {
        let pw = wrap::width(&pill.content);
        match rows.last_mut() {
            Some(row) if in_line => {
                let x = INSET + spans_width(row) + 2;
                row.push(Span::raw("  "));
                row.push(pill);
                at.push((body.len(), x, pw));
            }
            _ => {
                at.push((body.len() + rows.len(), INSET, pw));
                rows.push(vec![pill]);
            }
        }
    }
    // The keys, as many as fit: Enter's first.
    let choices: Vec<Vec<Span<'static>>> = if reachable {
        vec![
            hints(&[
                ("←→", texts::hint_choose()),
                (texts::key_enter(), texts::hint_confirm()),
            ]),
            hint(texts::key_enter(), texts::hint_confirm()),
        ]
    } else {
        vec![hint("Tab", texts::hint_answer())]
    };
    if let Some(last) = rows.last_mut() {
        let used = spans_width(last);
        if let Some(keys) = choices.into_iter().find(|k| used + 3 + spans_width(k) <= w) {
            last.push(Span::raw(" ".repeat(w - used - spans_width(&keys))));
            last.extend(keys);
        }
    }
    decor.extend(body.len()..body.len() + rows.len());
    body.extend(rows.into_iter().map(Line::from));
    // The card's lines: its air, then the body's (each one line further down).
    let answers = at
        .into_iter()
        .map(|(line, x, w)| (line + 1, x, w))
        .collect();
    let lines = card(body, width, theme::accent());
    let links = card_links(lines.len(), decor, leads, cuts);
    Asked {
        lines,
        answers,
        links,
    }
}
