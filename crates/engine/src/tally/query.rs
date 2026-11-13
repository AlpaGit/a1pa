//! What the Analytics page shows, from the tally: every day of the year shown (the grid and
//! the chart), and for the chosen period its totals by model and connector, the conversations
//! that consumed most (or whose agents built and tested the longest), what turns, Smart-Compact
//! summaries and the rest each took, where the agents' time went, each conversation's own
//! share too, as the engine counted them (`timing`), and the reviews a1pa started (`reviews`).

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use super::{DayNo, Purpose, Reviews, Share, Tally, Tokens, month_of, month_start, weekday};
use crate::timing::{Part, Rank, Times};

/// How many conversations the ranking lists.
pub const TOP: usize = 10;

/// A day's total.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DayTotal {
    pub day: DayNo,
    pub share: Share,
}

/// What a model of a connector took in the period.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelShare {
    pub connector: String,
    pub model: String,
    pub share: Share,
    /// What the cache saved, micro-USD: the tokens read from it at the price of fresh input,
    /// less what they cost read and what writing them cost over fresh input; only for the calls
    /// that had a price when they ran (0: none, an account's plan).
    pub saved_micros: u64,
}

/// What a conversation took in the period.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConversationShare {
    pub id: String,
    /// Its title, as the list has it; empty for one that is gone.
    pub title: String,
    /// In the trash: it still counts, and opens no more from here.
    pub trashed: bool,
    pub share: Share,
    /// Its agents' time in the period, as the engine counted it day by day (`timing`).
    #[serde(default)]
    pub time: Times,
}

/// The Analytics page, as the engine answers them.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Analytics {
    pub today: DayNo,
    /// The first day the grid shows: a Monday, 52 weeks before this week's.
    pub first: DayNo,
    /// Every day from `first` to `today` with a report, in order.
    pub days: Vec<DayTotal>,
    /// The period chosen, both days counted.
    pub from: DayNo,
    pub to: DayNo,
    pub total: Share,
    /// What the cache saved in the period, micro-USD (`ModelShare::saved_micros` summed).
    pub saved_micros: u64,
    /// Most tokens first.
    pub by_model: Vec<ModelShare>,
    /// The conversations that took most, most first (`TOP` at most), or (`rank`) those whose
    /// agents spent the most time building and testing.
    pub top: Vec<ConversationShare>,
    #[serde(default)]
    pub rank: Rank,
    pub turns: Share,
    pub summaries: Share,
    pub other: Share,
    /// The agents' time in the period, by part (`timing`).
    #[serde(default)]
    pub time: Times,
    /// The reviews a1pa started in the period, their findings, those taken up.
    #[serde(default)]
    pub reviews: Reviews,
}

/// The first day the grid of the year shows: the Monday 52 weeks before this week's, or the one
/// before the first day of the twelfth month back (what Months shows), whichever comes first.
pub fn first_shown(today: DayNo) -> DayNo {
    let start = (today - weekday(today) as DayNo - 52 * 7).min(month_start(month_of(today) - 11));
    start - weekday(start) as DayNo
}

/// The three limits between a grid's four shades of use: the quartiles of the days that used
/// anything (a day under the first is the lightest, at or over the third the darkest).
pub fn steps(totals: impl Iterator<Item = u64>) -> [u64; 3] {
    // Owned: sorted, a year of days at most.
    let mut used: Vec<u64> = totals.filter(|t| *t > 0).collect();
    if used.is_empty() {
        return [1, 1, 1];
    }
    used.sort_unstable();
    let at = |q: usize| used[(used.len() * q / 4).min(used.len() - 1)];
    [at(1), at(2), at(3)]
}

/// A total's shade: 0 for nothing, then 1 to 4 by `steps`.
pub fn shade(total: u64, steps: &[u64; 3]) -> u8 {
    match total {
        0 => 0,
        t if t < steps[0] => 1,
        t if t < steps[1] => 2,
        t if t < steps[2] => 3,
        _ => 4,
    }
}

impl Tally {
    /// `analytics`'s answer, ranked by tokens (tests).
    #[cfg(test)]
    pub(crate) fn analytics_on(
        &self,
        today: DayNo,
        from: DayNo,
        to: DayNo,
        title: impl Fn(&str) -> Option<(String, bool)>,
        saved: impl Fn(&str, &str, Option<&str>, Tokens) -> u64,
    ) -> Analytics {
        self.analytics(today, from, to, Rank::Tokens, title, saved)
    }

    /// The year shown as of day `today`, and the period `[from, to]` in detail (clamped to it),
    /// its conversations ranked by `rank`: those that took the most tokens, or those whose agents
    /// spent the most time building and testing (none for one that never built). `title` names a
    /// conversation and says whether it is in the trash (None: gone); `saved` says what the cache
    /// saved on a connector's model at a speed (None: normal), given the tokens read from it and
    /// written to it, in micro-USD. Reads files: off the UI's thread.
    pub(crate) fn analytics(
        &self,
        today: DayNo,
        from: DayNo,
        to: DayNo,
        rank: Rank,
        title: impl Fn(&str) -> Option<(String, bool)>,
        saved: impl Fn(&str, &str, Option<&str>, Tokens) -> u64,
    ) -> Analytics {
        let first = first_shown(today);
        let to = to.clamp(first, today);
        let from = from.clamp(first, to);
        let days = self.days(first, today);
        let mut out = Analytics {
            today,
            first,
            from,
            to,
            rank,
            ..Analytics::default()
        };
        // By (connector, model), with what the cache saved, and by conversation, borrowed from
        // the days while they live.
        let mut models: HashMap<(&str, &str), (Share, u64)> = HashMap::new();
        let mut convs: HashMap<&str, Share> = HashMap::new();
        // Each conversation's agents' time in the period, borrowed the same way.
        let mut times: HashMap<&str, Times> = HashMap::new();
        // The tokens of the calls that had a price, by (connector, model, speed): what the cache
        // saved on them is priced once each, at the end. A call without a price (an account, a
        // connector since removed whose model the table knows) saved nothing to count.
        let mut priced: HashMap<(&str, &str, Option<&str>), Tokens> = HashMap::new();
        for d in &days {
            if (from..=to).contains(&d.day) {
                out.time.add_all(d.time);
                out.reviews.add(d.reviews);
                for (name, t) in &d.convs {
                    times.entry(d.named(*name)).or_default().add_all(*t);
                }
            }
            let mut total = Share::default();
            for (k, s) in &d.rows {
                total.add(*s);
                if !(from..=to).contains(&d.day) {
                    continue;
                }
                out.total.add(*s);
                match k.purpose {
                    Purpose::Turn => out.turns.add(*s),
                    Purpose::Summary => out.summaries.add(*s),
                    Purpose::Other => out.other.add(*s),
                }
                models
                    .entry((d.named(k.connector), d.named(k.model)))
                    .or_default()
                    .0
                    .add(*s);
                if s.micros > 0 && s.tokens.cache_read > 0 {
                    let speed = (k.speed > 0).then(|| d.named(k.speed - 1));
                    priced
                        .entry((d.named(k.connector), d.named(k.model), speed))
                        .or_default()
                        .add(s.tokens);
                }
                if k.conversation > 0 {
                    convs
                        .entry(d.named(k.conversation - 1))
                        .or_default()
                        .add(*s);
                }
            }
            out.days.push(DayTotal {
                day: d.day,
                share: total,
            });
        }
        for ((connector, model, speed), tokens) in priced {
            let s = saved(connector, model, speed, tokens);
            if let Some((_, model_saved)) = models.get_mut(&(connector, model)) {
                *model_saved += s;
            }
            out.saved_micros += s;
        }
        // Owned: the answer outlives the days it was read from (and crosses to the front ends).
        out.by_model = models
            .into_iter()
            .map(|((connector, model), (share, saved_micros))| ModelShare {
                connector: connector.to_string(),
                model: model.to_string(),
                share,
                saved_micros,
            })
            .collect();
        out.by_model.sort_by(|a, b| {
            b.share
                .tokens
                .total()
                .cmp(&a.share.tokens.total())
                .then_with(|| (&a.connector, &a.model).cmp(&(&b.connector, &b.model)))
        });
        // Borrowed to rank, then the first ten owned: by tokens, every conversation that used
        // any; by building and testing, those whose agents did (an agent that reports no usage
        // too), the most first.
        let build = |id: &str| times.get(id).map_or(0, |t| t.of(Part::Build));
        let mut ranked: Vec<(&str, Share)> = match rank {
            Rank::Tokens => convs.iter().map(|(id, s)| (*id, *s)).collect(),
            Rank::Build => times
                .keys()
                .filter(|id| build(id) > 0)
                .map(|id| (*id, convs.get(id).copied().unwrap_or_default()))
                .collect(),
        };
        ranked.sort_by(|a, b| {
            let first = match rank {
                Rank::Tokens => b.1.tokens.total().cmp(&a.1.tokens.total()),
                Rank::Build => build(b.0).cmp(&build(a.0)),
            };
            first.then_with(|| a.0.cmp(b.0))
        });
        out.top = ranked
            .iter()
            .take(TOP)
            .map(|(id, share)| {
                // A conversation gone from the list: no title, said as removed.
                let (title, trashed) = title(id).unwrap_or_default();
                ConversationShare {
                    id: id.to_string(),
                    title,
                    trashed,
                    share: *share,
                    time: times.get(id).copied().unwrap_or_default(),
                }
            })
            .collect();
        out
    }
}

/// How the grid of the year groups its cells.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Grouping {
    #[default]
    Days,
    Weeks,
    Months,
}

/// A cell of the grid: its days, both counted, and what they took.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Cell {
    pub from: DayNo,
    pub to: DayNo,
    pub share: Share,
}

/// The grid's cells, oldest first: a day each from the first Monday shown to today; a week
/// each, Monday to Sunday; a month each, the last twelve. A cell with no report takes nothing.
pub fn cells(a: &Analytics, grouping: Grouping) -> Vec<Cell> {
    let spans: Vec<(DayNo, DayNo)> = match grouping {
        Grouping::Days => (a.first..=a.today).map(|d| (d, d)).collect(),
        Grouping::Weeks => {
            let monday = a.first - weekday(a.first) as DayNo;
            (0..)
                .map(|w| monday + w * 7)
                .take_while(|m| *m <= a.today)
                .map(|m| (m.max(a.first), (m + 6).min(a.today)))
                .collect()
        }
        Grouping::Months => {
            let last = month_of(a.today);
            (last - 11..=last)
                .map(|m| (month_start(m), month_start(m + 1) - 1))
                .map(|(f, t)| (f.max(a.first), t.min(a.today)))
                .collect()
        }
    };
    // One cell per span, its days summed: the days are in order, so one pass.
    let mut out: Vec<Cell> = spans
        .into_iter()
        .map(|(from, to)| Cell {
            from,
            to,
            share: Share::default(),
        })
        .collect();
    let mut k = 0;
    for d in &a.days {
        while k < out.len() && out[k].to < d.day {
            k += 1;
        }
        match out.get_mut(k) {
            Some(c) if c.from <= d.day => c.share.add(d.share),
            _ => {}
        }
    }
    out
}

/// The days of `[from, to]`, one each, what they took (none: nothing): the chart's bars.
pub fn span(a: &Analytics, from: DayNo, to: DayNo) -> Vec<DayTotal> {
    (from..=to)
        .map(|day| DayTotal {
            day,
            share: a
                .days
                .binary_search_by_key(&day, |d| d.day)
                .map_or_else(|_| Share::default(), |i| a.days[i].share),
        })
        .collect()
}
