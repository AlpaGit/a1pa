//! a1pa leads a work list's work (`worklists`): a list that runs gets a chat for each free item,
//! `parallel` at once, each a child of its coordinator (`subchats`) in its folders, on its
//! executor's preset or its coordinator's choice, never in a freer mode than its coordinator. An
//! item its holder marks done is read by a fresh reviewer (`review`) once the holder rests: no
//! finding, it is verified; findings, the holder's next turn fixes or contests them, and that
//! turn's end verifies it (one review per item's work, as for any turn). An item whose work
//! changed and ran nothing is verified at once. A slot that frees starts the next item. Nothing
//! is ever nudged: an item whose holder says nothing for several turns is shown so to the user.

use std::sync::Arc;
use std::time::Duration;

use alpaa_core::{Mode, Pick};

use super::list::{Item, List, Phase, State};
use super::{Event, prompt, said};
use crate::Inner;
use crate::chat::Chat;
use crate::review::WorkReview;

/// Whether conversation `id` holds an item of `l` that is not verified yet: its turns are
/// reviewed by the list, once the item is done, not each one (`review`).
pub(crate) fn holds_unverified(l: &List, id: &str) -> bool {
    !l.trashed
        && l.items.iter().any(|i| {
            i.holder.as_deref() == Some(id)
                && matches!(i.state, State::Todo | State::Doing | State::Done)
        })
}

/// Whether item `i` takes one of the list's slots: held by a conversation alive, at work or under
/// review.
fn busy(i: &Item, alive: &impl Fn(&str) -> bool) -> bool {
    let held = i.holder.as_deref().is_some_and(alive);
    held && (i.state == State::Doing || (i.state == State::Done && i.review != Phase::None))
}

/// List `list` runs or pauses. Running, it gets a coordinator first if it has none alive: the
/// conversation it was started from (`from`), else a new one in its project.
pub(crate) fn run(inner: &Arc<Inner>, list: &str, on: bool, from: Option<String>) {
    if on {
        let has = inner
            .worklists
            .read(list, |l| {
                l.coordinator.as_deref().is_some_and(|c| inner.alive(c))
            })
            .unwrap_or(false);
        if !has {
            let coordinator = match from.filter(|f| inner.alive(f)) {
                Some(f) => f,
                None => new_coordinator(inner, list),
            };
            // Allocated: the one event, once.
            let ev = vec![Event::Coordinator(Some(coordinator))];
            inner.worklists.change(list, |_| (ev, ()));
        }
    }
    inner.worklists.change(list, |l| {
        // Allocated: the one event, or none.
        let ev = (l.running != on).then_some(Event::Running(on));
        (ev.into_iter().collect(), ())
    });
    inner.emit_worklists();
    pump(inner, list);
}

/// A new conversation that coordinates list `list`, in its project, named after it.
fn new_coordinator(inner: &Arc<Inner>, list: &str) -> String {
    let (title, folders) = inner
        .worklists
        .read(list, |l| {
            // Owned: the conversation keeps its title and folders.
            let title = said::show_list().replace("{title}", &l.title);
            (title, l.project.iter().cloned().collect::<Vec<_>>())
        })
        .unwrap_or_default();
    let made = inner.convs.lock().create(None, None, title, folders);
    inner.emit_conversations();
    made.id
}

/// Leads list `list`'s work on, off the caller's thread: one pump at a time.
pub(crate) fn pump(inner: &Arc<Inner>, list: &str) {
    // Shared with the task that leads the work; the id copied for it.
    let (shared, list) = (Arc::clone(inner), list.to_string());
    inner.rt.spawn(async move {
        let _one = shared.worklists.pumping.lock().await;
        pump_now(&shared, &list).await;
    });
}

/// Every running list led on (the engine's start: a list that ran before goes on).
pub(crate) fn pump_all(inner: &Arc<Inner>) {
    let running = inner.worklists.each(|l| {
        // Owned: the ids outlive the book's lock.
        (l.running && !l.trashed).then(|| l.id.clone())
    });
    for list in running {
        pump(inner, &list);
    }
}

/// The lists conversation `id` coordinates led on (it came back from the trash).
pub(crate) fn pump_coordinated(inner: &Arc<Inner>, id: &str) {
    let lists = inner.worklists.each(|l| {
        // Owned: the ids outlive the book's lock.
        (l.coordinator.as_deref() == Some(id)).then(|| l.id.clone())
    });
    for list in lists {
        pump(inner, &list);
    }
}

/// The items done whose holder rests get their review, then free slots get their items' chats.
async fn pump_now(inner: &Arc<Inner>, list: &str) {
    // Paused, a list spends nothing: its reviews wait too.
    if inner.worklists.read(list, |l| l.running) != Some(true) {
        return;
    }
    let reviewed = review_due(inner, list).await;
    let mut started = false;
    while let Some(child) = start_next(inner, list) {
        started = true;
        // Its task is in its meta already, from its first write: it goes at once.
        crate::subchats::mail::arm(inner, &child, Duration::ZERO);
    }
    if started {
        inner.emit_conversations();
    }
    if started || reviewed {
        inner.emit_worklists();
    }
}

/// An item due for its review: its number, its holder, where its work starts, the reviewer's pick
/// (None: the settings'), and the item as the reviewer reads it.
type Due = (u32, String, u64, Option<Pick>, String);

/// The items of `list` marked done, not reviewed yet, whose holder rests: each one's work read by
/// a fresh reviewer, or verified at once when it changed and ran nothing.
async fn review_due(inner: &Arc<Inner>, list: &str) -> bool {
    let gave_up = inner.worklists.gave_up(list);
    // Owned: what each review needs, out of the book's lock (a few items); the reviewer's pick
    // copied for each, and the item as the reviewer reads it.
    let due: Vec<Due> = inner
        .worklists
        .read(list, |l| {
            let pick = l.reviewer.as_deref().and_then(|p| preset_pick(inner, p));
            l.items
                .iter()
                .filter(|i| i.state == State::Done && i.review == Phase::None)
                .filter(|i| !gave_up.contains(&i.id))
                .filter_map(|i| {
                    let h = i.holder.as_deref()?;
                    (inner.alive(h) && !inner.at_work(h)).then(|| {
                        (
                            i.id,
                            h.to_string(),
                            i.from,
                            pick.clone(),
                            prompt::for_review(l, i),
                        )
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    let any = !due.is_empty();
    for (item, holder, from, pick, words) in due {
        let Some(chat) = inner.chat(&holder).await else {
            continue;
        };
        let end = chat.mem.count();
        let ev = match inner.review_work(&chat, from, end, pick, &words) {
            WorkReview::Started(reviewer) => Event::Review {
                item,
                phase: Phase::Running(reviewer),
            },
            WorkReview::Nothing => Event::State {
                item,
                state: State::Verified,
            },
            // Done stays done: a1pa does not call it verified without a review, nor try again
            // at each pass (the user marks it, or a model comes back at the next start).
            WorkReview::Unavailable => {
                tracing::warn!("work list {list}: item {item} done, no reviewer could start");
                inner.worklists.give_up(list, item);
                continue;
            }
        };
        let verified = matches!(ev, Event::State { .. });
        // Allocated: the one event, once per item reviewed.
        let ev = vec![ev];
        inner.worklists.change(list, |_| (ev, ()));
        if verified {
            told_finished(inner, list, item);
        }
    }
    any
}

/// The next free item of `list` given a chat of its own, when the list runs and a slot is free:
/// the child made and the item taken at once, under the book's lock (no agent takes it between).
/// The child, its task waiting in its meta; None: nothing to start.
fn start_next(inner: &Arc<Inner>, list: &str) -> Option<String> {
    inner
        .worklists
        .change(list, |l| {
            let alive = |h: &str| inner.alive(h);
            if !l.running || l.trashed {
                return (Vec::new(), None);
            }
            let Some(coordinator) = l.coordinator.as_deref().filter(|c| alive(c)) else {
                return (Vec::new(), None);
            };
            let busy = l.items.iter().filter(|i| busy(i, &alive)).count();
            if busy >= usize::from(l.parallel.max(1)) {
                return (Vec::new(), None);
            }
            // To do, or in progress in a chat that is gone: taken on again.
            let Some(item) = l.items.iter().find(|i| {
                matches!(i.state, State::Todo | State::Doing)
                    && i.holder.as_deref().is_none_or(|h| !alive(h))
                    && l.ready(i)
            }) else {
                return (Vec::new(), None);
            };
            let Some(child) = make_child(inner, l, item, coordinator) else {
                return (Vec::new(), None);
            };
            let ev = Event::Claimed {
                item: item.id,
                // Owned: the event keeps who holds it; the child's id is also its answer.
                by: child.clone(),
                from: 0,
            };
            // Allocated: the one event, once per chat started.
            (vec![ev], Some(child))
        })
        .flatten()
}

/// Item `item`'s chat, a child of `coordinator` in its folders: on the executor's preset of the
/// list when it is there, else the coordinator's choice; in the preset's mode when it is no freer
/// than the coordinator's, else the coordinator's. Its task is in its meta from its first write:
/// a crash never leaves it made without it (gone, the item is simply taken on again). Its id.
fn make_child(inner: &Arc<Inner>, l: &List, item: &Item, coordinator: &str) -> Option<String> {
    let preset = l
        .executor
        .as_deref()
        .and_then(|name| {
            // Copied: the preset is read out of the settings' lock, once per chat started.
            inner
                .config
                .read()
                .presets
                .iter()
                .find(|p| p.name == name)
                .cloned()
        })
        .filter(|p| inner.provider(&p.connector).is_some());
    let base_mode = inner.mode_of(coordinator);
    let rank = |m: Mode| Mode::ALL.iter().position(|x| *x == m);
    let mode = preset
        .as_ref()
        .and_then(|p| p.mode)
        .filter(|m| rank(*m) <= rank(base_mode))
        .unwrap_or(base_mode);
    // Without a model nothing would answer it: no chat is started (the item stays to do).
    let pick = match &preset {
        Some(p) => p.pick(),
        None => inner.pick_of(coordinator)?,
    };
    let child = crate::conversations::new_id();
    let mut convs = inner.convs.lock();
    let parent = convs.get(coordinator)?;
    // Copied: the child works in its coordinator's folders, its meta keeps its own.
    let folders = parent.folders.clone();
    let text =
        crate::subchats::prompt::task(&parent.title, coordinator, &prompt::task(l, item), None);
    let parent_mode = parent.mode;
    // Owned: the child's meta keeps its id.
    convs.create_as(child.clone(), Some(pick), folders);
    convs.update(&child, |m| {
        // Owned: the child keeps its title and who started it.
        m.title = item.title.clone();
        m.launched_by = Some(coordinator.to_string());
        m.mode = if mode == base_mode {
            parent_mode
        } else {
            Some(mode)
        };
        m.mail.push(crate::conversations::Mail { at: None, text });
    });
    Some(child)
}

/// Conversations `ids` went to the trash: the items they held and had not finished go back to
/// their lists, to do, for another chat to take on (an Undo of the trash takes none back). Not
/// when a list's coordinator went with them: an Undo brings the whole work back as it was.
pub(crate) fn trashed<'a>(inner: &Arc<Inner>, ids: impl Iterator<Item = &'a str>) {
    // Borrowed: the ids, looked for in every list.
    let ids: Vec<&str> = ids.collect();
    let reviewing = |i: &Item| matches!(&i.review, Phase::Running(r) if ids.contains(&r.as_str()));
    let lists = inner.worklists.each(|l| {
        let with_it = l.coordinator.as_deref().is_some_and(|c| ids.contains(&c));
        let held = !with_it
            && l.items.iter().any(|i| {
                i.holder.as_deref().is_some_and(|h| ids.contains(&h)) && !i.state.finished()
            });
        // Owned: the ids outlive the book's lock.
        (held || l.items.iter().any(reviewing)).then(|| l.id.clone())
    });
    for list in &lists {
        inner.worklists.change(list, |l| {
            let with_it = l.coordinator.as_deref().is_some_and(|c| ids.contains(&c));
            // Allocated: an event per item given back, a few.
            let mut events: Vec<Event> = l
                .items
                .iter()
                .filter(|_| !with_it)
                .filter(|i| i.holder.as_deref().is_some_and(|h| ids.contains(&h)))
                .filter(|i| !i.state.finished())
                .map(|i| Event::Released { item: i.id })
                .collect();
            // A reviewer gone with its review unsaid: the item stays done, not reviewed again
            // on its own (as when the user stops a reviewer).
            for i in l.items.iter().filter(|i| reviewing(i)) {
                inner.worklists.give_up(&l.id, i.id);
                events.push(Event::Review {
                    item: i.id,
                    phase: Phase::None,
                });
            }
            (events, ())
        });
        pump(inner, list);
    }
    if !lists.is_empty() {
        inner.emit_worklists();
    }
}

/// A user's preset's pick, when its connector is there.
fn preset_pick(inner: &Inner, name: &str) -> Option<Pick> {
    let cfg = inner.config.read();
    let p = cfg.presets.iter().find(|p| p.name == name)?;
    inner.provider(&p.connector).is_some().then(|| p.pick())
}

/// A turn of conversation `chat` ended on its own (not stopped), its journal at `end`: an item it
/// held that answered its review is verified; one it works on that heard nothing new from it
/// counts one more quiet turn; then its lists are led on.
pub(crate) fn turn_ended(inner: &Arc<Inner>, chat: &Chat, from: Option<u64>) {
    let id = chat.id.as_str();
    let lists = inner.lists_of(id);
    // Whether this turn read the report of reviewer `r`: its findings, logged in its messages.
    let read_report = |r: &str| {
        // A turn whose start is not known answers, as before a restart.
        let Some(from) = from else {
            return true;
        };
        // Allocated: the reviewer's mark in a report's head, once per item answering.
        let mark = format!("] Chat {r} ");
        (from..chat.mem.count()).any(|k| {
            chat.mem
                .message(k)
                .is_some_and(|m| m.kind == alpaa_core::Kind::Work && m.text.contains(&mark))
        })
    };
    // The answers' turn of a review: verified (one review per item's work).
    // Owned: the ids of what changed, out of the book's lock.
    let mut finished: Vec<(String, u32)> = Vec::new();
    for list in &lists {
        inner.worklists.change(list, |l| {
            // Allocated: an event per item answering its review, a few at most.
            let events: Vec<Event> = l
                .items
                .iter()
                .filter(|i| i.holder.as_deref() == Some(id) && i.review == Phase::Answering)
                // After a restart nothing says who reviewed it: the next turn answers.
                .filter(|i| {
                    inner
                        .worklists
                        .reviewer_of(&l.id, i.id)
                        .is_none_or(|r| read_report(&r))
                })
                .map(|i| {
                    finished.push((l.id.clone(), i.id));
                    match i.state {
                        State::Done => Event::State {
                            item: i.id,
                            state: State::Verified,
                        },
                        // Taken back to work while answering: its next "done" is reviewed anew.
                        _ => Event::Review {
                            item: i.id,
                            phase: Phase::None,
                        },
                    }
                })
                .collect();
            (events, ())
        });
        inner.worklists.quiet_tick(list, id);
        pump(inner, list);
    }
    for (list, item) in finished {
        if inner
            .worklists
            .read(&list, |l| l.item(item).map(|i| i.state))
            == Some(Some(State::Verified))
        {
            told_finished(inner, &list, item);
        }
    }
    if !lists.is_empty() {
        inner.emit_worklists();
    }
}

/// a1pa's reviewer `reviewer` reported (`findings`: its findings counted, None when its reply
/// numbers none): the item it read is verified when it found nothing, else it waits for its
/// holder's answer.
pub(crate) fn reviewed(inner: &Arc<Inner>, reviewer: &str, findings: Option<usize>) {
    let Some((list, item)) = under_review(inner, reviewer) else {
        return;
    };
    let ev = match findings {
        Some(0) => Event::State {
            item,
            state: State::Verified,
        },
        _ => Event::Review {
            item,
            phase: Phase::Answering,
        },
    };
    let verified = matches!(ev, Event::State { .. });
    if !verified {
        inner.worklists.reviewed_by(&list, item, reviewer);
    }
    // Allocated: the one event, once per review.
    let ev = vec![ev];
    inner.worklists.change(&list, |_| (ev, ()));
    if verified {
        told_finished(inner, &list, item);
    }
    inner.emit_worklists();
    pump(inner, &list);
}

/// a1pa's reviewer `reviewer` stopped before its review (the user's Stop, a failure only the user
/// repairs): the item stays done, unreviewed, and is not reviewed again on its own (the panel
/// marks it verified, or the user starts its work anew).
pub(crate) fn review_stopped(inner: &Arc<Inner>, reviewer: &str) {
    let Some((list, item)) = under_review(inner, reviewer) else {
        return;
    };
    inner.worklists.give_up(&list, item);
    inner.worklists.change(&list, |_| {
        let ev = Event::Review {
            item,
            phase: Phase::None,
        };
        // Allocated: the one event, once.
        (vec![ev], ())
    });
    inner.emit_worklists();
    pump(inner, &list);
}

/// The list and item reviewer `reviewer` reads.
fn under_review(inner: &Inner, reviewer: &str) -> Option<(String, u32)> {
    inner
        .worklists
        .each(|l| {
            l.items
                .iter()
                .find(|i| matches!(&i.review, Phase::Running(r) if r == reviewer))
                // Owned: the id outlives the book's lock.
                .map(|i| (l.id.clone(), i.id))
        })
        .into_iter()
        .next()
}

/// An item verified: every interface says it in one calm line.
fn told_finished(inner: &Arc<Inner>, list: &str, item: u32) {
    let said = inner.worklists.read(list, |l| {
        let title = l.item(item).map(|i| i.title.as_str()).unwrap_or_default();
        // Allocated: the line, once per item verified.
        said::finished()
            .replace("{n}", &item.to_string())
            .replace("{title}", title)
    });
    if let Some(text) = said {
        inner.emit(crate::EngineEvent::WorklistDone {
            // Owned: the event outlives the list's read.
            list: list.to_string(),
            item,
            text,
        });
    }
}

impl super::Book {
    /// The items of list `list` whose review stopped before it ended, not reviewed again on their
    /// own (in memory: a restart tries once more).
    pub(crate) fn gave_up(&self, list: &str) -> Vec<u32> {
        // Allocated: their numbers, read out of the set's lock (a few at most).
        self.gave_up
            .lock()
            .iter()
            .filter(|(l, _)| l == list)
            .map(|(_, i)| *i)
            .collect()
    }

    fn give_up(&self, list: &str, item: u32) {
        // Owned: kept while the process lives.
        self.gave_up.lock().insert((list.to_string(), item));
    }

    /// Item `item` of `list` answers the findings of `reviewer` (in memory: a restart forgets it).
    fn reviewed_by(&self, list: &str, item: u32, reviewer: &str) {
        // Owned: kept while the item answers.
        self.reviewers
            .lock()
            .insert((list.to_string(), item), reviewer.to_string());
    }

    /// Who reviewed item `item` of `list`, while it answers.
    fn reviewer_of(&self, list: &str, item: u32) -> Option<String> {
        // Copied: the id outlives the lock; the key is built once per question.
        self.reviewers
            .lock()
            .get(&(list.to_string(), item))
            .cloned()
    }
}
