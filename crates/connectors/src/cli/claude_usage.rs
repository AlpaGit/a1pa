//! Observed native requests and cumulative per-model snapshots are separate ledgers. Only the
//! end of the process reconciles them: an intermediate aggregate must not hide future work.

use super::claude_stream::read_usage;
use alpaa_core::{Subagent, Usage};
use serde_json::Value;
use std::collections::HashMap;

#[derive(Default)]
pub(crate) struct Counts {
    seen: HashMap<String, (Usage, bool)>,
    live: HashMap<String, (String, String, Usage)>,
    observed: HashMap<String, Usage>,
    totals: HashMap<String, Usage>,
    aliases: HashMap<String, String>,
    baseline: Option<HashMap<String, Usage>>,
    before: HashMap<String, Usage>,
    /// No prior snapshot was restored with this session.
    pub resumed: bool,
    /// Without a model for the main counters, an aggregate cannot safely be added to them.
    ambiguous: bool,
    covered: bool,
}

fn delta(now: Usage, was: Usage) -> Usage {
    Usage {
        input: now.input.saturating_sub(was.input),
        cache_read: now.cache_read.saturating_sub(was.cache_read),
        cache_write: now.cache_write.saturating_sub(was.cache_write),
        output: now.output.saturating_sub(was.output),
        web_searches: now.web_searches.saturating_sub(was.web_searches),
        cache_write_long: now.cache_write_long.saturating_sub(was.cache_write_long),
    }
}

/// Inserts only when needed: the common case reuses the model's counters without allocating.
fn add(map: &mut HashMap<String, Usage>, name: &str, usage: Usage) {
    if let Some(counted) = map.get_mut(name) {
        counted.add(usage);
    } else {
        // Owned: a model name once per ledger, not once per request.
        map.insert(name.to_string(), usage);
    }
}

impl Counts {
    pub fn main(&mut self, model: &str, usage: Usage) {
        self.covered = false;
        self.ambiguous |= model.is_empty();
        add(&mut self.observed, model, usage);
    }

    /// A child's message, even when its starting call predates the resumed process.
    pub fn own(&mut self, call: &str, msg: &Value) -> Option<Subagent> {
        if msg["type"] == "stream_event" {
            let event = &msg["event"];
            match event["type"].as_str()? {
                "message_start" => {
                    let message = &event["message"];
                    let mut usage = Usage::default();
                    read_usage(&mut usage, &message["usage"]);
                    // Owned: one live request per child, held until its stop or interruption.
                    self.live.insert(
                        call.to_string(),
                        (
                            message["id"].as_str()?.to_string(),
                            message["model"].as_str()?.to_string(),
                            usage,
                        ),
                    );
                }
                "message_delta" => read_usage(&mut self.live.get_mut(call)?.2, &event["usage"]),
                "message_stop" => {
                    let (id, model, usage) = self.live.remove(call)?;
                    return self.observed(call, &id, &model, usage, true);
                }
                _ => {}
            }
            return None;
        }
        if msg["type"] != "assistant" {
            return None;
        }
        let message = &msg["message"];
        let mut usage = Usage::default();
        read_usage(&mut usage, message.get("usage")?);
        // Assistant blocks carry placeholder output. Only the detailed stream counts output;
        // the final per-model snapshot supplies unobserved output globally, not to a guessed child.
        usage.output = 0;
        self.observed(
            call,
            message["id"].as_str()?,
            message["model"].as_str()?,
            usage,
            false,
        )
    }

    fn observed(
        &mut self,
        call: &str,
        id: &str,
        model: &str,
        usage: Usage,
        complete: bool,
    ) -> Option<Subagent> {
        let request = !self.seen.contains_key(id);
        if request {
            // Owned: one id per observed request; all content blocks share this record.
            self.seen.insert(id.to_string(), (Usage::default(), false));
        }
        let was = self.seen.get_mut(id)?;
        let added = delta(usage, was.0);
        was.0.add(added);
        let completed = complete && !was.1;
        was.1 |= complete;
        if !request && !completed && added == Usage::default() {
            return None;
        }
        add(&mut self.observed, model, added);
        if added != Usage::default() {
            self.covered = false;
        }
        Some(Subagent::Usage {
            // Owned: the event goes to the account and the child's read-only thread.
            call: call.to_string(),
            model: model.to_string(),
            usage: added,
            request,
            completed,
        })
    }

    /// Retains a snapshot, never bills it as a request. Normalizes both ledgers through the
    /// names the SDK actually associates, without guessing aliases from their spelling.
    pub fn result(&mut self, msg: &Value) {
        let Some(models) = msg["modelUsage"].as_object().filter(|m| !m.is_empty()) else {
            return;
        };
        let mut totals = HashMap::new();
        for (name, value) in models {
            let model = value["canonicalModel"].as_str().unwrap_or(name);
            if model != name && self.aliases.get(name).map(String::as_str) != Some(model) {
                // Owned: only aliases explicitly named by this SDK snapshot are associated.
                self.aliases.insert(name.to_string(), model.to_string());
            }
            let n = |key: &str| value[key].as_u64().unwrap_or(0);
            add(
                &mut totals,
                model,
                Usage {
                    input: n("inputTokens"),
                    cache_read: n("cacheReadInputTokens"),
                    cache_write: n("cacheCreationInputTokens"),
                    output: n("outputTokens"),
                    web_searches: n("webSearchRequests"),
                    cache_write_long: 0,
                },
            );
        }
        if self.resumed && self.baseline.is_none() {
            // Copied: only the first snapshot and observed counters, never messages or thoughts.
            self.baseline = Some(totals.clone());
            self.before = self.observed.clone();
            for (id, model, usage) in self.live.values() {
                add(
                    &mut self.before,
                    model,
                    delta(*usage, self.seen.get(id).map_or(Usage::default(), |s| s.0)),
                );
            }
        }
        self.totals = totals;
        self.covered = true;
    }

    /// Flushes only counters received so far, before a child's Ended event is persisted.
    pub fn cut(&mut self) -> Vec<Subagent> {
        let live = std::mem::take(&mut self.live);
        live.into_iter()
            .filter_map(|(call, (id, model, usage))| {
                self.observed(&call, &id, &model, usage, false)
            })
            .collect()
    }

    /// Once no more messages can arrive, add internal work not already counted as observed
    /// requests. With no trustworthy model attribution, observed usage alone is retained.
    pub fn finish(&mut self) -> Vec<Subagent> {
        if self.ambiguous || !self.covered {
            self.totals.clear();
            return Vec::new();
        }
        let normalize = |source: &HashMap<String, Usage>| {
            let mut out = HashMap::new();
            for (name, u) in source {
                add(&mut out, self.aliases.get(name).unwrap_or(name), *u);
            }
            out
        };
        let observed = normalize(&self.observed);
        let before = normalize(&self.before);
        let baseline = self.baseline.as_ref().map(normalize);
        // Allocated: at most one extra event per model, at process teardown only.
        let mut out = Vec::new();
        for (model, total) in std::mem::take(&mut self.totals) {
            let target = if self.resumed {
                let Some(base) = baseline.as_ref() else {
                    continue;
                };
                let mut target = delta(total, base.get(&model).copied().unwrap_or_default());
                target.add(before.get(&model).copied().unwrap_or_default());
                target
            } else {
                total
            };
            let added = delta(target, observed.get(&model).copied().unwrap_or_default());
            if added != Usage::default() {
                out.push(Subagent::Usage {
                    call: String::new(),
                    model,
                    usage: added,
                    request: false,
                    completed: false,
                });
            }
        }
        out
    }
}

#[cfg(test)]
mod tests;
