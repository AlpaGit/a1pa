//! Observed traffic, including ordered corrections delivered after a native child ended.
use super::*;

pub(super) struct Patch {
    model: String,
    usage: alpaa_core::Usage,
    request: bool,
    completed: bool,
}

fn add(
    agent: &mut CliAgent,
    model: String,
    usage: alpaa_core::Usage,
    request: bool,
    completed: bool,
) {
    let index = agent
        .traffic
        .iter()
        .position(|m| m.model == model)
        .unwrap_or_else(|| {
            // Owned: one counter record per model used by this child, persisted with its thread.
            agent.traffic.push(alpaa_core::ModelTraffic {
                model,
                ..Default::default()
            });
            agent.traffic.len() - 1
        });
    let t = &mut agent.traffic[index].traffic;
    if request {
        t.see(usage);
        t.incomplete += u64::from(!completed);
    } else {
        t.usage.add(usage);
        if completed {
            t.incomplete = t.incomplete.saturating_sub(1);
        }
    }
}

/// Mutates the visible thread atomically. An older writer's Arc is invalidated by make_mut;
/// readers and a concurrent resume always see the latest counters, never a missing thread.
fn apply(
    h: &mut Held,
    patches: impl IntoIterator<Item = Patch>,
) -> (CliAgent, Option<Arc<Thread>>) {
    let agent = match h {
        Held::Running(t) => &mut t.agent,
        // Copied only if an older writer still holds this ended thread, a rare late correction.
        Held::Ending(t) => &mut Arc::make_mut(t).agent,
    };
    for p in patches {
        add(agent, p.model, p.usage, p.request, p.completed);
    }
    // Owned: each front end receives its updated row.
    let row = agent.clone();
    // Shared: a replacement writer uses this exact state, superseding any earlier write.
    let write = match h {
        Held::Ending(t) => Some(Arc::clone(t)),
        _ => None,
    };
    (row, write)
}

impl Inner {
    pub(super) fn cli_agent_usage(
        self: &Arc<Self>,
        id: &str,
        call: String,
        model: String,
        usage: alpaa_core::Usage,
        request: bool,
        completed: bool,
    ) {
        if call.is_empty() {
            return;
        } // Internal work has no child thread.
        let patch = Patch {
            model,
            usage,
            request,
            completed,
        };
        let mut held = self.cli_agents.held.lock();
        if let Some(h) = held
            .get_mut(id)
            .and_then(|list| list.iter_mut().find(|h| h.thread().agent.call == call))
        {
            // A resume may restore this thread before its late reader runs. Older patches
            // still precede this event, so a completion cannot overtake its first observation.
            let mut late = self.cli_agents.late.lock();
            let pending = late
                .get_mut(id)
                .and_then(|calls| calls.remove(&call))
                .unwrap_or_default();
            if late.get(id).is_some_and(HashMap::is_empty) {
                late.remove(id);
            }
            drop(late);
            let (row, write) = apply(h, pending.into_iter().chain(std::iter::once(patch)));
            drop(held);
            self.tell_cli_agent(id, row);
            if let Some(thread) = write {
                self.keep_cli_agent(id, thread);
            }
            return;
        }
        // An ended thread already on disk: queue in stream order before scheduling any IO.
        let mut late = self.cli_agents.late.lock();
        if let Some(queue) = late.get_mut(id).and_then(|calls| calls.get_mut(&call)) {
            queue.push(patch);
            return;
        }
        // Owned: only a first late correction allocates a queue and its keys; subsequent ones
        // reuse it until the blocking task registers the thread, still under the held lock.
        late.entry(id.to_string())
            .or_default()
            .insert(call.clone(), vec![patch]);
        drop(late);
        drop(held);
        // Shared with the reader; the queue keeps independent keys until it is drained.
        let (inner, id) = (Arc::clone(self), id.to_string());
        self.rt.spawn_blocking(move || {
            let _one = inner.cli_agents.writing.lock();
            let file = file_of(&folder(&inner, &id), &call);
            let kept = file.as_deref().and_then(reads::read);
            let mut held = inner.cli_agents.held.lock();
            let mut late = inner.cli_agents.late.lock();
            let patches = late
                .get_mut(&id)
                .and_then(|calls| calls.remove(&call))
                .unwrap_or_default();
            if late.get(&id).is_some_and(HashMap::is_empty) {
                late.remove(&id);
            }
            drop(late);
            if patches.is_empty() {
                return;
            } // A resumed thread already drained this queue.
            let list = held.entry(id.clone()).or_default();
            let k = list
                .iter()
                .position(|h| h.thread().agent.call == call)
                .or_else(|| {
                    // Shared: readers keep seeing this thread while corrections and its write land.
                    list.push(Held::Ending(Arc::new(kept?)));
                    Some(list.len() - 1)
                });
            let Some(k) = k else {
                return;
            };
            let (row, write) = apply(&mut list[k], patches);
            drop(held);
            inner.tell_cli_agent(&id, row);
            if let Some(thread) = write {
                inner.keep_cli_agent(&id, thread);
            }
        });
    }

    pub(super) fn keep_cli_agent(self: &Arc<Self>, id: &str, thread: Arc<Thread>) {
        let dir = folder(self, id);
        // Shared with the writing task, which lets the held thread go once written.
        let inner = Arc::clone(self);
        // Owned: the map's key, past this call.
        let id = id.to_string();
        self.rt.spawn_blocking(move || {
            let _one = inner.cli_agents.writing.lock();
            let this = |h: &Held| matches!(h, Held::Ending(t) if Arc::ptr_eq(t, &thread));
            let latest = inner
                .cli_agents
                .held
                .lock()
                .get(&id)
                .is_some_and(|l| l.iter().any(this));
            if !latest {
                return;
            }
            keep(&dir, &thread, thread.agent.ended.unwrap_or_else(now_ms));
            let mut held = inner.cli_agents.held.lock();
            if let Some(list) = held.get_mut(&id) {
                list.retain(|h| !this(h));
                if list.is_empty() {
                    held.remove(&id);
                }
            }
        });
    }
}
