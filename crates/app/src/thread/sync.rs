//! The rows kept in step with the model: an event costs what changed, never what is loaded
//! (AGENTS.md §8), and the list keeps its measurements and the reader's place.

use alpaa_engine::{FailureKind, TurnState};
use gpui::{App, Context, SharedString, px};

use super::shape::{Rows, Shape, Splice};
use super::{ThreadView, marks};
use crate::model::{Item, Thread};

/// What a turn logged means for the view.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum TurnNews {
    Nothing,
    /// One that started while the conversation was not shown: noted, the reader comes back to
    /// where they were.
    Seen(u64),
    /// Anchored at the top; brought into view when the user just sent it or reads at the end
    /// (one leaving the queue on its own leaves a reader where they are).
    Anchor {
        first: u64,
        bring: bool,
    },
}

/// What the turn the model says started last (`Thread::turn_start`) means, given the one seen.
pub(super) fn turn_news(
    seen: Option<u64>,
    start: Option<(u64, bool)>,
    switched: bool,
    following: bool,
) -> TurnNews {
    match start {
        Some((first, _)) if seen == Some(first) => TurnNews::Nothing,
        Some((first, _)) if switched => TurnNews::Seen(first),
        Some((first, sent)) => TurnNews::Anchor {
            first,
            bring: sent || following,
        },
        None => TurnNews::Nothing,
    }
}

/// What a sync found, applied once the model is no longer borrowed.
struct Found {
    /// The rows were built again (a conversation shown, its items replaced wholesale).
    full: bool,
    bring: bool,
    splices: Vec<Splice>,
    /// Replies whose text may have grown.
    refresh: Vec<(u64, SharedString)>,
    waiting: Option<i64>,
    at_work: bool,
}

impl ThreadView {
    /// Whether the window's text selection is in one of its replies.
    pub(super) fn holds_selection(&self, cx: &App) -> bool {
        alpaa_ui::markdown::select::held(cx).is_some_and(|held| {
            held == self.live
                || self.markdowns.shown().any(|(_, m)| *m == held)
                || self.tool_details.borrow().values().any(|(_, m)| *m == held)
        })
    }

    /// Its pane closes: where it was read is kept for wherever the conversation shows next, and
    /// a selection in it goes (nothing would show it, Escape and the copy would act on it).
    pub fn let_go(&mut self, cx: &mut Context<Self>) {
        self.keep_place(cx);
        if self.holds_selection(cx) {
            alpaa_ui::markdown::clear_selection(cx);
        }
    }

    /// Brings the rows in step with the conversation shown (`switched`: another one now).
    pub(super) fn sync(&mut self, switched: bool, cx: &mut Context<Self>) {
        if switched {
            if let Some(left) = self.id.clone() {
                self.remember(left, cx);
            }
            // Copied: the rows follow it until the pane shows another.
            self.id = self.model.read(cx).pane_conv(self.pane).cloned();
            self.markdowns.show(self.id.as_deref());
            // What was selected in the conversation left is not this one's to copy or quote (a
            // selection in another pane stays).
            if self.holds_selection(cx) {
                alpaa_ui::markdown::clear_selection(cx);
            }
            self.versions.clear();
            // Steps unfolded belong to the conversation left, and what its questions' block kept.
            self.open_steps.clear();
            self.step_open.clear();
            self.folds.forget();
            self.forget_cards();
            self.step_changes.borrow_mut().clear();
            self.step_lines.borrow_mut().clear();
            self.tool_toggles.clear();
            self.tool_details.borrow_mut().clear();
            // The commands its replies offer: its own templates, its own CLI.
            self.sync_commands(cx);
        }
        let model = self.model.clone();
        let was_live = self.shows_live;
        let found = {
            let model = model.read(cx);
            let thread = self.id.as_ref().and_then(|id| model.threads.get(id));
            let decisions = self.decisions_in(model);
            let view = model.engine.thread_view();
            thread.map(|t| {
                let note = marks::waiting(model, self.id.as_deref(), t);
                let refolded = self.folds.lay_out(view, t);
                (refolded, self.find(t, switched, note, decisions))
            })
        };
        let (refolded, found) = match found {
            Some((refolded, found)) => (refolded, Some(found)),
            None => (false, None),
        };
        if was_live && !self.shows_live {
            // The reply written is drawn by its own entity now: the selection made while it
            // was written goes, rather than stay where it no longer shows.
            self.live.update(cx, |m, cx| m.clear_selection(cx));
        }
        let Some(found) = found else {
            if !self.rows.is_empty() || switched {
                self.rows = Rows::default();
                self.list.reset(0);
            }
            self.epoch = None;
            self.count_down(None, cx);
            self.pulse(false, cx);
            cx.notify();
            return;
        };
        if found.full || found.bring {
            self.stop_glide();
        }
        if found.full {
            self.list.reset(self.rows.len());
            if switched {
                self.enter(cx);
            } else if found.bring {
                self.set_following(true, cx);
            }
        } else if found.bring {
            // The turn just sent comes into view, at the top.
            self.list.reset(self.rows.len());
            self.set_following(true, cx);
        } else {
            // The list sits at its end without following it (a window's end, or the end the
            // window just reached): the reader's place is held as a position, so rows loaded
            // after it leave them where they are.
            if !self.following && self.following_end() {
                self.pin_top();
            }
            // Rows changed in place (a reply logged, a step folded, the turn's content) are not
            // told: GPUI measures a shown row again at every frame, and one out of view once it
            // shows. A splice would forget its height until the next frame, and a wheel turned
            // meanwhile would be counted from a list without it: the view would jump.
            for (range, count) in found.splices {
                self.splice_rows(range, count);
            }
        }
        for (first, text) in found.refresh {
            if let Some(md) = self.markdowns.get(first).cloned()
                && md.read(cx).source().len() != text.len()
            {
                md.update(cx, |m, cx| m.set_source(text.to_string(), cx));
            }
        }
        // Turns folded or unfolded in place: their rows measured again (those out of view too,
        // the reader kept where they are), the cursor and a selection off what folded.
        if refolded && !found.full {
            let n = self.rows.len();
            self.splice_rows(0..n, n);
            self.folded(cx);
        }
        self.count_down(found.waiting, cx);
        self.pulse(found.at_work, cx);
        self.follow_live(cx);
        if switched {
            self.restore_place(cx);
        }
        cx.notify();
    }

    /// What changed in the thread shown, and the rows brought in step with it.
    fn find(&mut self, t: &Thread, switched: bool, note: Option<u64>, decisions: bool) -> Found {
        // While the coding agent waits on the user with nothing written yet, its card says so:
        // no "at work" dot above it.
        let asking = super::asks::waits_silent(t);
        let at_work = matches!(t.turn, Some(TurnState::Running | TurnState::Settling)) && !asking;
        // What is being written and why it failed belong to the end, not to a window.
        let live = !t.windowed() && (t.running() || !t.streaming.is_empty()) && !asking;
        // The waiting line's pulse and timer only where the line is drawn (not in a window).
        let at_work = at_work && live;
        let retrying = matches!(t.turn, Some(TurnState::Waiting { .. }));
        let failed = t.failure.as_ref().is_some_and(|f| match f.kind {
            FailureKind::Limit | FailureKind::Down | FailureKind::Unknown => !retrying,
            _ => true,
        });
        let failure = failed && !t.windowed() && !matches!(t.turn, Some(TurnState::Running));
        let waiting = match t.turn {
            Some(TurnState::Waiting {
                limit: true,
                until: Some(at),
                ..
            }) => Some(at),
            _ => None,
        };
        let id = self.id.clone().unwrap_or_default();
        let mut bring = false;
        match turn_news(
            self.turns.get(&id).copied(),
            t.turn_start,
            switched,
            self.following,
        ) {
            TurnNews::Nothing => {}
            TurnNews::Seen(first) => {
                // Turns came while it was not shown: the one sent here before is history now,
                // never one row holding all that came after it.
                self.turns.insert(id.clone(), first);
                self.anchors.remove(&id);
            }
            TurnNews::Anchor { first, bring: b } => {
                self.turns.insert(id.clone(), first);
                self.anchors.insert(id.clone(), first);
                // Room under it for its message to sit at the top; a reader elsewhere leaves
                // none (`trim_room`).
                self.room = super::room::Room::Full;
                bring = b;
            }
        }
        let anchor = self
            .anchors
            .get(&id)
            .copied()
            .filter(|a| t.item_index(*a).is_some());
        // No turn row: no room under one.
        if anchor.is_none() {
            self.room = super::room::Room::Gone;
        }
        // The turn seen at work ended: its room stays what the view shows now, so a window made
        // taller afterwards never makes the blank under the reply grow.
        if t.running() {
            self.room_live = true;
        } else if t.streaming.is_empty() && std::mem::take(&mut self.room_live) {
            self.room = self
                .room
                .frozen((self.list_height.get() - self.list_top()).max(px(0.)));
        }
        let shape = Shape {
            items: &t.items,
            note,
            anchor,
            elsewhere: t.elsewhere,
            live,
            decisions: decisions && !t.windowed(),
            failure,
        };
        let text = |first: u64| match t.item_index(first).map(|k| &t.items[k]) {
            Some(Item::Agent { text, .. } | Item::Other { text, .. }) => {
                Some((first, text.clone()))
            }
            // The bubble draws its own words, the files that end its text drawn as chips.
            Some(Item::User { text, files, .. }) => Some((
                first,
                match (
                    files,
                    alpaa_engine::questions::said::read(alpaa_core::Kind::User, text),
                ) {
                    // Allocated: the words alone, for a message that ends with files.
                    (Some(f), _) => crate::model::own_words(text, Some(f)).to_string().into(),
                    // The answers to the agent's questions, as a1pa made the message: in the
                    // interface's words. Allocated: the text shown, once per message.
                    (None, Some(said)) => alpaa_engine::questions::said::shown(&said).into(),
                    (None, None) => text.clone(),
                },
            )),
            _ => None,
        };
        let full = switched || self.epoch != Some(t.epoch);
        let mut splices = Vec::new();
        let refresh: Vec<(u64, SharedString)>;
        if full {
            self.rows.build(&shape);
            // Windowed history gives back its details with its journal pages, never keeping
            // tool bodies for the lifetime of a conversation.
            self.tool_details
                .borrow_mut()
                .retain(|first, _| t.roots.contains_key(first));
            self.tool_toggles
                .retain(|first| t.roots.contains_key(first));
            self.step_open
                .retain(|first, _| t.roots.contains_key(first));
            // Replies kept from before: those no longer held go, the others are brought up to
            // date (their message may have grown meanwhile).
            self.markdowns
                .retain(|first, _| t.item_index(first).is_some());
            refresh = self
                .markdowns
                .shown()
                .filter_map(|(f, _)| text(f))
                .collect();
        } else {
            let (s, gone) = self.rows.update(&shape);
            splices = s;
            for first in gone {
                self.markdowns.remove(first);
            }
            // The turn's row went or started over: the replies it held and no longer loaded go.
            if anchor != self.anchor {
                self.markdowns
                    .retain(|first, _| t.item_index(first).is_some());
            }
            // The items rebuilt since the last look: their text may have grown (all of them,
            // should more edits have come than the model names).
            refresh = if self.seen_rev.saturating_add(1) < t.grown_from {
                self.markdowns
                    .shown()
                    .filter_map(|(f, _)| text(f))
                    .collect()
            } else {
                t.grown
                    .iter()
                    .rev()
                    .take_while(|(rev, _)| *rev > self.seen_rev)
                    .filter_map(|(_, f)| text(*f))
                    .collect()
            };
        }
        self.epoch = Some(t.epoch);
        self.seen_rev = t.rev;
        self.shows_live = live;
        self.shows_failure = failure;
        self.shows_decisions = shape.decisions;
        self.anchor = anchor;
        self.in_window = t.windowed();
        Found {
            full,
            bring,
            splices,
            refresh,
            waiting,
            at_work,
        }
    }

    /// A conversation shown: its reply being written drawn from scratch, and back where the user
    /// left it (in this run, else an earlier one), or at the end.
    fn enter(&mut self, cx: &mut Context<Self>) {
        self.live_len = 0;
        self.live_gen = 0;
        self.thinking_len = 0;
        self.live
            .update(cx, |m, cx| m.set_source(String::new(), cx));
        let id = self.id.clone();
        // The place kept last, from this pane or another one that showed it since (every place
        // left is kept there at once); this view's own copy if none.
        let at = id.as_ref().and_then(|id| {
            self.model
                .read(cx)
                .engine
                .reading(id)
                .or_else(|| self.positions.get(id).copied())
        });
        self.restoring = id.zip(at);
        // The turn sent last is history here: no room under it, the list ends where it does.
        self.room = super::room::Room::Gone;
        self.following = self.restoring.is_none();
        self.pill = !self.following;
        self._pill_timer = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_turn_comes_into_view_when_sent_here_or_read_at_the_end() {
        // Sent by the user: anchored and brought into view, wherever they read.
        assert_eq!(
            turn_news(Some(4), Some((10, true)), false, false),
            TurnNews::Anchor {
                first: 10,
                bring: true
            }
        );
        // Leaving the queue on its own: anchored, a reader above left where they are.
        assert_eq!(
            turn_news(Some(4), Some((10, false)), false, false),
            TurnNews::Anchor {
                first: 10,
                bring: false
            }
        );
        assert_eq!(
            turn_news(None, Some((10, false)), false, true),
            TurnNews::Anchor {
                first: 10,
                bring: true
            }
        );
        // Seen already, or started while another conversation was shown: nothing moves.
        assert_eq!(
            turn_news(Some(10), Some((10, true)), false, true),
            TurnNews::Nothing
        );
        assert_eq!(
            turn_news(Some(4), Some((10, true)), true, true),
            TurnNews::Seen(10)
        );
        assert_eq!(turn_news(None, None, false, true), TurnNews::Nothing);
    }
}
