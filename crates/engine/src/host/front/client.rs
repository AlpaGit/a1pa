//! A `Front`'s link as a client: reaching the host, what it sends, and reaching another one when
//! it goes. Every line to the host goes through a writer thread of its own (`writer`): a command
//! never waits on the socket, and a host that takes no more lines is left and reached again.

use std::io::{BufReader, Write};
use std::net::{Shutdown, TcpStream};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{self, SyncSender};
use std::time::{Duration, Instant};

use serde_json::Value;

use super::link::{Link, OTHER_AGAIN, Reach, Role};
use super::{FrontEvent, GRACE, LinkState, spawn};
use crate::EngineEvent;
use crate::conversations::{Meta, sort_list};
use crate::host::seat::{self, Who};
use crate::host::wire::{self, Answer, Call, LINE_MAX, Out, unlisted};

/// The longest pause between two tries to reach a host.
const RETRY_MAX: Duration = Duration::from_millis(500);
/// Lines waiting to go to the host past which it counts as frozen.
const QUEUED: usize = 4096;
/// How long a line to the host may take to go.
const WRITE_WAIT: Duration = Duration::from_secs(20);
/// How long the list and the connectors that follow a welcome are awaited (shorter under test).
const WELCOME_WAIT: Duration = if cfg!(test) {
    Duration::from_secs(1)
} else {
    Duration::from_secs(3)
};

impl Link {
    /// Tries once to be the host's client.
    pub fn connect(self: &Arc<Self>) -> Reach {
        match seat::knock(&self.data, Who::Terminal, self.me) {
            Some((Answer::Welcome { config, engine }, (mut reader, stream))) => {
                // The list and the connectors follow the welcome at once: taken here, so the
                // front end has them as soon as it is linked (never a round trip to ask them).
                // On the handle that reads (under Windows a clone keeps its own timeouts).
                let _ = reader.get_ref().set_read_timeout(Some(WELCOME_WAIT));
                let mut first = Vec::new();
                for _ in 0..2 {
                    match wire::recv::<Out>(&mut reader, LINE_MAX) {
                        Ok(Some(out)) => first.extend(self.take(out)),
                        _ => return Reach::NoHost,
                    }
                }
                // A host may stay silent as long as it likes: a read that timed out would leave it.
                if reader.get_ref().set_read_timeout(None).is_err() {
                    return Reach::NoHost;
                }
                #[cfg(test)]
                if let Ok(mut left) = crate::host::LEFT_WAITS.lock() {
                    left.push((self.me, reader.get_ref().read_timeout().ok().flatten()));
                }
                let mut st = self.st.lock();
                if st.quit {
                    return Reach::Linked;
                }
                let Some(lines) = writer(&stream) else {
                    return Reach::NoHost;
                };
                // The drafts as this front end has them, then what waited, in order: its
                // answers come with the rest.
                let seen = self.seen(&st).into_iter().map(|command| Call {
                    n: 0,
                    command,
                    again: None,
                });
                // What went to another host run before, as sent again: a message it sent runs
                // once. To the run it first went to, as it was: that run runs a call once by its
                // number, and one lost on the way runs now (a queued message sent, a turn
                // resumed). What never went goes now, and is sent from then on.
                let now = crate::conversations::now_ms();
                st.same_run = st.engine == Some(engine);
                st.engine = Some(engine);
                let waited: Vec<Call> = st
                    .waiting
                    .iter_mut()
                    .map(|(n, p)| {
                        let again = p.sent.filter(|_| p.to != Some(engine));
                        p.sent.get_or_insert(now);
                        p.to.get_or_insert(engine);
                        // Copied: the call keeps its command until its answer comes.
                        Call {
                            n: *n,
                            command: p.command.clone(),
                            again,
                        }
                    })
                    .collect();
                for call in seen.chain(waited) {
                    if wire::line(&call).is_none_or(|l| lines.try_send(l).is_err()) {
                        let _ = stream.shutdown(Shutdown::Both);
                        return Reach::NoHost;
                    }
                }
                st.config = *config;
                st.linking = false;
                st.told_other = None;
                // Linked to the front end that took the folder: if it goes, this one may take
                // its place at once.
                st.grace = None;
                st.role = Role::Client { lines, stream };
                let epoch = self.new_link(LinkState::Connected);
                drop(st);
                for ev in first {
                    self.emit_for(epoch, ev);
                }
                let link = self.clone();
                spawn("a1pa-host-events", move || link.read(reader, epoch));
                Reach::Linked
            }
            Some((Answer::OtherBuild { build }, _)) => {
                let mut st = self.st.lock();
                if st.told_other.as_ref() != Some(&build) {
                    st.told_other = Some(build.clone());
                    drop(st);
                    let _emit = self.emit.lock();
                    (self.sink)(FrontEvent::Link(LinkState::OtherBuild { theirs: build }));
                }
                Reach::OtherBuild
            }
            _ => Reach::NoHost,
        }
    }

    /// What the host sends, until it goes. A line that does not read (a protocol raised without
    /// its number, `BUILD`) is skipped: the link goes on.
    fn read(self: &Arc<Self>, mut reader: BufReader<TcpStream>, epoch: u64) {
        while let Ok(Some(line)) = wire::read_line(&mut reader, LINE_MAX) {
            let Ok(out) = serde_json::from_slice::<Out>(&line) else {
                tracing::warn!("host: a line that does not read was skipped");
                continue;
            };
            if let Some(ev) = self.take(out)
                && !self.emit_for(epoch, ev)
            {
                return;
            }
        }
        let mut st = self.st.lock();
        if self.epoch.load(Ordering::SeqCst) != epoch || st.quit {
            return;
        }
        st.role = Role::Off;
        self.sync_outbox(&mut st);
        if !st.linking {
            st.linking = true;
            drop(st);
            self.clone().relink_in_background();
        }
    }

    /// One thing the host sent, taken in: what to tell the front end, if anything.
    fn take(&self, out: Out) -> Option<FrontEvent> {
        let engine = |ev| Some(FrontEvent::Engine(Box::new(ev)));
        match out {
            Out::Event(ev) => {
                match &ev {
                    EngineEvent::Connectors(views) => self.st.lock().connectors = views.clone(),
                    EngineEvent::Draft { .. } => self.given_back(&ev),
                    _ => {}
                }
                engine(ev)
            }
            Out::List(list) => {
                let list: Vec<Meta> = list.into_iter().map(unlisted).collect();
                self.st.lock().list = list.clone();
                engine(EngineEvent::Conversations(list))
            }
            Out::Metas { set, gone } => {
                // Allocated: unlisted metas update the client cache and forward as a small delta.
                let set: Vec<Meta> = set.into_iter().map(unlisted).collect();
                apply_in_place(&mut self.st.lock().list, &set, &gone);
                engine(EngineEvent::Metas { set, gone })
            }
            Out::CaughtUp => Some(FrontEvent::Link(LinkState::CaughtUp {
                same_run: self.st.lock().same_run,
            })),
            Out::Config(c) => {
                self.st.lock().config = *c;
                // Forward an empty config-only delta so remote front ends refresh `default_pick`
                // even when no conversation metadata changed (e.g. effort or speed on empty screen).
                engine(EngineEvent::Metas {
                    set: Vec::new(),
                    gone: Vec::new(),
                })
            }
            Out::Reply { n, value } => {
                self.answered(n, value);
                None
            }
            Out::Failed { n } => {
                tracing::warn!("host: call {n} broke there");
                self.answered(n, Value::Null);
                None
            }
            Out::HandingOver => {
                self.st.lock().grace = Some(Instant::now() + GRACE);
                None
            }
            Out::QuitByUser => {
                self.st.lock().quit_by_user = true;
                None
            }
        }
    }

    /// Call `n` answered: it waits no more.
    fn answered(&self, n: u64, value: Value) {
        let answered = {
            let mut st = self.st.lock();
            let answered = st.waiting.remove(&n).and_then(|p| p.answered);
            if st.outboxed {
                self.sync_outbox(&mut st);
            }
            answered
        };
        if let Some(answered) = answered {
            answered(value);
        }
    }

    pub fn relink_in_background(self: Arc<Self>) {
        spawn("a1pa-link", move || self.relink());
    }

    /// Looks for a host until there is one: this process, if the folder is free (and not left
    /// for a window) and it may host, else whichever front end took it.
    pub(super) fn relink(self: Arc<Self>) {
        let mut pause = Duration::from_millis(50);
        loop {
            let grace = {
                let st = self.st.lock();
                if st.quit {
                    return;
                }
                st.grace.is_some_and(|t| Instant::now() < t)
            };
            if self.options.is_some()
                && !grace
                && let Some(seat) = seat::try_take(&self.data)
            {
                self.host(Some(seat));
                return;
            }
            if crate::moving::moved(&self.data).is_some() && !seat::held(&self.data) {
                self.new_link(LinkState::Moved);
                return;
            }
            match self.connect() {
                Reach::Linked => return,
                Reach::OtherBuild => std::thread::sleep(OTHER_AGAIN),
                Reach::NoHost => {
                    std::thread::sleep(pause);
                    pause = (pause * 2).min(RETRY_MAX);
                }
            }
        }
    }
}

/// The writer thread of a link to a host: what waits for it to go, at most `QUEUED` lines.
fn writer(stream: &TcpStream) -> Option<SyncSender<Arc<[u8]>>> {
    let mut out = stream.try_clone().ok()?;
    let _ = out.set_write_timeout(Some(WRITE_WAIT));
    let (tx, rx) = mpsc::sync_channel::<Arc<[u8]>>(QUEUED);
    spawn("a1pa-to-host", move || {
        for line in rx {
            if out.write_all(&line).is_err() {
                let _ = out.shutdown(Shutdown::Both);
                return;
            }
        }
    });
    Some(tx)
}

/// Applies an incremental delta in place to the client's cached list without cloning unchanged
/// entries; only re-sorts when an entry's `updated` timestamp changed or entries were added.
fn apply_in_place(list: &mut Vec<Meta>, set: &[Meta], gone: &[String]) {
    let mut reorder = false;
    if !gone.is_empty() {
        list.retain(|m| !gone.contains(&m.id));
    }
    for m in set {
        match list.iter_mut().find(|x| x.id == m.id) {
            Some(x) => {
                if x.updated != m.updated {
                    reorder = true;
                }
                // Cloned: cached list keeps its copy while the delta moves to the front end.
                *x = m.clone();
            }
            None => {
                // Cloned: new conversation added to the cached list.
                list.push(m.clone());
                reorder = true;
            }
        }
    }
    if reorder {
        sort_list(list);
    }
}
