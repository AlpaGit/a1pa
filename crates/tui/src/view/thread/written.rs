//! The thread in the terminal's own scrollback (`crate::inline`): what is written there for good,
//! piece after piece in the order the thread shows them, and what still changes, drawn in the
//! foot under it. An item is written once something follows it or its turn is over; the reply
//! being written, by its complete blocks (`blocks`), and only those its whole rendering begins
//! with. Nothing written is ever drawn again, except when the screen asks it all again (another
//! conversation shown, another width).

use std::collections::VecDeque;
use std::sync::Arc;

use alpaa_engine::TurnState;
use ratatui::text::Line;

use super::blocks;
use super::cache::{Around, Cache, quiet_linked, quiet_text};
use super::tail::{Ends, elsewhere_lines, ends, notes_of, turn_lines};
use crate::app::{App, Thread};
use crate::items::Item;
use crate::markdown::Links;
use crate::port::Port;
use crate::{texts, theme, wrap};

/// Lines a conversation shown writes at most: its latest messages, the earlier ones said in one
/// line (the full screen shows them). A few screens: enough to scroll back to, quick to write.
const SHOWN_LINES: usize = 300;
/// The links of the latest pieces written kept for the palette's "Open a link".
const KEPT_LINKS: usize = 50;

/// Lines that go together: an item, a note, part of the reply being written, a card.
pub struct Piece {
    pub lines: Vec<Line<'static>>,
    /// The links among them, where the terminal opens them.
    pub links: Links,
    /// Tells its links from others' (an item's first message).
    pub key: u64,
    /// A line of air before it (none where it goes on with what is just above).
    pub air: bool,
}

/// Why everything is written again.
// Copied: a tag, compared and passed around.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Again {
    /// A conversation shown, at start or in place of another: its title, then its latest lines,
    /// under what is in the scrollback.
    Shown,
    /// The terminal at another width: the screen wiped (the terminal may have cut its lines
    /// anew), and what fits on it written again.
    Resized,
}

/// One frame's work: what to write for good, and the foot's pieces.
#[derive(Default)]
pub struct Plan {
    pub again: Option<Again>,
    pub above: Vec<Piece>,
    pub pending: Vec<Piece>,
    /// The conversation has no message yet: the foot shows the empty state.
    pub empty: bool,
    /// The message a search brought was written: it is shown.
    pub revealed: bool,
    /// The links of what was written lately and of the foot, for the palette.
    pub links: Vec<Arc<str>>,
}

/// What this terminal has written of the conversation shown.
#[derive(Default)]
pub struct Written {
    /// The conversation, and the width its lines were cut at.
    id: Option<String>,
    width: usize,
    /// Its items written for good: the first message of the last one.
    upto: Option<u64>,
    /// None of its items is written yet: the first ones written are its latest only.
    fresh: bool,
    /// The notes written, by their message and their words (the last switch is said once).
    notes: Vec<(u64, String)>,
    /// The reply being written: its stream, and its lines written so far.
    live_gen: u64,
    live: Vec<Line<'static>>,
    /// Lines written of a reply whose stream started again without being logged (a client that
    /// joined again is told the reply so far, a retry writes another): the new one's lines are
    /// matched against them before anything is written again.
    unmatched: Option<Vec<Line<'static>>>,
    /// Lines written of a reply that has become an item since: they are not written again.
    carried: Option<Vec<Line<'static>>>,
    /// The reply's complete blocks as last measured: its stream, where its text was cut, their
    /// lines.
    stable: (u64, usize, usize),
    /// Something of the conversation is written: a line of air goes before the next piece.
    any: bool,
    /// The links of the latest pieces written.
    urls: VecDeque<Arc<str>>,
}

impl Written {
    /// Something of the conversation shown is written above the foot.
    pub fn wrote(&self) -> bool {
        self.any
    }

    /// What to write for good now, and what the foot shows, for the thread `width` cells wide.
    /// `wiped`: the screen is wiped this frame (another width), everything written again.
    pub fn plan<P: Port>(
        &mut self,
        app: &App<P>,
        cache: &mut Cache,
        width: usize,
        wiped: bool,
    ) -> Plan {
        let mut plan = Plan::default();
        if let Some(text) = &app.other_build {
            // Another build holds the folder: one quiet line, nothing of a conversation.
            plan.pending.push(piece(quiet_text(text, width), 0, false));
            return plan;
        }
        let Some(id) = app.current.as_deref() else {
            *self = Written::default();
            return plan;
        };
        let t = app.threads.get(id);
        let again = if self.id.as_deref() != Some(id) {
            Some(Again::Shown)
        } else if self.width != width || wiped {
            Some(Again::Resized)
        } else {
            None
        };
        if let Some(again) = again {
            // Another conversation goes on below what the scrollback holds: air before its
            // title. A screen wiped starts at its top.
            let below = again == Again::Shown && !wiped && self.any;
            *self = Written {
                // Kept to tell when another conversation shows.
                id: Some(id.to_string()),
                width,
                fresh: true,
                live_gen: t.map_or(0, |t| t.stream_gen),
                any: below,
                ..Written::default()
            };
            plan.again = Some(again);
            // Its title, once it has one (a new conversation's comes after its first reply), at
            // the messages' edge.
            if let Some(meta) = app.meta(id).filter(|m| !m.title.trim().is_empty()) {
                let inset = crate::view::INSET;
                let shown = wrap::truncate(&crate::items::title(meta), width.saturating_sub(inset));
                // Allocated: the line owns its words.
                let title = Line::styled(format!("{}{shown}", " ".repeat(inset)), theme::strong());
                self.put(&mut plan.above, vec![title], Links::default(), 0, true);
            }
        }
        cache.reset_for(id, width, t.map_or(0, |t| t.window));
        let Some(t) = t else {
            return plan;
        };
        let Ends {
            failure,
            approval,
            decisions,
            queued,
        } = ends(app, id, width);
        // Cloned: the changes are placed once the thread is borrowed, a dozen bytes each.
        let turned = app
            .meta(id)
            .map(|m| m.smart.turned.clone())
            .unwrap_or_default();
        let notes = notes_of(t, &turned, width);
        let folders = app
            .list
            .iter()
            .find(|m| m.id == id)
            .map_or(&[][..], |m| &m.folders[..]);
        let idle = matches!(t.turn, None | Some(TurnState::Idle));
        let around = Around {
            roots: &t.roots,
            folders,
            data: app.port.data(),
            unfolded: app.steps_open,
            over: idle,
            begans: &t.begans,
            last_reply: t.items.iter().rev().find_map(|i| match i {
                Item::Agent { first, .. } => Some(*first),
                _ => None,
            }),
            edge: None,
        };
        for item in &t.items {
            cache.item(item, &around, width);
        }
        // Its last page arrived (or it has none): the items are its own, not a turn's alone. Never
        // a window (one the full screen left goes back to the end first, `Inline::draw`).
        let loaded = !t.held() && (t.count == Some(0) || t.roots.contains_key(&t.loaded_from));
        let ready = alpaa_engine::stream::ready_len(&t.streaming);
        // Written for good: every item once the turn is over or its next reply is being written,
        // else all but the last, which may still change.
        let done = match (loaded, idle || ready > 0) {
            (false, _) => 0,
            (true, true) => t.items.len(),
            (true, false) => t.items.len().saturating_sub(1),
        };
        let upto = self.upto;
        let unwritten = |first: u64| upto.is_none_or(|u| first > u);
        // The reply being written ended or started again since the last frame: logged, its
        // written lines are its item's first; else the next stream is matched against them.
        if t.stream_gen != self.live_gen {
            let written = std::mem::take(&mut self.live);
            let lines = self.unmatched.take().unwrap_or(written);
            if !lines.is_empty() {
                let logged = t
                    .items
                    .iter()
                    .any(|i| matches!(i, Item::Agent { first, .. } if unwritten(*first)));
                match logged {
                    true => self.carried = Some(lines),
                    false => self.unmatched = Some(lines),
                }
            }
            self.live_gen = t.stream_gen;
        }
        let mut from = match self.upto {
            Some(u) => t.items.partition_point(|i| i.first() <= u),
            None => 0,
        };
        if self.fresh && done > from {
            self.fresh = false;
            from = self.latest(t, cache, from, done, &notes, width, &mut plan.above);
        }
        // A search brought a message the scrollback lacks: written again, said as such.
        if let Some(at) = t.reveal.filter(|_| loaded)
            && let Some(item) = t.items.iter().rev().find(|i| i.first() <= at)
            && let Some((_, lines, links)) = cache.items.get(&item.first())
        {
            let said = quiet_linked("◇", texts::found_by_search(), width).0;
            self.put(&mut plan.above, said, Links::default(), 0, true);
            // Copied: written once for good, the cache keeps its own.
            self.put(
                &mut plan.above,
                lines.clone(),
                slice(links, 0),
                item.first(),
                true,
            );
            plan.revealed = true;
        } else if let Some(at) = t.reveal.filter(|_| loaded)
            && let Some(found) = t.found.as_ref()
        {
            // Not loaded (the end is): the message alone, asked for it (`App::load_around`).
            let item = crate::items::items(found)
                .into_iter()
                .rev()
                .find(|i| i.first() <= at);
            let around = Around {
                roots: found,
                folders,
                data: app.port.data(),
                unfolded: app.steps_open,
                over: true,
                begans: &t.begans,
                last_reply: None,
                edge: None,
            };
            if let Some(item) = &item {
                cache.item(item, &around, width);
            }
            if let Some((_, lines, links)) = item.and_then(|i| cache.items.get(&i.first())) {
                let said = quiet_linked("◇", texts::found_by_search(), width).0;
                self.put(&mut plan.above, said, Links::default(), 0, true);
                // Copied: written once for good, the cache keeps its own.
                let first = lines.clone();
                self.put(&mut plan.above, first, slice(links, 0), at, true);
            }
            // Written, or nothing there to write: looked for no more.
            plan.revealed = true;
        }
        // Written already past what is final now (a stream told again): nothing to write.
        let from = from.min(done);
        for item in &t.items[from..done] {
            self.take_notes(&notes, item.first(), &mut plan.above);
            let Some((_, lines, links)) = cache.items.get(&item.first()) else {
                continue;
            };
            if matches!(item, Item::Agent { .. }) && self.unmatched.is_some() {
                self.carried = self.unmatched.take();
            }
            let skip = match (item, &self.carried) {
                (Item::Agent { .. }, Some(c)) => same_start(c, lines),
                _ => 0,
            };
            if matches!(item, Item::Agent { .. }) {
                self.carried = None;
            }
            self.upto = Some(item.first());
            if skip < lines.len() {
                // Copied: written once for good, the cache keeps its own.
                let shown = lines[skip..].to_vec();
                self.put(
                    &mut plan.above,
                    shown,
                    slice(links, skip),
                    item.first(),
                    skip == 0,
                );
            }
        }
        // The reply being written: its complete blocks for good, the rest in the foot.
        let (live, live_links) = cache.live(t, width);
        // Its blocks are complete in what shows, at its pace: written for good once shown.
        let stable = match done == t.items.len() {
            true => self.stable_lines(t, cache.live_len(), &live, width),
            false => 0,
        };
        let stable = self.match_again(stable, &live, width, &mut plan.above);
        if stable > self.live.len() {
            let at = self.live.len();
            // Copied: the blocks written for good, kept to tell them in the reply's item.
            let blocks = live[at..stable].to_vec();
            self.live.extend_from_slice(&blocks);
            let key = super::super::links::LIVE_KEY;
            self.put(
                &mut plan.above,
                blocks,
                slice(&live_links, at),
                key,
                at == 0,
            );
        }
        // Still being matched: what the new stream repeats is not shown twice.
        let shown_from = self
            .unmatched
            .as_ref()
            .map_or(stable.max(self.live.len()), |u| u.len().max(stable));

        // The foot: what may still change.
        let mut air = self.any;
        let mut pend = |p: &mut Plan, lines: Vec<Line<'static>>, links, key, goes_on: bool| {
            if !lines.is_empty() {
                p.pending.push(Piece {
                    lines,
                    links,
                    key,
                    air: air && !goes_on,
                });
                air = true;
            }
        };
        // The items still changing, past those written (a stream told again leaves the last
        // one written).
        let still = done.max(
            self.upto
                .map_or(0, |u| t.items.partition_point(|i| i.first() <= u)),
        );
        let last_item = t.items[still..].last().map(Item::first);
        for (at, (lines, links)) in &notes {
            // A note before a pending item, or after every item: shown with them.
            let pending = t.items[..still].last().is_none_or(|i| *at > i.first());
            if pending && last_item.is_none_or(|l| *at <= l) && !self.said(*at, lines) {
                // Copied: drawn this frame, the note's own kept for the next.
                pend(&mut plan, lines.clone(), links.clone(), 0, false);
            }
        }
        for item in &t.items[still..] {
            if let Some((_, lines, links)) = cache.items.get(&item.first()) {
                let skip = match (item, &self.carried) {
                    (Item::Agent { .. }, Some(c)) => same_start(c, lines),
                    _ => 0,
                };
                // Copied: drawn this frame, the cache keeps its own.
                let shown = lines.get(skip..).unwrap_or_default().to_vec();
                pend(&mut plan, shown, slice(links, skip), item.first(), skip > 0);
            }
        }
        for (at, (lines, links)) in &notes {
            let after = last_item.is_some_and(|l| *at > l);
            if after && !self.said(*at, lines) {
                pend(&mut plan, lines.clone(), links.clone(), 0, false);
            }
        }
        // Copied: drawn this frame, the cache keeps its own; none when what was written of the
        // reply is all there is.
        let tail = live.get(shown_from..).unwrap_or_default().to_vec();
        let goes_on = shown_from > 0 && !self.live.is_empty() || self.unmatched.is_some();
        let key = super::super::links::LIVE_KEY;
        pend(
            &mut plan,
            tail,
            slice(&live_links, shown_from),
            key,
            goes_on,
        );
        // Still: in the terminal's own scrollback, a moving line would bring the terminal back
        // to the bottom while the user reads above (the timer still counts).
        let clock = (app.now_ms, app.frame(), true);
        let (thinking, thinking_links) =
            turn_lines(t, id, live.is_empty(), approval.is_some(), clock, width);
        pend(&mut plan, thinking, thinking_links, 0, false);
        // The agent's own list of the turn, under what it writes (in the foot: it changes).
        pend(
            &mut plan,
            super::super::todos::lines(
                if t.turn.is_some() { &t.todos } else { &[] },
                app.steps_open,
                width,
            ),
            Links::default(),
            0,
            false,
        );
        pend(
            &mut plan,
            elsewhere_lines(t, queued, width),
            Links::default(),
            0,
            false,
        );
        if let Some((lines, links)) = failure {
            pend(&mut plan, lines, links, 0, false);
        }
        if let Some(asked) = approval {
            pend(&mut plan, asked.lines, asked.links, 0, false);
        }
        if let Some((lines, links)) = decisions {
            pend(&mut plan, lines, links, 0, false);
        }
        plan.empty =
            t.count == Some(0) && t.items.is_empty() && plan.pending.is_empty() && live.is_empty();
        // Shared: the targets the palette offers, the latest written and the foot's.
        plan.links = self.urls.iter().map(Arc::clone).collect();
        for p in &plan.pending {
            plan.links.extend(p.links.urls.iter().map(Arc::clone));
        }
        plan
    }

    /// A conversation shown writes its latest items, from `from` up to `done`, the earlier
    /// ones said in one line, and the notes before them left unsaid: answers where the items
    /// to write start.
    #[allow(clippy::too_many_arguments)]
    fn latest(
        &mut self,
        t: &Thread,
        cache: &Cache,
        from: usize,
        done: usize,
        notes: &[(u64, (Vec<Line<'static>>, Links))],
        width: usize,
        above: &mut Vec<Piece>,
    ) -> usize {
        let mut lines = 0;
        let mut start = done;
        while start > from {
            let n = cache
                .items
                .get(&t.items[start - 1].first())
                .map_or(0, |(_, l, _)| l.len() + 1);
            if lines + n > SHOWN_LINES && start < done {
                break;
            }
            lines += n;
            start -= 1;
        }
        let earlier = t.items.get(start).map_or(0, Item::first);
        if earlier > 0 {
            // Allocated: the line's words, once per conversation shown.
            let line = texts::earlier_left_out().replace("{n}", &earlier.to_string());
            self.put(above, quiet_text(&line, width), Links::default(), 0, true);
        }
        // The notes before the first written stay unsaid with what they come before.
        self.notes.extend(
            notes
                .iter()
                .filter(|(at, _)| *at < earlier)
                .map(|(at, (l, _))| (*at, words(l))),
        );
        start
    }

    /// Writes a piece for good: a line of air before it unless it goes on with what is just
    /// above (`air` false), its links kept for the palette.
    fn put(
        &mut self,
        above: &mut Vec<Piece>,
        lines: Vec<Line<'static>>,
        links: Links,
        key: u64,
        air: bool,
    ) {
        for url in &links.urls {
            if self.urls.len() == KEPT_LINKS {
                self.urls.pop_front();
            }
            // Shared: the target, as the piece keeps it.
            self.urls.push_back(Arc::clone(url));
        }
        above.push(Piece {
            lines,
            links,
            key,
            air: air && self.any,
        });
        self.any = true;
    }

    /// Writes the notes said before message `before` not written yet.
    fn take_notes(
        &mut self,
        notes: &[(u64, (Vec<Line<'static>>, Links))],
        before: u64,
        above: &mut Vec<Piece>,
    ) {
        for (at, (lines, links)) in notes {
            if *at > before || self.said(*at, lines) {
                continue;
            }
            self.notes.push((*at, words(lines)));
            // Copied: written once for good.
            self.put(above, lines.clone(), links.clone(), 0, true);
        }
    }

    fn said(&self, at: u64, lines: &[Line<'static>]) -> bool {
        let w = words(lines);
        self.notes.iter().any(|(a, said)| *a == at && *said == w)
    }

    /// The lines of a stream that started again (`unmatched`, written already): while the new
    /// one repeats them (its last line may still be growing into theirs), nothing more is
    /// written; once its complete lines cover them, it goes on from there; once it says
    /// something else, a line says the reply started over and the new one is written from its
    /// start. Answers the complete lines to write up to.
    fn match_again(
        &mut self,
        stable: usize,
        live: &[Line<'static>],
        width: usize,
        above: &mut Vec<Piece>,
    ) -> usize {
        let Some(old) = &self.unmatched else {
            return stable;
        };
        let last = live.len().saturating_sub(1);
        let agrees = old.iter().zip(live).enumerate().all(|(i, (a, b))| {
            let (a, b) = (
                words(std::slice::from_ref(a)),
                words(std::slice::from_ref(b)),
            );
            if i == last {
                a.starts_with(b.trim_end())
            } else {
                a == b
            }
        });
        if agrees && stable >= old.len() {
            // All of it again: what was written stands as the new stream's.
            self.live = self.unmatched.take().unwrap_or_default();
            return stable;
        }
        if agrees {
            // So far the same: wait for more.
            return 0;
        }
        self.unmatched = None;
        let said = quiet_linked("◇", texts::reply_started_over(), width).0;
        self.put(above, said, Links::default(), 0, true);
        stable
    }

    /// How many of the reply's lines are its complete blocks: those of its complete text alone,
    /// when its whole rendering begins with them (else none yet). Measured again only where the
    /// cut moves.
    fn stable_lines(
        &mut self,
        t: &Thread,
        ready: usize,
        live: &[Line<'static>],
        width: usize,
    ) -> usize {
        let text = &t.streaming[..ready];
        let cut = blocks::stable_len(text);
        if self.stable.0 == t.stream_gen && self.stable.1 == cut {
            return self.stable.2;
        }
        let n = match cut {
            0 => 0,
            _ => {
                let (lines, _) = super::cache::reply(&text[..cut], width);
                // The blank line that closes the blocks is the next piece's air.
                let n = lines.len() - lines.iter().rev().take_while(|l| l.width() == 0).count();
                match live.get(..n) == lines.get(..n) {
                    true => n,
                    false => 0,
                }
            }
        };
        self.stable = (t.stream_gen, cut, n);
        n
    }
}

/// Lines that go together, without links.
fn piece(lines: Vec<Line<'static>>, key: u64, air: bool) -> Piece {
    Piece {
        lines,
        links: Links::default(),
        key,
        air,
    }
}

/// How many lines `lines` begins with as `written` does, by their words (a theme or a language
/// changed since restyles them).
fn same_start(written: &[Line<'static>], lines: &[Line<'static>]) -> usize {
    written
        .iter()
        .zip(lines)
        .take_while(|(a, b)| words(std::slice::from_ref(a)) == words(std::slice::from_ref(b)))
        .count()
}

/// The links of `links` on its lines from `from` on, those lines counted from 0. Only where they
/// open: in the scrollback, a selection and a copy are the terminal's own.
fn slice(links: &Links, from: usize) -> Links {
    Links {
        // Shared: each target, as the cache keeps it.
        urls: links.urls.iter().map(Arc::clone).collect(),
        places: links
            .places
            .iter()
            .filter(|p| p.line >= from)
            .map(|p| crate::wrap::Place {
                line: p.line - from,
                ..*p
            })
            .collect(),
        ..Links::default()
    }
}

/// Lines' words, to tell a note from another said at the same message, or a line from another.
fn words(lines: &[Line<'static>]) -> String {
    // Allocated: the words joined, compared once.
    lines
        .iter()
        .flat_map(|l| l.spans.iter())
        .map(|s| s.content.as_ref())
        .collect()
}
