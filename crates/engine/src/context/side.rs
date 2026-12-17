//! The spread of a call with no tool (an auxiliary call, a title, a commit message, a side question, a
//! goal's review, a conflict's resolution, another background task), told once the call ended:
//! its bytes made tokens at the model's rate, counted when the provider counted (which teaches
//! the rate where a1pa sent all of the request), and added to this run's average of its kind.

use std::sync::Arc;

use alpaa_core::{Pick, Usage};

use super::Spread;
use crate::{EngineEvent, Inner};

/// A call's spread, weighed where its request was built, and the conversation it is told to.
pub(crate) struct Weighed<'a> {
    pub id: &'a str,
    pub spread: Spread,
}

/// What a call's provider counted, its first request's and its last one's, as it streams.
#[derive(Default)]
pub(crate) struct Counts(Option<(Usage, Usage)>, alpaa_core::Traffic);

impl Counts {
    /// A usage the call told.
    pub(crate) fn see(&mut self, u: Usage) {
        self.1.see(u);
        match &mut self.0 {
            Some((_, last)) => *last = u,
            None => self.0 = Some((u, u)),
        }
    }
}

impl Inner {
    /// Tells `w`'s spread for the call of `pick` that ended, with what its provider counted.
    pub(crate) fn told_side(&self, pick: &Pick, w: Weighed<'_>, counts: Counts) {
        let Weighed { id, mut spread } = w;
        if spread.window == 0 {
            spread.window = self
                .provider(&pick.connector)
                .map_or(0, |p| p.caps(&pick.model).context);
        }
        let key = self.rate_key(pick);
        spread.rated(self.rates.of(&key));
        let alone = self.sends_alone(pick);
        if let Some((first, last)) = counts.0 {
            if alone && spread.fixed_tokens() == 0 {
                self.rates.learn(&key, spread.text_bytes(), first.prefix());
            }
            // An account's CLI adds its own beside what a1pa weighed.
            spread.count(&first, &last, !alone);
            if self.counts_requests(pick)
                && let Some(counted) = spread.counted.as_mut()
            {
                // Owned: one traffic record per context event, not in every engine event's size.
                counted.traffic = Some(Box::new(counts.1));
                counted.reported_only = !alone;
            }
        }
        // A conversation not open this run (a commit message for its folder) has no average
        // yet: the call alone. Shared out of the map, whose lock goes before the state's.
        let chat = self.chats.lock().get(id).map(Arc::clone);
        let Some(chat) = chat else {
            // Copied: the call's parts are its own average.
            spread.average = spread.shares.clone();
            return self.emit(EngineEvent::Context {
                // Owned: the event goes to every front end.
                id: id.to_string(),
                spread,
            });
        };
        let mut st = chat.st.lock();
        st.sums.add(spread.call, &spread.shares);
        spread.average = st.sums.average(spread.call);
        drop(st);
        self.emit(EngineEvent::Context {
            // Owned: the event goes to every front end.
            id: id.to_string(),
            spread,
        });
    }
}
