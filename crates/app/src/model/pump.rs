//! Event-pump task, draining, and coalescing for `Model`: collapses redundant full-state snapshots
//! and adjacent streaming chunks in a single wake-up while preserving edge-triggered transitions
//! and causal barriers, and yields via a background timer between heavy slices so window painting
//! (`WM_PAINT` on Windows yields only when the foreground task queue goes idle) is never starved.

use std::collections::{HashMap, VecDeque};
use std::time::{Duration, Instant};

use alpaa_engine::EngineEvent;
use alpaa_engine::conversations::Meta;
use gpui::{Context, Task};
use tokio::sync::mpsc::UnboundedReceiver;
use tokio::sync::mpsc::error::TryRecvError;

use super::Model;

/// Longest continuous event slice once the window is on screen: half a 60 Hz frame, leaving the
/// other half for layout, paint, and input.
const FRAME_BUDGET: Duration = Duration::from_millis(8);

/// Tighter slice while a window is open and waiting for its first frame so startup bursts never
/// delay showing the window or passing the trial check (AGENTS.md §8).
const FIRST_FRAME_BUDGET: Duration = Duration::from_millis(2);

/// Brief timer yield to let the platform message loop dispatch `WM_PAINT` and input between heavy
/// slices. `yield_now()` posts a foreground task immediately, which still preempts `WM_PAINT` on
/// Windows.
const PAINT_YIELD: Duration = Duration::from_millis(1);

/// Maximum coalesced events queued in one drain pass.
const BATCH_CAP: usize = 64;

/// Maximum raw events read from the channel in one drain pass so a storm of redundant snapshots
/// collapses quickly without monopolizing the UI thread.
const RAW_DRAIN_CAP: usize = 512;

/// Indices in the current drain buffer of replaceable full-state snapshots.
#[derive(Default)]
struct Slots {
    conversations: Option<usize>,
    connectors: Option<usize>,
    projects: Option<usize>,
    schedules: Option<usize>,
    worklists: Option<usize>,
    phones: Option<usize>,
    requests: Option<usize>,
    scripts: Option<usize>,
}

/// Extracts the initial `EngineEvent::Conversations` snapshot already queued by `Engine::start_on`
/// before `Model::new` runs, folding any startup `Metas` deltas (from `worklists::foreman`,
/// `demo::seed`, or `A1PA_FOLDER`) directly into it so `Model::new` starts with the live list
/// without a duplicate full-list clone or redundant first-frame `relist`. Any other already-queued
/// events are coalesced and returned in order to be drained first by `spawn`.
pub(super) fn take_initial(
    rx: &mut UnboundedReceiver<EngineEvent>,
) -> (Option<Vec<Meta>>, VecDeque<EngineEvent>) {
    let mut initial: Option<Vec<Meta>> = None;
    let mut reorder = false;
    // Allocated: typically a handful of startup events (Connectors, Schedules, Worklists, Requests).
    let mut rest = VecDeque::new();
    let mut slots = Slots::default();
    while let Ok(ev) = rx.try_recv() {
        match ev {
            EngineEvent::Conversations(list) => {
                initial = Some(list);
                reorder = false;
            }
            EngineEvent::Metas { set, gone } if initial.is_some() => {
                if let Some(list) = initial.as_mut() {
                    if !gone.is_empty() {
                        list.retain(|m| !gone.contains(&m.id));
                    }
                    for m in set {
                        match list.iter_mut().find(|x| x.id == m.id) {
                            Some(x) => {
                                if x.updated != m.updated {
                                    reorder = true;
                                }
                                *x = m;
                            }
                            None => {
                                list.push(m);
                                reorder = true;
                            }
                        }
                    }
                }
            }
            ev => push_coalesced(&mut rest, &mut slots, ev),
        }
    }
    if reorder && let Some(list) = initial.as_mut() {
        alpaa_engine::conversations::sort_list(list);
    }
    (initial, rest)
}

/// Spawns the foreground pump that drains `events` into `Model` in bounded, paint-yielding slices.
pub(super) fn spawn(
    initial: VecDeque<EngineEvent>,
    mut events: UnboundedReceiver<EngineEvent>,
    cx: &mut Context<Model>,
) -> Task<()> {
    cx.spawn(async move |this, cx| {
        // Reused across wake-ups so draining batches does not reallocate the queue.
        let mut pending = initial;
        let mut slice_start = Instant::now();
        let mut more_in_rx = false;
        loop {
            if pending.is_empty() {
                match events.try_recv() {
                    Ok(first) => {
                        more_in_rx = drain_into(first, &mut events, &mut pending);
                    }
                    Err(TryRecvError::Empty) => {
                        let wait_start = Instant::now();
                        let Some(first) = events.recv().await else {
                            break;
                        };
                        // Only reset the slice clock if we genuinely yielded; an event racing in
                        // between `try_recv()` and `recv().await` continues the current slice.
                        if wait_start.elapsed() >= PAINT_YIELD {
                            slice_start = Instant::now();
                        }
                        more_in_rx = drain_into(first, &mut events, &mut pending);
                    }
                    Err(TryRecvError::Disconnected) => break,
                }
            }
            // Pre-first-frame throttling applies only when a window is actually open (never in
            // windowless background host mode, where `first_frame_shown()` stays false).
            let waiting_first_frame = !crate::screen::first_frame_shown()
                && cx.update(|cx| !cx.windows().is_empty()).unwrap_or(false);
            let budget = if waiting_first_frame {
                FIRST_FRAME_BUDGET
            } else {
                FRAME_BUDGET
            };
            let mut alive = true;
            while let Some(ev) = pending.pop_front() {
                if this.update(cx, |m, cx| m.apply(ev, cx)).is_err() {
                    alive = false;
                    break;
                }
                if slice_start.elapsed() >= budget {
                    break;
                }
            }
            if !alive {
                break;
            }
            // Yield via a background timer only when more work is ready or the slice budget was
            // spent; when the channel is already drained dry, looping to `events.recv().await`
            // suspends directly without arming a timer.
            if !pending.is_empty()
                || slice_start.elapsed() >= budget
                || (waiting_first_frame && more_in_rx)
            {
                cx.background_executor().timer(PAINT_YIELD).await;
                slice_start = Instant::now();
            }
        }
    })
}

/// Drains `first` and any already-queued events from `rx` into the empty `out` buffer, coalescing
/// redundant full-state snapshots and adjacent deltas. Returns `true` if draining stopped at a
/// cap while more events may still sit in `rx`. Reuses `out`'s allocation across wake-ups.
pub(super) fn drain_into(
    first: EngineEvent,
    rx: &mut UnboundedReceiver<EngineEvent>,
    out: &mut VecDeque<EngineEvent>,
) -> bool {
    debug_assert!(out.is_empty());
    let mut slots = Slots::default();
    push_coalesced(out, &mut slots, first);
    for _ in 1..RAW_DRAIN_CAP {
        if out.len() >= BATCH_CAP {
            return true;
        }
        match rx.try_recv() {
            Ok(ev) => push_coalesced(out, &mut slots, ev),
            Err(_) => return false,
        }
    }
    true
}

fn replace_or_push(out: &mut VecDeque<EngineEvent>, slot: &mut Option<usize>, ev: EngineEvent) {
    if let Some(target) = slot.and_then(|ix| out.get_mut(ix)) {
        *target = ev;
    } else {
        *slot = Some(out.len());
        out.push_back(ev);
    }
}

/// Whether `prev` carries any goal or blocking question whose state changed or vanished in `next`,
/// meaning discarding `prev` could drop a `GoalGone` Undo notice or `CallBack` transition.
fn has_lost_edge(prev: &[Meta], next: &[Meta]) -> bool {
    // Borrowed sparse index: only conversations in `prev` with a goal or waiting question.
    let mut watched: HashMap<&str, &Meta> = HashMap::new();
    for m in prev {
        if m.goal.is_some() || alpaa_engine::questions::asks_user(m) {
            watched.insert(m.id.as_str(), m);
        }
    }
    if watched.is_empty() {
        return false;
    }
    let mut matched = 0usize;
    for m in next {
        if let Some(old) = watched.get(m.id.as_str()) {
            matched += 1;
            if old.goal != m.goal
                || alpaa_engine::questions::asks_user(old) != alpaa_engine::questions::asks_user(m)
            {
                return true;
            }
        }
    }
    // A watched conversation left `next`: keep `prev` so no transition is lost.
    matched < watched.len()
}

/// Whether merging a newer `Metas` delta (`next_set`, `next_gone`) into an earlier `Metas` delta
/// (`prev_set`, `prev_gone`) would drop a `GoalGone` Undo notice or `CallBack` transition (for
/// example clearing a question or user goal and immediately setting a new one in the same batch).
fn has_lost_edge_delta(
    prev_set: &[Meta],
    prev_gone: &[String],
    next_set: &[Meta],
    next_gone: &[String],
) -> bool {
    for old in prev_set {
        if (old.goal.is_some() || alpaa_engine::questions::asks_user(old))
            && next_gone.iter().any(|id| id == &old.id)
        {
            return true;
        }
        if let Some(new) = next_set.iter().find(|m| m.id == old.id)
            && (old.goal != new.goal
                || alpaa_engine::questions::asks_user(old)
                    != alpaa_engine::questions::asks_user(new))
        {
            return true;
        }
    }
    for id in prev_gone {
        if let Some(new) = next_set.iter().find(|m| &m.id == id)
            && (new.goal.is_some() || alpaa_engine::questions::asks_user(new))
        {
            return true;
        }
    }
    false
}

/// Merges `next_set` and `next_gone` into an existing `Metas` delta in place.
fn merge_delta(
    prev_set: &mut Vec<Meta>,
    prev_gone: &mut Vec<String>,
    next_set: Vec<Meta>,
    next_gone: Vec<String>,
) {
    for id in next_gone {
        prev_set.retain(|m| m.id != id);
        if !prev_gone.contains(&id) {
            prev_gone.push(id);
        }
    }
    for m in next_set {
        prev_gone.retain(|id| id != &m.id);
        match prev_set.iter_mut().find(|old| old.id == m.id) {
            Some(old) => *old = m,
            None => prev_set.push(m),
        }
    }
}

fn push_coalesced(out: &mut VecDeque<EngineEvent>, slots: &mut Slots, ev: EngineEvent) {
    match ev {
        EngineEvent::Conversations(next) => {
            let can_replace = slots
                .conversations
                .and_then(|ix| out.get(ix))
                .is_some_and(|prev| match prev {
                    EngineEvent::Conversations(prev_list) => !has_lost_edge(prev_list, &next),
                    _ => false,
                });
            if can_replace {
                replace_or_push(
                    out,
                    &mut slots.conversations,
                    EngineEvent::Conversations(next),
                );
            } else {
                slots.conversations = Some(out.len());
                out.push_back(EngineEvent::Conversations(next));
            }
        }
        EngineEvent::Metas { set, gone } => {
            // An empty `Metas` is a config-only flush (default effort or speed changed on the
            // empty screen): redundant when another list event is already queued, otherwise kept
            // so views still receive `Change::Config` and redraw.
            if set.is_empty() && gone.is_empty() && slots.conversations.is_some() {
                return;
            }
            let can_merge = slots
                .conversations
                .and_then(|ix| out.get(ix))
                .is_some_and(|prev| match prev {
                    EngineEvent::Metas {
                        set: prev_set,
                        gone: prev_gone,
                    } => !has_lost_edge_delta(prev_set, prev_gone, &set, &gone),
                    _ => false,
                });
            if can_merge
                && let Some(EngineEvent::Metas {
                    set: prev_set,
                    gone: prev_gone,
                }) = slots.conversations.and_then(|ix| out.get_mut(ix))
            {
                merge_delta(prev_set, prev_gone, set, gone);
            } else {
                slots.conversations = Some(out.len());
                out.push_back(EngineEvent::Metas { set, gone });
            }
        }
        EngineEvent::Connectors(_) => replace_or_push(out, &mut slots.connectors, ev),
        EngineEvent::Projects(_) => replace_or_push(out, &mut slots.projects, ev),
        EngineEvent::Schedules(_) => replace_or_push(out, &mut slots.schedules, ev),
        EngineEvent::Worklists(_) => replace_or_push(out, &mut slots.worklists, ev),
        EngineEvent::Phones(_) => replace_or_push(out, &mut slots.phones, ev),
        EngineEvent::Requests(_) => replace_or_push(out, &mut slots.requests, ev),
        EngineEvent::Scripts(_) => replace_or_push(out, &mut slots.scripts, ev),
        // Causal barriers: these read or mutate `Model::list` synchronously on apply (drafts,
        // `started_from_here` lineage on notifications, or repository folders on `Git`), so a
        // later `Conversations` snapshot must not replace one that came before them.
        EngineEvent::Draft { .. }
        | EngineEvent::Drafted { .. }
        | EngineEvent::Approval { .. }
        | EngineEvent::Git { .. } => {
            slots.conversations = None;
            out.push_back(ev);
        }
        EngineEvent::Turn { ref state, .. } if state.out_of_usage() => {
            slots.conversations = None;
            out.push_back(ev);
        }
        EngineEvent::Delta { id, thought, text } => {
            if let Some(EngineEvent::Delta {
                id: prev_id,
                thought: prev_thought,
                text: prev_text,
            }) = out.back_mut()
                && *prev_id == id
                && *prev_thought == thought
            {
                // Appends in place to the existing delta buffer rather than queuing another event.
                prev_text.push_str(&text);
            } else {
                out.push_back(EngineEvent::Delta { id, thought, text });
            }
        }
        EngineEvent::Jobs { id, jobs } => {
            if let Some(EngineEvent::Jobs {
                id: prev_id,
                jobs: prev_jobs,
            }) = out.back_mut()
                && *prev_id == id
            {
                *prev_jobs = jobs;
            } else {
                out.push_back(EngineEvent::Jobs { id, jobs });
            }
        }
        EngineEvent::Todos { id, todos } => {
            if let Some(EngineEvent::Todos {
                id: prev_id,
                todos: prev_todos,
            }) = out.back_mut()
                && *prev_id == id
            {
                *prev_todos = todos;
            } else {
                out.push_back(EngineEvent::Todos { id, todos });
            }
        }
        other => out.push_back(other),
    }
}

#[cfg(test)]
mod tests {
    use alpaa_engine::goal::{By, Goal, GoalState};
    use alpaa_engine::{TurnState, conversations};

    use super::*;

    fn meta_with(title: &str) -> Meta {
        conversations::fresh("c1".into(), None, None, title.into(), Vec::new())
    }

    fn convs(title: &str) -> EngineEvent {
        EngineEvent::Conversations(vec![meta_with(title)])
    }

    #[test]
    fn coalesces_interleaved_conversation_snapshots_and_adjacent_deltas() {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let _ = tx.send(convs("first"));
        let _ = tx.send(EngineEvent::Turn {
            id: "c1".into(),
            state: TurnState::Running,
            began: None,
        });
        let _ = tx.send(convs("second"));
        let _ = tx.send(EngineEvent::Delta {
            id: "c1".into(),
            thought: false,
            text: "hel".into(),
        });
        let _ = tx.send(EngineEvent::Delta {
            id: "c1".into(),
            thought: false,
            text: "lo".into(),
        });
        let _ = tx.send(EngineEvent::Delta {
            id: "c1".into(),
            thought: true,
            text: "hmm".into(),
        });
        let _ = tx.send(convs("third"));

        let first = rx.try_recv().unwrap();
        let mut out = VecDeque::new();
        assert!(!drain_into(first, &mut rx, &mut out));

        assert_eq!(out.len(), 4);
        match &out[0] {
            EngineEvent::Conversations(list) => assert_eq!(list[0].title, "third"),
            other => panic!("expected latest Conversations snapshot, got {other:?}"),
        }
        assert!(matches!(&out[1], EngineEvent::Turn { id, .. } if id == "c1"));
        assert!(matches!(
            &out[2],
            EngineEvent::Delta {
                id,
                thought: false,
                text
            } if id == "c1" && text == "hello"
        ));
        assert!(matches!(
            &out[3],
            EngineEvent::Delta {
                id,
                thought: true,
                text
            } if id == "c1" && text == "hmm"
        ));
    }

    #[test]
    fn preserves_conversation_snapshot_order_across_causal_barriers() {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let _ = tx.send(convs("before-draft-1"));
        let _ = tx.send(convs("before-draft-2"));
        let _ = tx.send(EngineEvent::Drafted {
            id: "c1".into(),
            text: "typed".into(),
        });
        let _ = tx.send(convs("before-approval"));
        let _ = tx.send(EngineEvent::Approval {
            id: "c1".into(),
            approval: alpaa_core::Approval {
                id: "a1".into(),
                need: alpaa_core::Need::Command,
                tool: "bash".into(),
                what: "echo ok".into(),
                why: None,
                input: Default::default(),
                covers: alpaa_core::Covers::default(),
            },
        });
        let _ = tx.send(convs("after-approval-1"));
        let _ = tx.send(convs("after-approval-2"));

        let first = rx.try_recv().unwrap();
        let mut out = VecDeque::new();
        assert!(!drain_into(first, &mut rx, &mut out));

        assert_eq!(out.len(), 5);
        match &out[0] {
            EngineEvent::Conversations(list) => assert_eq!(list[0].title, "before-draft-2"),
            other => panic!("expected pre-draft snapshot, got {other:?}"),
        }
        assert!(matches!(&out[1], EngineEvent::Drafted { text, .. } if text == "typed"));
        match &out[2] {
            EngineEvent::Conversations(list) => assert_eq!(list[0].title, "before-approval"),
            other => panic!("expected pre-approval snapshot, got {other:?}"),
        }
        assert!(matches!(&out[3], EngineEvent::Approval { id, .. } if id == "c1"));
        match &out[4] {
            EngineEvent::Conversations(list) => assert_eq!(list[0].title, "after-approval-2"),
            other => panic!("expected post-approval snapshot, got {other:?}"),
        }
    }

    #[test]
    fn preserves_snapshot_when_goal_changes_between_snapshots() {
        let mut with_goal = meta_with("with-goal");
        with_goal.goal = Some(Goal {
            id: 2,
            by: By::Agent,
            text: "agent goal".into(),
            state: GoalState::On,
            round: 0,
            at: 10,
            checking: false,
            why: None,
            next: None,
            limit: None,
            from: None,
            limited: false,
        });
        let cleared = meta_with("cleared");

        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let _ = tx.send(EngineEvent::Conversations(vec![with_goal]));
        let _ = tx.send(EngineEvent::Conversations(vec![cleared]));

        let first = rx.try_recv().unwrap();
        let mut out = VecDeque::new();
        assert!(!drain_into(first, &mut rx, &mut out));
        assert_eq!(out.len(), 2, "goal transition must not be coalesced away");
    }

    #[test]
    fn respects_batch_cap_for_distinct_events_and_collapses_snapshot_flood() {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        for n in 0..200 {
            let _ = tx.send(convs(&format!("v{n}")));
        }
        let first = rx.try_recv().unwrap();
        let mut out = VecDeque::new();
        assert!(!drain_into(first, &mut rx, &mut out));
        assert_eq!(out.len(), 1);
        match &out[0] {
            EngineEvent::Conversations(list) => assert_eq!(list[0].title, "v199"),
            other => panic!("expected collapsed snapshot, got {other:?}"),
        }

        // Distinct non-coalescable events stop at BATCH_CAP and report `more_in_rx == true`.
        for n in 0..(BATCH_CAP + 20) {
            let _ = tx.send(EngineEvent::Opened {
                id: format!("m{n}"),
                count: 0,
            });
        }
        let first = rx.try_recv().unwrap();
        out.clear();
        assert!(drain_into(first, &mut rx, &mut out));
        assert_eq!(out.len(), BATCH_CAP);
    }

    #[test]
    fn take_initial_extracts_startup_list_folds_startup_metas_and_coalesces_rest() {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let _ = tx.send(EngineEvent::Conversations(Vec::new()));
        let _ = tx.send(EngineEvent::Connectors(Vec::new()));
        let mut c1 = conversations::fresh("c1".into(), None, None, "first".into(), Vec::new());
        c1.updated = 10;
        let _ = tx.send(EngineEvent::Metas {
            set: vec![c1],
            gone: Vec::new(),
        });
        let _ = tx.send(EngineEvent::Connectors(Vec::new()));
        let mut c2 = conversations::fresh("c2".into(), None, None, "second".into(), Vec::new());
        c2.updated = 20;
        let _ = tx.send(EngineEvent::Metas {
            set: vec![c2],
            gone: Vec::new(),
        });

        let (initial, rest) = take_initial(&mut rx);
        let initial = initial.expect("startup Conversations must be extracted");
        assert_eq!(initial.len(), 2);
        // Sorted most-recently-updated first after folding startup Metas.
        assert_eq!(initial[0].id, "c2");
        assert_eq!(initial[1].id, "c1");
        // Duplicate Connectors collapsed via push_coalesced; folded Metas removed from rest.
        assert_eq!(rest.len(), 1);
        assert!(matches!(&rest[0], EngineEvent::Connectors(_)));
    }

    #[test]
    fn coalesces_consecutive_metas_deltas_and_preserves_watched_edges() {
        let mut a1 = conversations::fresh("a".into(), None, None, "a1".into(), Vec::new());
        let mut a2 = a1.clone();
        a2.title = "a2".into();
        let b1 = conversations::fresh("b".into(), None, None, "b1".into(), Vec::new());

        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let _ = tx.send(EngineEvent::Metas {
            set: vec![a1.clone()],
            gone: Vec::new(),
        });
        let _ = tx.send(EngineEvent::Metas {
            set: vec![a2.clone(), b1.clone()],
            gone: Vec::new(),
        });
        let first = rx.try_recv().unwrap();
        let mut out = VecDeque::new();
        assert!(!drain_into(first, &mut rx, &mut out));
        assert_eq!(out.len(), 1);
        match &out[0] {
            EngineEvent::Metas { set, gone } => {
                assert_eq!(set.len(), 2);
                assert!(set.iter().any(|m| m.id == "a" && m.title == "a2"));
                assert!(set.iter().any(|m| m.id == "b" && m.title == "b1"));
                assert!(gone.is_empty());
            }
            other => panic!("expected merged Metas delta, got {other:?}"),
        }

        // Goal transitions on the same id must NOT be merged away in either direction
        // (set -> cleared AND cleared -> set).
        let agent_goal = Some(Goal {
            id: 7,
            by: By::Agent,
            text: "ship".into(),
            state: GoalState::On,
            round: 0,
            at: 1,
            checking: false,
            why: None,
            next: None,
            limit: None,
            from: None,
            limited: false,
        });
        a1.goal = agent_goal.clone();
        let _ = tx.send(EngineEvent::Metas {
            set: vec![a1.clone()],
            gone: Vec::new(),
        });
        let _ = tx.send(EngineEvent::Metas {
            set: vec![a2.clone()],
            gone: Vec::new(),
        });
        let first = rx.try_recv().unwrap();
        out.clear();
        assert!(!drain_into(first, &mut rx, &mut out));
        assert_eq!(
            out.len(),
            2,
            "watched goal set -> cleared delta transition must stay distinct"
        );

        let _ = tx.send(EngineEvent::Metas {
            set: vec![a2],
            gone: Vec::new(),
        });
        let _ = tx.send(EngineEvent::Metas {
            set: vec![a1],
            gone: Vec::new(),
        });
        let first = rx.try_recv().unwrap();
        out.clear();
        assert!(!drain_into(first, &mut rx, &mut out));
        assert_eq!(
            out.len(),
            2,
            "cleared -> set goal transition must stay distinct to avoid false GoalGone"
        );

        // Standalone empty config-flush Metas is preserved so observers redraw.
        let _ = tx.send(EngineEvent::Metas {
            set: Vec::new(),
            gone: Vec::new(),
        });
        let first = rx.try_recv().unwrap();
        out.clear();
        assert!(!drain_into(first, &mut rx, &mut out));
        assert_eq!(out.len(), 1);
        assert!(matches!(
            &out[0],
            EngineEvent::Metas { set, gone } if set.is_empty() && gone.is_empty()
        ));
    }
}
