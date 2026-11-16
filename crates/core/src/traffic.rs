//! Observed request traffic, separate from cumulative provider snapshots.

use crate::Usage;
use serde::{Deserialize, Serialize};

/// Observed requests, kept apart from a provider's cumulative session totals. Copied: counters.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Traffic {
    pub requests: u64,
    pub usage: Usage,
    pub first: u64,
    pub last: u64,
    pub peak: u64,
    /// Requests whose output was not fully reported by a detailed stream.
    #[serde(default)]
    pub incomplete: u64,
}

impl Traffic {
    /// One completed request, or a newly observed request whose counters may grow later.
    pub fn see(&mut self, usage: Usage) {
        if self.requests == 0 {
            self.first = usage.prefix();
        }
        self.requests += 1;
        self.last = usage.prefix();
        self.peak = self.peak.max(self.last);
        self.usage.add(usage);
    }
}

/// One native subagent's observed traffic on a model. Cloned for its read-only inspector.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelTraffic {
    pub model: String,
    pub traffic: Traffic,
}
