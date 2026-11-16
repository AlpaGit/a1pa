//! User-selected simultaneous work limits. Admission and creation share `Book::launching`;
//! there is no queue of tasks whose instructions could become stale while another runs.

use std::num::NonZeroU32;
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::conversations::{Conversations, Meta};
use crate::{Engine, Inner};

#[cfg(test)]
mod tests;

pub mod said;

/// Subagent settings, inherited as one choice. Copy: two optional counts and one flag.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Limits {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub total: Option<NonZeroU32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub each: Option<NonZeroU32>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub a1pa_only: bool,
}

impl<'de> Deserialize<'de> for Limits {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        read(d)
    }
}

impl Limits {
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

/// Read each control independently. `Config::unknown` retains options of a newer shape.
pub(crate) fn read<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Limits, D::Error> {
    // Transient owned fields: inspect future shapes once per load without rejecting neighboring
    // controls; only three Copy values survive this generic deserializer.
    let v = serde_json::Value::deserialize(d)?;
    let count = |key: &str| {
        v.get(key)
            .and_then(|v| v.as_u64())
            .and_then(|n| u32::try_from(n).ok())
            .and_then(NonZeroU32::new)
    };
    Ok(Limits {
        total: count("total"),
        each: count("each"),
        a1pa_only: v
            .get("a1pa_only")
            .and_then(|v| v.as_bool())
            .unwrap_or(false),
    })
}

/// What a conversation's controls show. Copy: the settings and two simultaneous counts.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Status {
    /// The conversation's choice; none follows its parent, then the settings.
    pub own: Option<Limits>,
    /// The inherited choice, with every ancestor's stricter counts respected.
    pub limits: Limits,
    /// Working descendants in the scope of the displayed total limit.
    pub total_active: usize,
    /// Working children this agent started directly.
    pub each_active: usize,
}

impl Engine {
    /// The global controls, copied without cloning the rest of the configuration.
    pub fn subagent_defaults(&self) -> Limits {
        self.inner.config.read().subagents
    }
    /// A conversation's subagent controls, read without copying its journal or configuration.
    pub fn subagent_status(&self, id: &str) -> Status {
        self.inner.subagent_status(id)
    }

    /// Its own family settings; none follows its parent, then the global settings.
    pub fn set_subagents(&self, id: &str, limits: Option<Limits>) {
        self.inner.convs.lock().update(id, |m| m.subagents = limits);
        self.inner.emit_conversations();
    }
}

/// Whether `id` is below `ancestor`, following launch parentage only, never branch parentage.
fn below(convs: &Conversations, id: &str, ancestor: &str) -> bool {
    let parent = |id| convs.get(id).and_then(|m| m.launched_by.as_deref());
    let mut at = parent(id);
    let mut fast = at;
    while let Some(id) = at {
        if id == ancestor {
            return true;
        }
        at = parent(id);
        fast = fast.and_then(parent).and_then(parent);
        if at.is_some() && at == fast {
            break;
        }
    }
    false
}

/// The caller first, then its launch ancestors, once each even if metadata was damaged.
fn lineage<'a>(convs: &'a Conversations, id: &str) -> Vec<&'a Meta> {
    // Borrowed metas, held under the list's lock: no whole meta or id is copied.
    let mut line = Vec::new();
    let mut at = convs.get(id);
    while let Some(m) = at {
        if line.iter().any(|a: &&Meta| a.id == m.id) {
            break;
        }
        line.push(m);
        at = m.launched_by.as_deref().and_then(|by| convs.get(by));
    }
    line
}

/// The nearest choice, tightened by every ancestor; its total's scope is kept for the count.
fn policy<'a>(line: &[&'a Meta], global: Limits, id: &'a str) -> (Limits, &'a str) {
    let mut limits = line.iter().find_map(|m| m.subagents).unwrap_or(global);
    let mut scope = id;
    for (k, m) in line.iter().enumerate() {
        let setting = m
            .subagents
            .or_else(|| (k + 1 == line.len()).then_some(global));
        if let Some(s) = setting {
            if let Some(n) = s.total
                && limits.total.is_none_or(|old| n <= old)
            {
                limits.total = Some(n);
                scope = &m.id;
            }
            if let Some(n) = s.each {
                limits.each = Some(limits.each.map_or(n, |old| old.min(n)));
            }
        }
    }
    (limits, scope)
}

impl Inner {
    /// Only a1pa's launch path can enforce a family count across several CLI processes.
    pub(crate) fn native_subagents(&self, id: &str) -> bool {
        let global = self.config.read().subagents;
        let convs = self.convs.lock();
        let (l, _) = policy(&lineage(&convs, id), global, id);
        !l.a1pa_only && l.total.is_none() && l.each.is_none()
    }

    /// A slot stays occupied through retry, approval and delivery, but not through idle time.
    pub(super) fn subagent_active(&self, m: &Meta) -> bool {
        !m.ended
            && m.trashed.is_none()
            && (self.at_work(&m.id)
                || self.began.lock().contains_key(&m.id)
                || self.subchats.judging.lock().contains(&m.id)
                || !m.mail.is_empty()
                || !m.queue.is_empty()
                || !m.sending.is_empty()
                || self.jobs.runs(&m.id))
    }

    pub(crate) fn subagent_status(&self, id: &str) -> Status {
        let global = self.config.read().subagents;
        let convs = self.convs.lock();
        let line = lineage(&convs, id);
        let Some(caller) = line.first() else {
            return Status::default();
        };
        let (limits, total_scope) = policy(&line, global, id);
        let mut total_active = 0;
        let mut each_active = 0;
        for m in convs.iter().filter(|m| self.subagent_active(m)) {
            total_active += usize::from(below(&convs, &m.id, total_scope));
            each_active += usize::from(m.launched_by.as_deref() == Some(id));
        }
        for m in convs.iter() {
            if m.id == total_scope || below(&convs, &m.id, total_scope) {
                total_active += self.cli_agents.count(&m.id);
            }
        }
        each_active += self.cli_agents.count(id);
        Status {
            own: caller.subagents,
            limits,
            total_active,
            each_active,
        }
    }

    /// Reject a child that would exceed any ancestor's scope. The caller holds `launching`
    /// until the child's task is in its metadata, so concurrent starts cannot steal one slot.
    pub(crate) fn admit_subagent(&self, caller: &str) -> Result<(), String> {
        self.admit_subagent_except(caller, None)
    }

    /// Resuming an existing child consumes its existing place, not a second one.
    pub(crate) fn admit_subagent_except(
        &self,
        caller: &str,
        except: Option<&str>,
    ) -> Result<(), String> {
        let global = self.config.read().subagents;
        let convs = self.convs.lock();
        let line = lineage(&convs, caller);
        if line.first().is_some_and(|m| m.ended) {
            return Err("This chat was ended by its parent. Only a new message from the user can restart it.".into());
        }
        let (effective, _) = policy(&line, global, caller);
        if effective.total.is_none() && effective.each.is_none() {
            return Ok(());
        }
        // Borrowed working metas, once per admission: shared by every ancestor's count and
        // the refusal, instead of copying titles or walking all conversations for each limit.
        let active: Vec<&Meta> = convs
            .iter()
            .filter(|m| Some(m.id.as_str()) != except && self.subagent_active(m))
            .collect();
        for (k, m) in line.iter().enumerate() {
            let setting = m
                .subagents
                .or_else(|| (k + 1 == line.len()).then_some(global));
            let Some(s) = setting else { continue };
            let total = active.iter().filter(|a| below(&convs, &a.id, &m.id));
            let native = convs
                .iter()
                .filter(|a| a.id == m.id || below(&convs, &a.id, &m.id))
                .map(|a| self.cli_agents.count(&a.id))
                .sum::<usize>();
            if let Some(n) = s.total
                && total.clone().count() + native >= n.get() as usize
            {
                let mut out = refusal("total", n, &m.id, total);
                for a in convs
                    .iter()
                    .filter(|a| a.id == m.id || below(&convs, &a.id, &m.id))
                {
                    self.cli_agents.describe(&a.id, &mut out);
                }
                return Err(out);
            }
            let children = active
                .iter()
                .filter(|a| a.launched_by.as_deref() == Some(caller));
            if let Some(n) = s.each
                && children.clone().count() + self.cli_agents.count(caller) >= n.get() as usize
            {
                let mut out = refusal("per agent", n, &m.id, children);
                self.cli_agents.describe(caller, &mut out);
                return Err(out);
            }
        }
        Ok(())
    }

    /// A durable end belongs only to one's descendants. Stop keeps its temporary meaning for
    /// every other conversation and for tools whose original schema did not offer `end`.
    pub(crate) fn end_child(self: &Arc<Self>, caller: &str, id: &str) -> Result<(), String> {
        // Ending and admitting work are atomic, including a user send still being logged.
        let launch = self.subchats.launching.lock();
        // Owned draft notifications wait until the atomic metadata changes are complete.
        let mut drafts = Vec::new();
        let ended = {
            let mut convs = self.convs.lock();
            if !below(&convs, id, caller) {
                return Err("Only a chat you started, or one of its descendants, can be ended. Use stop_chat without end for a temporary stop.".into());
            }
            // Owned ids: all descendants stop after the list's lock is released, without
            // limiting a valid family's depth or keeping borrowed metadata across a stop.
            let ended: Vec<String> = convs
                .iter()
                .filter(|m| m.id == id || below(&convs, &m.id, id))
                .map(|m| m.id.clone())
                .collect();
            for id in &ended {
                convs.update(id, |m| {
                    m.ended = true;
                    m.wakes.clear();
                    // Copied only on end: receipts not handed to the chat state return now,
                    // atomically with the marker that prevents their lane replaying them.
                    let mut outs: Vec<_> = m
                        .sending
                        .iter_mut()
                        .filter(|s| !s.taken && !s.returned)
                        .map(|s| {
                            s.returned = true;
                            s.out.clone()
                        })
                        .collect();
                    // Move the later queued messages after those already being logged. Their
                    // removal and draft insertion share this write, so a crash loses neither.
                    outs.extend(
                        std::mem::take(&mut m.queue)
                            .into_iter()
                            .map(crate::conversations::Queued::out),
                    );
                    let text = crate::chat::returned(m, outs);
                    if !text.is_empty() {
                        // Owned: the draft event is emitted after releasing the metadata lock.
                        drafts.push((id.clone(), text));
                    }
                    if let Some(g) = &mut m.goal {
                        g.state = crate::goal::GoalState::Paused;
                        g.checking = false;
                    }
                });
            }
            ended
        };
        for (id, text) in drafts {
            self.draft_back(&id, text);
        }
        for id in ended {
            self.subchats.hold(&id);
            // Shared: stop uses the running conversation handle outside the map's lock.
            let chat = self.chats.lock().get(&id).map(Arc::clone);
            if let Some(chat) = chat {
                // Owned ids: kept until the stopped turn reports who ended it.
                self.subchats
                    .stopped_by
                    .lock()
                    .insert(id, caller.to_string());
                crate::chat::stop(self, &chat);
            }
        }
        drop(launch);
        self.emit_conversations();
        Ok(())
    }
}

fn refusal<'a>(
    kind: &str,
    n: NonZeroU32,
    scope: &str,
    active: impl Iterator<Item = &'a &'a Meta>,
) -> String {
    use std::fmt::Write;
    // Owned: one actionable tool result, with the current ids and titles, never a queued task.
    let mut out = format!(
        "Cannot start this chat: the user's {kind} subagent limit is {n} (chat {scope}). Working chats:"
    );
    for m in active {
        let _ = write!(out, "\n- {}: {}", m.id, super::prompt::name(&m.title));
    }
    out.push_str("\nNo task was queued. Continue your own work or finish your turn and wait for a report; you can stop one with stop_chat.");
    out
}
