//! A turn's steps unfolded (Ctrl+O), under their folded line: one quiet line per call, what it
//! did and on what, then what the calls changed, file by file, each with its lines gained and
//! lost and its changes (`alpaa_engine::activity::unfold`, the window's own). Nothing more
//! shows for steps that changed nothing.

use std::collections::BTreeMap;
use std::path::PathBuf;

use alpaa_engine::Root;
use alpaa_engine::activity::said::changes_more;
use alpaa_engine::activity::unfold::{self, sign};
use alpaa_engine::changes::Mark;
use ratatui::style::Style;
use ratatui::text::{Line, Span};

use super::INSET;
use crate::markdown::Links;
use crate::{theme, wrap};

/// The calls' lines start under the folded line's text (past its mark), the changes' lines a
/// little further in.
const CALLS: usize = INSET + 2;
const CHANGES: usize = CALLS + 2;

/// What the steps `first..=last` of `roots` did, call by call, and changed, at `width`; the
/// paths from the conversation's `folders`. The pages a web search read are links (`Links`).
pub fn unfolded(
    roots: &BTreeMap<u64, Root>,
    (first, last): (u64, u64),
    live: bool,
    folders: &[PathBuf],
    width: usize,
) -> (Vec<Line<'static>>, Links) {
    let mut links = Links::default();
    let steps = || roots.range(first..=last).map(|(_, r)| r);
    // A few spaces a line: a span owns its text.
    let pad = |n: usize| Span::raw(" ".repeat(n));
    // The lines, kept by the thread's cache until a call comes or the width changes.
    let mut out = Vec::new();
    for call in unfold::lines(steps(), live) {
        out.extend(wrap::wrap_plain(
            &call.line,
            theme::faint(),
            width,
            &[pad(CALLS)],
            &[pad(CALLS + 2)],
        ));
        // The pages its web search read, all of them (unfolded, they were asked for): each its
        // title and its address, a link the terminal opens, Ctrl and a click, and "Ouvrir un
        // lien".
        for source in &call.sources {
            // Owned: the line drawn, once per drawing of the turn.
            let page = match &source.title {
                Some(title) => format!("{title}  {}", source.url),
                None => source.url.clone(),
            };
            let (lines, linked) = crate::markdown::plain_linked(
                &page,
                theme::faint(),
                width,
                &[pad(CALLS + 2)],
                &[pad(CALLS + 4)],
            );
            links.put_below(linked, out.len(), 0);
            out.extend(lines);
        }
    }
    let room = width.saturating_sub(CHANGES);
    let on_code = |style: Style| {
        if theme::code_has_background() {
            theme::code().patch(style)
        } else {
            style
        }
    };
    for file in unfold::changed(steps(), folders) {
        out.push(Line::default());
        // The counts first, the path cut from its start to the room they leave: its end, the
        // file, is what tells it apart. Each a short text its span owns.
        let added = (file.added > 0).then(|| format!(" +{}", file.added));
        let removed = (file.removed > 0).then(|| format!(" \u{2212}{}", file.removed));
        let counts: usize = added.iter().chain(&removed).map(|c| wrap::width(c)).sum();
        let mut head = vec![
            pad(CALLS),
            Span::styled(
                wrap::truncate_start(&file.path, width.saturating_sub(CALLS + counts)),
                theme::text(),
            ),
        ];
        head.extend(added.map(|a| Span::styled(a, theme::diff_add())));
        head.extend(removed.map(|r| Span::styled(r, theme::diff_remove())));
        out.push(Line::from(head));
        for l in &file.lines {
            let style = match l.mark {
                Mark::Added => theme::diff_add(),
                Mark::Removed => theme::diff_remove(),
                Mark::Kept => theme::faint(),
            };
            // The line as drawn, its sign first and a tab as four cells (a cell holds no tab):
            // built once per drawing of the turn, then cut to the room, as an editor's column
            // (a line of code is never wrapped).
            let mut text = String::with_capacity(l.text.len() + 4);
            text.push(sign(l.mark));
            text.push(' ');
            for c in l.text.chars() {
                match c {
                    '\t' => text.push_str("    "),
                    c => text.push(c),
                }
            }
            let text = wrap::truncate(&text, room);
            out.push(Line::from(vec![
                pad(CHANGES),
                Span::styled(text, on_code(style)),
            ]));
        }
        if file.more > 0 {
            // Its count in its words, once per drawing.
            let more = changes_more().replace("{n}", &file.more.to_string());
            out.push(Line::from(vec![
                pad(CHANGES),
                Span::styled(wrap::truncate(&more, room), theme::faint()),
            ]));
        }
    }
    (out, links)
}
