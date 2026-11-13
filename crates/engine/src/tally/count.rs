//! Where a call's usage goes: the usage book (today's spending and the gauges) and the tally
//! (day by day, for the Analytics and a key's month). Every place that hears a call's usage
//! counts it here, once.

use std::sync::Arc;

use alpaa_core::{Pick, Usage};

use super::{Analytics, DayNo, Purpose, Spent};
use crate::{Engine, Inner};

/// What a call was about: its conversation (none: a commit message) and what it was for.
#[derive(Clone, Copy, Debug)]
pub(crate) struct About<'a> {
    pub conversation: Option<&'a str>,
    pub purpose: Purpose,
}

impl Inner {
    /// A request's usage and cost (micro-USD), at the speed it ran at (None: normal).
    pub(crate) fn count(
        &self,
        pick: &Pick,
        speed: Option<&str>,
        usage: Usage,
        micros: u64,
        about: About<'_>,
    ) {
        self.usage.lock().add(
            &pick.connector,
            usage,
            micros,
            about.purpose == Purpose::Summary,
            speed,
        );
        // The account at work is read more often at rest (`plans::cadence`).
        self.cadence
            .called(&pick.connector, crate::conversations::now_ms());
        self.tally.add(&Spent {
            conversation: about.conversation,
            connector: &pick.connector,
            model: &pick.model,
            speed,
            purpose: about.purpose,
            usage,
            micros,
        });
    }
}

impl Engine {
    /// The Analytics page: the year shown, and the period `[from, to]` (days of the
    /// machine's calendar, `tally::today`) in detail, its conversations ranked by `rank` with
    /// their agents' time. Reads the tally's files on the engine's blocking pool.
    pub fn analytics(
        &self,
        from: DayNo,
        to: DayNo,
        rank: crate::timing::Rank,
    ) -> impl Future<Output = Analytics> + Send + 'static {
        let (tx, rx) = tokio::sync::oneshot::channel();
        // Shared with the task, which outlives this call.
        let inner = Arc::clone(&self.inner);
        self.inner.rt.spawn(async move {
            let read = tokio::task::spawn_blocking(move || {
                inner.tally.analytics(
                    super::today(),
                    from,
                    to,
                    rank,
                    |id| {
                        let convs = inner.convs.lock();
                        // Owned: the answer crosses to the front ends.
                        convs
                            .get(id)
                            .map(|m| (m.title.clone(), m.trashed.is_some()))
                    },
                    |connector, model, speed, tokens| {
                        let pricer = &inner.pricer;
                        let (read, written) = (tokens.cache_read, tokens.cache_write);
                        crate::prices::saved_by_cache(
                            pricer, connector, model, speed, read, written,
                        )
                    },
                )
            })
            .await;
            // The read died (a panic on the blocking pool): the answer below says so.
            if let Ok(answer) = read {
                let _ = tx.send(answer);
            }
        });
        async move {
            rx.await.unwrap_or_else(|_| {
                // The read died: said in the log, the page left with nothing rather than waiting
                // for ever.
                tracing::warn!("the tally could not be read");
                Analytics::default()
            })
        }
    }

    /// What conversation `id` used, as the tally counted it since the day it was made (its own
    /// calls: a branch's, a sub-conversation's are theirs), read from the tally on the engine's
    /// blocking pool. None: no such conversation, or the read died.
    pub fn used(&self, id: &str) -> impl Future<Output = Option<super::Used>> + Send + 'static {
        let (tx, rx) = tokio::sync::oneshot::channel();
        // Shared with the task, which outlives this call; the id owned by it.
        let (inner, id) = (Arc::clone(&self.inner), id.to_string());
        self.inner.rt.spawn(async move {
            let read = tokio::task::spawn_blocking(move || {
                // Copied: the list, read off its lock (a meta per conversation, once per read).
                let list = inner.convs.lock().list();
                let own = list.iter().find(|m| m.id == id)?;
                // The conversations it started, at any depth, and its reviewers: in its total.
                let below = crate::subchats::track::tree(&list, &id, |_| true);
                let created = below.iter().map(|m| m.created).fold(own.created, i64::min);
                // Borrowed: whose each conversation counted is, by its id.
                let whose: std::collections::HashMap<&str, super::Whose> =
                    std::iter::once((id.as_str(), super::Whose::Own))
                        .chain(below.iter().map(|m| {
                            let w = match m.reviewer {
                                true => super::Whose::Reviewer,
                                false => super::Whose::Sub,
                            };
                            (m.id.as_str(), w)
                        }))
                        .collect();
                let today = super::today();
                // A day before its creation's, as the machine's zone says it now: a call's day was
                // told in the zone of its time, which may have been another. Never after today
                // (a clock set back since).
                let from = chrono::DateTime::from_timestamp_millis(created)
                    .map(|at| super::day_of(at.with_timezone(&chrono::Local)) - 1)?
                    .min(today);
                Some(inner.tally.used(&whose, from, today))
            })
            .await;
            if let Ok(Some(used)) = read {
                let _ = tx.send(used);
            }
        });
        async move { rx.await.ok() }
    }
}
