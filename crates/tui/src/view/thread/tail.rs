//! What follows a thread's items, shared by the full screen and the terminal's own scrollback
//! (`written`): the cards that close it, the turn's waiting line or latest thought, that the
//! conversation is open elsewhere, and the notes said before a message.

use alpaa_engine::TurnState;
use ratatui::text::Line;

use super::super::{INSET, cards};
use super::cache::{quiet_linked, quiet_text};
use super::{shown_failure, thought_line};
use crate::app::{App, Focus, Thread, mode_label};
use crate::items::Item;
use crate::markdown::Links;
use crate::port::Port;
use crate::texts;

/// The cards that close the thread of conversation `id`, drawn: a failure, the approval its agent
/// waits on, its agent's questions; and whether messages wait in its queue.
pub(super) struct Ends {
    pub failure: Option<(Vec<Line<'static>>, Links)>,
    pub approval: Option<cards::Asked>,
    pub decisions: Option<(Vec<Line<'static>>, Links)>,
    pub queued: bool,
}

pub(super) fn ends<P: Port>(app: &App<P>, id: &str, width: usize) -> Ends {
    let failure = app
        .threads
        .get(id)
        .and_then(|t| shown_failure(t).map(|f| cards::failure(f, &app.connectors, width)));
    let approval = app.approval().map(|a| {
        // Its keys answer it now (else the card says how to reach it).
        let reachable = app.focus == Focus::Approval || app.card_ready(app.now);
        cards::approval(
            a,
            app.approvals_waiting().saturating_sub(1),
            app.choice,
            reachable,
            app.threads.get(id).is_some_and(|t| t.at_work()),
            width,
        )
    });
    let queued = app.meta(id).is_some_and(|m| !m.queue.is_empty());
    // The agent's questions, in a card under the thread (`decisions`).
    let decisions = match app.questions_shown() {
        [] => None,
        sets => Some(super::super::decisions::card_lines(sets, width)),
    };
    Ends {
        failure,
        approval,
        decisions,
        queued,
    }
}

/// Until the reply's first whole words (`no_reply`), the turn's verb and timer; the latest
/// thought under them while the model thinks. Not while its agent waits on the user
/// (`approval`): its card says so. `clock`: now in ms, the frame, whether nothing moves.
pub(super) fn turn_lines(
    t: &Thread,
    id: &str,
    no_reply: bool,
    approval: bool,
    (now_ms, frame, still): (i64, usize, bool),
    width: usize,
) -> (Vec<Line<'static>>, Links) {
    let at_work = matches!(t.turn, Some(TurnState::Running | TurnState::Settling));
    let mut thinking = match at_work && !approval && no_reply {
        true => super::super::waiting::line(id, &t.roots, t.began, now_ms, frame, still),
        false => Vec::new(),
    };
    // A copy leaves out the thought's bar, as it leaves out a quote's.
    let mut thinking_links = Links::default();
    if no_reply && t.streaming.is_empty() {
        let thought = thought_line(&t.thinking, width);
        if !thought.is_empty() {
            thinking_links
                .leads
                .push((thinking.len(), (INSET + 2) as u16));
        }
        thinking.extend(thought);
    }
    (thinking, thinking_links)
}

/// That the conversation is open in another a1pa process, and what waits meanwhile.
pub(super) fn elsewhere_lines(t: &Thread, queued: bool, width: usize) -> Vec<Line<'static>> {
    if !t.elsewhere {
        return Vec::new();
    }
    let mut lines = quiet_text(texts::elsewhere(), width);
    if queued {
        lines.extend(quiet_text(texts::elsewhere_held(), width));
    }
    lines
}

/// Notes said before a message, by its index, in their order: the last automatic switch, a mode
/// the agent fell back to, where Smart-Compact went off or on (`turned`), before the message
/// sent next (docs/MEMORY.md §9 bis).
pub(super) fn notes_of(
    t: &Thread,
    turned: &[alpaa_engine::smart::Turned],
    width: usize,
) -> Vec<(u64, (Vec<Line<'static>>, Links))> {
    let turned = alpaa_engine::smart::placed(turned, t.loaded_from, |at| {
        let k = t.items.partition_point(|i| i.first() < at);
        t.items[k..]
            .iter()
            .find(|i| matches!(i, Item::User { .. }))
            .map(Item::first)
    });
    // Owned: a few notes, their lines kept for this drawing.
    let mut notes: Vec<(u64, (Vec<Line<'static>>, Links))> = Vec::new();
    if let Some((at, line)) = &t.switched {
        notes.push((*at, quiet_linked("◇", line, width)));
    }
    if let Some((at, mode)) = t.ran_in {
        let line = texts::ran_in().replace("{mode}", mode_label(mode));
        notes.push((at, quiet_linked("◇", &line, width)));
    }
    for &(at, on) in &turned {
        let line = if on {
            texts::smart_turned_on()
        } else {
            texts::smart_turned_off()
        };
        notes.push((at, quiet_linked("◇", line, width)));
    }
    // Under a window around a far message, what is said past it is not drawn.
    if let Some(to) = t.loaded_to {
        notes.retain(|(at, _)| *at < to);
    }
    notes.sort_by_key(|(at, _)| *at);
    notes
}
