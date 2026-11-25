//! Where the automatic switch goes, as a pure choice over what each connector's windows say
//! (docs/CONNECTORS.md §4): the strategy the user picked, the lines (one for the five hours,
//! which every window follows unless the week has its own), and what keeps it from going back
//! and forth. Room is measured on the five hours' ruler: a window at its line has as much room
//! as the five hours at theirs, whatever its line, so accounts on different lines compare. The
//! window that holds an account back (over its line first, then the least room) is the one that
//! decides, and the one the switch's line names.
//!
//! A move leaves an account over its lines, or one at 100 % or that can't answer (an escape,
//! which neither waits nor asks for a margin). It lands only on an account under all its lines
//! and roomier by `HYSTERESIS`; when every account is over its lines, on the one with the most
//! room left before a limit, if clearly more. It never undoes its last move unless the account it
//! left recovered (`Bar`). A line makes the switch leave; it never blocks: with no better
//! connector, the turn stays where it is. An account whose windows say nothing is never a
//! target; a key costs money: only as a last resort, and only one the user let in.

use serde::{Deserialize, Serialize};

/// How the switch chooses. Copied: a tag.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Strategy {
    /// Stay while the account is under its lines, then go to the one with the most room.
    #[default]
    MostRoom,
    /// Leave as the most room does; among the accounts it would land on, the one whose week
    /// resets first, so a week left unused is spent before it is lost.
    WeekFirst,
    /// Toward the account whose week resets first, even before the line.
    ExpiresFirst,
    /// The user's order: the first account of the list under its lines, and back to an earlier
    /// one as soon as it is.
    MyOrder,
}

/// The line every window follows by default: the five hours', and the week's unless it has
/// its own.
pub const LINE: f32 = 0.90;
/// A window this long or shorter is a short one.
pub const SHORT_MAX_MS: i64 = 6 * 3_600_000;
/// The least time between two moves of a conversation, unless its connector can't answer.
pub const DELAY_MS: i64 = 5 * 60_000;
/// A move below all lines lands only on an account roomier than this, on the five hours' ruler.
pub const HYSTERESIS: f32 = 0.10;
/// An edge smaller than this is noise (under ten minutes of work). With all over their lines, a
/// move needs twice the room left or this much more, the smaller of the two.
pub const SPENT: f32 = 0.03;
/// A reset this much sooner than when the account was left is a real recovery, not jitter.
pub const RECOVERY_MS: i64 = 300_000;
/// How near the reset of an account left as it failed must be to count with no reset known here.
pub const HORIZON_MS: i64 = 4 * 3_600_000;
/// Before a move under the line (toward the week that ends first), both accounts' windows are
/// told within this.
pub const FRESH_MS: i64 = 180_000;
/// Shares of whole percents (the providers tell whole ones) compared as the percents they are:
/// 95 % against 85 % is ten points of room, never a hair less.
const EPS: f32 = 1e-4;

/// What a window is. Copied: a tag.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Span {
    /// The five hours: it renews within hours.
    Short,
    /// The account's week: the real budget, and what the week's strategies go by.
    Week,
    /// Another long window (a model's own, a limit's stand-in): the week's line.
    Long,
}

/// A live window binding the turn's model. Copied: a tag and three numbers.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Seen {
    pub span: Span,
    /// Its share used, 0..=1.
    pub used: f32,
    pub resets_at: Option<i64>,
}

/// The switch's lines, shares of their windows: the five hours' (the ruler every room is
/// measured on) and the week's; None: the five hours' line holds for every window. Copied: two
/// numbers.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lines {
    pub short: f32,
    pub week: Option<f32>,
}

impl Lines {
    /// The line of a window of `span` on an account whose own line is `own`: it stands for the
    /// five hours', so it governs every window while the week has none of its own.
    pub(crate) fn of(&self, own: Option<f32>, span: Span) -> f32 {
        let short = own.unwrap_or(self.short);
        match (span, self.week) {
            (Span::Short, _) | (_, None) => short,
            (_, Some(week)) => week,
        }
    }
}

/// A window's room under its line, on the ruler `scale` (the five hours' line): at its line it
/// has `1 - scale` whatever the line, used up none, and each side is linear between. With the
/// line at the ruler, simply what is left.
pub fn line_room(used: f32, line: f32, scale: f32) -> f32 {
    if (line - scale).abs() < f32::EPSILON {
        return 1.0 - used;
    }
    if used <= line {
        (1.0 - scale) + scale * (line - used) / line.max(f32::EPSILON)
    } else {
        (1.0 - scale) * (1.0 - used) / (1.0 - line).max(f32::EPSILON)
    }
}

/// The window that holds an account back: over its line first, then the least room. Copied: a
/// window and two numbers.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Binding {
    pub seen: Seen,
    /// Its line (the account's own, or the switch's for its span).
    pub line: f32,
    /// Its room, on the five hours' ruler (`line_room`).
    pub room: f32,
}

impl Binding {
    /// At or over its line.
    pub fn over(&self) -> bool {
        self.seen.used >= self.line
    }
}

/// One connector as the switch weighs it. Cloned by the tests, which vary a scene.
#[derive(Clone, Debug, PartialEq)]
pub struct Candidate {
    /// Built, signed in, not at its limit for the turn's model.
    pub usable: bool,
    /// Built and signed in (at its limit or not): one that is not counts for nothing.
    pub reachable: bool,
    /// Taken by the switch (out of rotation: chosen by hand only).
    pub in_rotation: bool,
    /// An API key or a server, which costs money.
    pub paid: bool,
    /// A paid one the user let in: a last resort, when the turn must leave and no account can
    /// take it.
    pub let_in: bool,
    /// Its live windows; none: its windows say nothing now (never read, or read too long ago),
    /// so it is never a target.
    pub windows: Vec<Seen>,
    /// A key past the day's amount the user set.
    pub over_spend: bool,
    /// The user's own line for this account: its five hours', and every window's while the week
    /// has no line of its own.
    pub line: Option<f32>,
    /// Its windows were told within `FRESH_MS`.
    pub fresh: bool,
}

impl Candidate {
    /// The window that holds it back under `lines` (None: no window).
    pub fn binding(&self, lines: Lines) -> Option<Binding> {
        let mut best: Option<Binding> = None;
        for w in &self.windows {
            let line = lines.of(self.line, w.span);
            let b = Binding {
                seen: *w,
                line,
                room: line_room(w.used, line, lines.short),
            };
            // Over its line first, then the least room; a tie keeps the first.
            let first = match best {
                None => true,
                Some(o) => match (b.over(), o.over()) {
                    (true, false) => true,
                    (false, true) => false,
                    _ => b.room < o.room,
                },
            };
            if first {
                best = Some(b);
            }
        }
        best
    }

    /// What is left before a limit: of its fullest window (None: no window).
    pub fn raw(&self) -> Option<f32> {
        self.windows.iter().map(|w| 1.0 - w.used).reduce(f32::min)
    }

    /// When its week resets, if told and still ahead.
    fn week_resets(&self, now: i64) -> Option<i64> {
        self.windows
            .iter()
            .filter(|w| w.span == Span::Week)
            .filter_map(|w| w.resets_at)
            .filter(|&r| r > now)
            .min()
    }

    /// When it is useful again: the reset of the window that holds it back under `lines`, or of
    /// its fullest one with no lines (None: unknown or past).
    fn recovers_at(&self, lines: Option<Lines>, now: i64) -> Option<i64> {
        let at = match lines {
            Some(lines) => self.binding(lines)?.seen.resets_at,
            // The first of the fullest, as the windows come (the five hours before the week).
            None => {
                self.windows
                    .iter()
                    .fold(None::<&Seen>, |best, w| match best {
                        Some(b) if b.used >= w.used => Some(b),
                        _ => Some(w),
                    })?
                    .resets_at
            }
        };
        at.filter(|&r| r > now)
    }

    /// Ready to land on: it can take the turn, and is under all its lines (a key: under its
    /// day's amount).
    fn ready(&self, lines: Lines) -> bool {
        if !self.usable {
            return false;
        }
        if self.paid {
            return !self.over_spend;
        }
        self.raw().is_some_and(|r| r > 0.0) && self.binding(lines).is_some_and(|b| !b.over())
    }

    /// What it looked like as the switch left it, for the bar on coming back (`Bar`).
    pub fn left(&self, lines: Lines, now: i64) -> Left {
        Left {
            raw: self.raw(),
            recovers_at: self.recovers_at(Some(lines), now),
        }
    }
}

/// An account as the switch left it. Copied: two numbers.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Left {
    /// What was left before a limit; None: unmeasured (it could not answer, nothing read).
    pub raw: Option<f32>,
    /// When the window that held it back reset; None: unknown.
    pub recovers_at: Option<i64>,
}

/// The switch's last move of this conversation, while the turn is still where it put it: it is
/// not undone unless the connector it left recovered. Copied: a place and a snapshot.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bar {
    /// The connector it left, by its place in the order.
    pub from: usize,
    /// What that connector looked like then; None: nothing kept (a restart), no evidence.
    pub left: Option<Left>,
}

/// What the switch knows when a turn is about to run.
pub struct Ask<'a> {
    pub strategy: Strategy,
    pub lines: Lines,
    /// The connectors, in the user's order.
    pub order: &'a [Candidate],
    /// The conversation's connector, among them.
    pub current: usize,
    /// The user picked it by hand: it stays until it reaches its own line.
    pub by_hand: bool,
    /// The account of the conversation's project, among them: the switch goes to it first and
    /// back to it once it has room (a key there is the user's choice: it takes it).
    pub home: Option<usize>,
    /// When the switch last moved this conversation (ms), if it did.
    pub last_move: Option<i64>,
    /// The switch's last move, while the turn is where it put it.
    pub bar: Option<Bar>,
    pub now: i64,
    /// Under the user's order, back to an earlier account once it is ready.
    pub return_to_preferred: bool,
}

/// Why the switch moves. Copied: a tag and a window.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Why {
    /// The connector can't answer (signed out, at its limit).
    Unusable,
    /// Over a line (or at 100 %): the window that put it there.
    Over(Binding),
    /// An API key past the day's amount the user set.
    Spend,
    /// Back to an earlier account of the user's order.
    Preferred,
    /// Back to the account of the conversation's project.
    Home,
    /// Toward the account whose week resets first.
    Expires,
    /// Off a key (the last resort) to an account with room again.
    Account,
}

/// What the switch does with this turn.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Choice {
    Stay,
    /// To the connector at this place in the order.
    Move(usize, Why),
    /// A move under the line waits on fresher windows of these two (the conversation's and the
    /// target): read them, and stay this turn.
    Read([usize; 2]),
}

/// Why the switch weighs a move now. Copied: a tag.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Trigger {
    /// It can't answer: it must go, whatever the delay and the margin.
    Escape,
    /// A window at 100 %: the same.
    AtLimit,
    /// Over a line (a key: over its day's amount).
    Over,
    /// Under its lines: only the week's end or the user's order move it.
    Below,
    /// On a key under its day's amount: back to an account as soon as one is ready.
    Key,
}

/// Where the turn goes.
pub fn choose(a: &Ask) -> Choice {
    let cur = &a.order[a.current];
    let lines = a.lines;
    let binding = cur.binding(lines);
    let trigger = if !cur.usable {
        Trigger::Escape
    } else if cur.paid {
        if cur.over_spend {
            Trigger::Over
        } else {
            Trigger::Key
        }
    } else if cur.raw().is_some_and(|r| r <= 0.0) {
        Trigger::AtLimit
    } else if binding.is_some_and(|b| b.over()) {
        Trigger::Over
    } else {
        Trigger::Below
    };
    let why = match (trigger, binding) {
        (Trigger::Escape, _) => Why::Unusable,
        (Trigger::Over, _) if cur.paid => Why::Spend,
        (Trigger::AtLimit | Trigger::Over, Some(b)) => Why::Over(b),
        (Trigger::Key, _) => Why::Account,
        _ => Why::Home,
    };
    let escape = matches!(trigger, Trigger::Escape | Trigger::AtLimit);
    // The project's account, when it is ready: the user chose it, a key included.
    let home = a.home.filter(|&h| {
        let c = &a.order[h];
        h != a.current && c.in_rotation && c.ready(lines)
    });
    if !escape {
        if a.last_move.is_some_and(|t| a.now - t < DELAY_MS) {
            return Choice::Stay;
        }
        // A pick by hand holds until its own line.
        if a.by_hand && trigger != Trigger::Over {
            return Choice::Stay;
        }
        // On the project's account and under its lines: it stays, whatever the strategy prefers.
        if a.home == Some(a.current) && trigger != Trigger::Over {
            return Choice::Stay;
        }
    }
    if let Some(h) = home {
        let why = match trigger {
            Trigger::Below | Trigger::Key => Why::Home,
            _ => why,
        };
        return Choice::Move(h, why);
    }
    // Under its lines with windows that say nothing: nothing to go by.
    if trigger == Trigger::Below && binding.is_none() {
        return Choice::Stay;
    }
    if a.strategy == Strategy::MyOrder {
        return my_order(a, trigger, why);
    }
    if trigger == Trigger::Below && a.strategy != Strategy::ExpiresFirst {
        return Choice::Stay;
    }
    let ranked = ranked(a, trigger);
    if let Some(&k) = ranked.first() {
        if trigger == Trigger::Below {
            if !cur.fresh || !a.order[k].fresh {
                return Choice::Read([a.current, k]);
            }
            return Choice::Move(k, Why::Expires);
        }
        return Choice::Move(k, why);
    }
    if matches!(trigger, Trigger::Below | Trigger::Key) {
        return Choice::Stay;
    }
    last_resort(a).map_or(Choice::Stay, |k| Choice::Move(k, why))
}

mod rank;

pub use rank::{First, start};
use rank::{last_resort, my_order, ranked};

#[cfg(test)]
mod tests;
