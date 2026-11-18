//! An inbox entry stays retractable until the connector is ready to submit it.

use std::fmt::Debug;
use std::sync::Arc;

use crate::{BoxFuture, Say};

/// A pending message is owned by the engine's durable queue, not by a connector's buffer.
pub trait PendingInput: Send + Sync + Debug {
    /// Non-consuming validity check before a transport interrupts work for this input.
    fn pending(&self) -> bool {
        true
    }
    fn claim(&self) -> BoxFuture<'_, Option<Say>>;
}

/// Clone: connectors may retain an unsubmitted input across a protocol retry. The shared ticket
/// still admits its message only once; copying its text would lose that admission boundary.
#[derive(Clone, Debug)]
pub enum Input {
    Ready(Say),
    Pending(Arc<dyn PendingInput>),
}

impl Input {
    /// Admission is ordered: two messages sent alike still have separate queue identities.
    pub async fn claim_all(inputs: impl IntoIterator<Item = Input>) -> Vec<Say> {
        // Owned batch: the connector must keep admitted inputs for its retry/return accounting.
        let mut says = Vec::new();
        for input in inputs {
            if let Some(say) = input.claim().await {
                says.push(say);
            }
        }
        says
    }
    /// Called immediately before submission, never merely when removing an entry from the inbox.
    pub async fn claim(self) -> Option<Say> {
        match self {
            Self::Ready(say) => Some(say),
            Self::Pending(ticket) => ticket.claim().await,
        }
    }

    /// Only an already admitted message participates in `End::left`. A pending ticket's message
    /// is still in the engine queue and must neither be logged nor returned a second time.
    pub fn returned(self) -> Option<Say> {
        match self {
            Self::Ready(say) => Some(say),
            Self::Pending(_) => None,
        }
    }
}

impl From<Say> for Input {
    fn from(say: Say) -> Self {
        Self::Ready(say)
    }
}
