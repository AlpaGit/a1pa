//! Reports and messages from one conversation to another, on their way to its journal. Kept in its
//! meta from the moment they are posted (`Meta::mail`: a crash loses none), gathered for a moment
//! of quiet (three children that finish together make one turn of their parent, and a child that
//! writes then finishes wakes it once), then logged as `work` messages, each one once: its place in
//! the journal is written to the disk before it goes there, as a user's message's is
//! (`chat::send`), and the journal is its receipt after a crash. The running call takes them
//! between two tool calls; else they start a turn.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use alpaa_core::Kind;
use alpaa_memory::{Memory, NewMsg, Root};

use crate::chat::{Chat, Range, kick};
use crate::conversations::Mail;
use crate::{EngineEvent, Inner};

/// The quiet a conversation's mail waits for: each new one starts it again.
const QUIET: Duration = Duration::from_secs(2);

/// How long mail the disk refused waits before it is logged again.
const RELOG: Duration = Duration::from_secs(5);

/// How long mail for a conversation that did not open waits before it is tried again.
const REOPEN: Duration = Duration::from_secs(60);

/// Under test, the quiet in milliseconds (0: `QUIET`): a test waits a moment, never two seconds.
static TEST_QUIET: AtomicU64 = AtomicU64::new(0);

/// Tests only: the quiet the mail waits for, shorter than a user's (`QUIET`).
pub fn tests_quiet(quiet: Duration) {
    TEST_QUIET.store(quiet.as_millis().max(1) as u64, Ordering::Relaxed);
}

/// Tests only: conversation `id`'s mail delivered now, whatever its quiet (a test that sets a
/// long one delivers when it has seen what it waits for, never after a real wait).
#[doc(hidden)]
pub fn tests_deliver(engine: &crate::Engine, id: &str) {
    arm(&engine.inner, id, Duration::ZERO);
}

fn quiet() -> Duration {
    match TEST_QUIET.load(Ordering::Relaxed) {
        0 => QUIET,
        ms => Duration::from_millis(ms),
    }
}

impl Inner {
    /// Mail for conversation `to`, kept in its meta, delivered after the quiet. In the trash, it
    /// is kept for an Undo to deliver (`restored`). False: no such conversation.
    pub(crate) fn post_mail(self: &Arc<Self>, to: &str, text: String) -> bool {
        let posted = {
            let mut convs = self.convs.lock();
            match convs.get(to).map(|m| m.trashed.is_none()) {
                Some(live) => {
                    convs.update(to, |m| m.mail.push(Mail { at: None, text }));
                    Some(live)
                }
                None => None,
            }
        };
        match posted {
            Some(true) => arm(self, to, quiet()),
            Some(false) => {}
            None => tracing::info!("mail for conversation {to} left: it is gone"),
        }
        posted.is_some()
    }

    /// Conversations back from the trash: the mail they kept there goes now.
    pub(crate) fn restored(self: &Arc<Self>, ids: &[&str]) {
        for id in ids {
            let has = self
                .convs
                .lock()
                .get(id)
                .is_some_and(|m| m.mail.iter().any(|x| x.at.is_none()));
            if has {
                arm(self, id, Duration::ZERO);
            }
        }
    }
}

/// Delivers `to`'s mail once `after` passed with no other mail for it.
pub(crate) fn arm(inner: &Arc<Inner>, to: &str, after: Duration) {
    let n = inner.subchats.next.fetch_add(1, Ordering::Relaxed);
    // Its key owned by the map while the quiet lasts.
    inner.subchats.quiet.lock().insert(to.to_string(), n);
    // Shared with the task that waits; the id copied for it.
    let (shared, to) = (Arc::clone(inner), to.to_string());
    inner.rt.spawn(async move {
        tokio::time::sleep(after).await;
        let last = {
            let mut quiet = shared.subchats.quiet.lock();
            let last = quiet.get(&to) == Some(&n);
            if last {
                quiet.remove(&to);
            }
            last
        };
        if last {
            deliver(&shared, &to).await;
        }
    });
}

/// Logs what waits in `to`'s mail and hands it to its turns.
async fn deliver(inner: &Arc<Inner>, to: &str) {
    if inner.leaving() {
        return;
    }
    {
        let convs = inner.convs.lock();
        match convs.get(to) {
            None => return,
            // In the trash: kept for an Undo, nothing reaches it meanwhile (`restored`).
            Some(m) if m.trashed.is_some() => return,
            Some(m) if m.mail.iter().all(|x| x.at.is_some()) => return,
            Some(_) => {}
        }
    }
    // One delivery at a time per conversation: another under way, this one comes after it.
    if !inner.subchats.delivering.lock().insert(to.to_string()) {
        arm(inner, to, quiet());
        return;
    }
    deliver_now(inner, to).await;
    inner.subchats.delivering.lock().remove(to);
}

async fn deliver_now(inner: &Arc<Inner>, to: &str) {
    let Some(chat) = inner.chat(to).await else {
        tracing::warn!("conversation {to}: not open, its mail tried again in a minute");
        arm(inner, to, REOPEN);
        return;
    };
    if inner.leaving() {
        return;
    }
    // Where they go, on disk for good before they go there (`Meta::mail`); none for a
    // conversation trashed meanwhile.
    let count = chat.mem.count();
    // Allocated: the texts to log, copied out of the list's lock (a few reports).
    let mut texts = Vec::new();
    {
        let mut convs = inner.convs.lock();
        if convs.get(to).is_none_or(|m| m.trashed.is_some()) {
            return;
        }
        convs.update(to, |m| {
            // A child tidied out of its track that gets work again comes back to it: it never
            // works hidden among the settled ones.
            if m.launched_by.is_some() && m.mail.iter().any(|x| x.at.is_none()) {
                m.settled = false;
            }
            for x in m.mail.iter_mut().filter(|x| x.at.is_none()) {
                x.at = Some(count);
                // Copied: the meta keeps its own until the journal holds it for good.
                texts.push(x.text.clone());
            }
        });
    }
    if texts.is_empty() {
        return;
    }
    sync_meta(inner, to).await;
    // Trashed while the meta went to the disk: kept for an Undo, not logged.
    if inner
        .convs
        .lock()
        .get(to)
        .is_none_or(|m| m.trashed.is_some())
    {
        unplace(inner, to, count);
        return;
    }
    // Allocated: the journal owns what it logs.
    let msgs = texts
        .iter()
        .map(|t| NewMsg::new(Kind::Work, t.clone()))
        .collect();
    match chat.logged(|mem| mem.push(msgs)) {
        Ok(roots) => {
            let ranges = ranges(&roots);
            // A review that found nothing waits in the journal: it opens no turn. Allocated: a
            // flag per message logged, a few.
            // So does the report of a work list's item to its coordinator: a1pa leads that work,
            // the user reads it there (`worklists`).
            let quiet: Vec<bool> = if ranges.len() == texts.len() {
                texts
                    .iter()
                    .map(|t| found_nothing(t) || inner.worklist_report(to, t))
                    .collect()
            } else {
                vec![false; ranges.len()]
            };
            inner.emit(EngineEvent::Logged {
                // Owned: the event outlives this borrow.
                id: to.to_string(),
                roots,
            });
            // Out of the meta once the journal holds them for good (it flushes by batches).
            let flushed = chat.mem.flushed();
            // Shared with the wait; the id copied for it.
            let (shared, id) = (Arc::clone(inner), to.to_string());
            inner.rt.spawn(async move {
                flushed.await;
                shared
                    .convs
                    .lock()
                    .update(&id, |m| m.mail.retain(|x| x.at != Some(count)));
            });
            hand(inner, &chat, ranges, &quiet);
        }
        Err(e) => {
            tracing::warn!("conversation {to}: mail not logged: {e}; tried again shortly");
            unplace(inner, to, count);
            arm(inner, to, RELOG);
        }
    }
}

/// The mail placed at `count` not logged after all: placed again by its next delivery.
fn unplace(inner: &Inner, to: &str, count: u64) {
    inner.convs.lock().update(to, |m| {
        for x in m.mail.iter_mut().filter(|x| x.at == Some(count)) {
            x.at = None;
        }
    });
}

/// The meta, on the disk itself (not only in the system's cache), before what it says goes to
/// the journal.
async fn sync_meta(inner: &Arc<Inner>, id: &str) {
    let saver = Arc::clone(&inner.saver);
    // Owned: the blocking task that syncs it outlives the lock.
    let meta = inner.convs.lock().dir(id).join("meta.json");
    let _ = tokio::task::spawn_blocking(move || {
        saver.flush_path(&meta);
        if let Err(e) = crate::saver::sync(&meta) {
            tracing::warn!("{}: {e}", meta.display());
        }
    })
    .await;
}

/// The messages `roots` hold, each from its first page to past its last.
fn ranges(roots: &[Root]) -> Vec<Range> {
    let mut out = Vec::new();
    let mut start = None;
    for r in roots {
        let first = *start.get_or_insert(r.i);
        if !r.more {
            out.push((first, r.i + 1));
            start = None;
        }
    }
    out
}

/// Messages logged: to the running call if nothing waits before them and they go whole beside its
/// view, else to the next call.
/// Whether `text` is a review of a1pa's reviewer that found nothing (`review`).
fn found_nothing(text: &str) -> bool {
    super::said::read(Kind::Work, text)
        .is_some_and(|r| r.said == super::said::Said::Reviewed && r.findings == Some(0))
}

/// Hands what was logged to the call at work, else to the next turn; `quiet`, for each, that it
/// opens no turn of its own (it is read with the next one).
fn hand(inner: &Arc<Inner>, chat: &Arc<Chat>, ranges: Vec<Range>, quiet: &[bool]) {
    let Some(&(first, _)) = ranges.first() else {
        return;
    };
    // Read before the chat's lock, as a user's message is (`chat::send`): their texts and images
    // are read from the disk.
    let (running, mut reader, call) = {
        let st = chat.st.lock();
        (st.inbox.is_some(), st.reader, st.calls)
    };
    let says: Vec<alpaa_core::Say> = if running && chat.mem.whole(first) == first {
        // Allocated: one message each, handed to the call.
        ranges
            .iter()
            .map(|&(a, b)| {
                let (text, images) = chat.mem.say(a, b);
                crate::attach::for_model(&inner.files, text, &images, &mut reader)
            })
            .collect()
    } else {
        Vec::new()
    };
    let mut st = chat.st.lock();
    let mut waits = false;
    let takes = !says.is_empty() && st.wait.is_empty() && st.calls == call;
    let mut says = says.into_iter();
    for (k, range) in ranges.into_iter().enumerate() {
        let given = takes
            && says
                .next()
                .is_some_and(|say| st.inbox.as_ref().is_some_and(|i| i.send(say).is_ok()));
        if given {
            st.sent.push(range);
        } else if quiet.get(k).copied().unwrap_or(false) {
            // In the journal: the next turn reads it in its view.
        } else {
            // In the journal's order: a user's message logged meanwhile may wait already.
            let at = st.wait.partition_point(|r| r.0 < range.0);
            st.wait.insert(at, range);
            waits = true;
        }
    }
    drop(st);
    // After the user's Stop, they wait for the user's next message rather than start a turn.
    if waits && !inner.subchats.held.lock().contains(&chat.id) {
        kick(inner, chat);
    }
}

/// At its opening, what an earlier run left in a conversation's mail: what its journal holds since
/// the place written for it is done, the rest goes (at once: its quiet passed long ago).
pub(crate) fn recover(inner: &Arc<Inner>, chat: &Arc<Chat>) {
    let id = &chat.id;
    let mut left = false;
    {
        let mut convs = inner.convs.lock();
        if convs.get(id).is_none_or(|m| m.mail.is_empty()) {
            return;
        }
        convs.update(id, |m| {
            m.mail.retain_mut(|x| match x.at {
                Some(at) if logged_since(&chat.mem, at, &x.text) => false,
                _ => {
                    x.at = None;
                    left = true;
                    true
                }
            });
        });
    }
    if left {
        arm(inner, id, Duration::ZERO);
    }
}

/// Whether `text` was logged as a `work` message from `at` on.
fn logged_since(mem: &Memory, at: u64, text: &str) -> bool {
    let count = mem.count();
    let mut i = at;
    while i < count {
        let Some(r) = mem.message(i) else {
            return false;
        };
        let mut end = i + 1;
        while end < count && mem.message(end - 1).is_some_and(|p| p.more) {
            end += 1;
        }
        // Its pages joined (a few at most, read once at a start after a crash).
        if r.kind == Kind::Work && mem.say(i, end).0 == text {
            return true;
        }
        i = end;
    }
    false
}
