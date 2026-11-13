//! A snoozed conversation wakes at its time on its own (`sections`): one wake-up armed for the
//! soonest snooze to end, on the wall clock (`limits::wall`, as a usage limit waits), so a
//! machine asleep across the time wakes it within seconds of resuming. Woken, the snooze leaves
//! its meta (nothing written at rest) and every interface is told, its list made again.

use parking_lot::Mutex;
use tokio_util::sync::CancellationToken;

use crate::Inner;
use crate::conversations::{Conversations, Meta, now_ms};

/// The wake-up armed: the time it is for, and what cancels it.
#[derive(Default)]
pub(crate) struct Alarm(Mutex<Option<(i64, CancellationToken)>>);

/// When the soonest snooze in `list` ends.
pub(crate) fn soonest(list: &[Meta]) -> Option<i64> {
    list.iter()
        .filter(|m| m.trashed.is_none())
        .filter_map(|m| m.snoozed)
        .min()
}

impl Inner {
    /// Arms the wake-up of the soonest snooze to end in `list`.
    fn arm_snoozes(&self, list: &[Meta]) {
        self.arm_soonest(soonest(list));
    }

    /// Arms the wake-up for `soonest` (a time already past wakes at once: a snooze that ended
    /// while no engine ran), unless it is armed for that time already.
    pub(crate) fn arm_soonest(&self, soonest: Option<i64>) {
        let mut armed = self.snooze.0.lock();
        if armed.as_ref().map(|(at, _)| *at) == soonest {
            return;
        }
        if let Some((_, old)) = armed.take() {
            old.cancel();
        }
        let Some(at) = soonest else {
            return;
        };
        // A weak handle: an engine shut down meanwhile is not kept alive by a wake-up days away.
        let Some(me) = self.me.get().cloned() else {
            return;
        };
        let token = CancellationToken::new();
        // Cloned: the armed wake-up and its task each hold the token.
        *armed = Some((at, token.clone()));
        self.rt.spawn(async move {
            tokio::select! {
                _ = crate::limits::sleep_until_system(at) => {}
                _ = token.cancelled() => return,
            }
            if let Some(inner) = me.upgrade() {
                inner.wake_snoozed();
            }
        });
    }

    /// Conversation `id` waits for the user (an approval, a failure): its snooze ends now, for
    /// every interface, rather than only while it waits. Done on the runtime: the caller may
    /// hold the list's lock.
    pub(crate) fn wake_early(&self, id: &str) {
        let Some(me) = self.me.get().cloned() else {
            return;
        };
        // Owned by the task, which runs after this call.
        let id = id.to_string();
        self.rt.spawn(async move {
            let Some(inner) = me.upgrade() else { return };
            let snoozed = inner
                .convs
                .lock()
                .get(&id)
                .is_some_and(|m| m.snoozed.is_some());
            if snoozed {
                inner.convs.lock().update(&id, |m| m.snoozed = None);
                inner.emit_conversations();
            }
        });
    }

    /// The snoozes ended by now leave their metas; the list is told, which arms the next one.
    fn wake_snoozed(&self) {
        *self.snooze.0.lock() = None;
        let woke = wake(&mut self.convs.lock(), now_ms());
        if woke {
            self.emit_conversations();
        } else {
            // Gone meanwhile (put in the trash): the next one, with nothing to tell.
            let list = self.convs.lock().list();
            self.arm_snoozes(&list);
        }
    }
}

/// Wakes every conversation snoozed until `now` or before; whether any was.
fn wake(convs: &mut Conversations, now: i64) -> bool {
    // The ids, apart: the metas are changed one by one below (a few at a time, at most).
    let due: Vec<String> = convs
        .list()
        .into_iter()
        .filter(|m| m.snoozed.is_some_and(|until| until <= now))
        .map(|m| m.id)
        .collect();
    for id in &due {
        convs.update(id, |m| m.snoozed = None);
    }
    !due.is_empty()
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::time::Duration;

    use crate::config::Paths;
    use crate::conversations::now_ms;
    use crate::{Engine, EngineEvent, Options};

    /// A snooze whose time has come wakes on its own: it leaves the meta and the list is told;
    /// one still to come stays, until its conversation waits for the user.
    #[test]
    fn a_snooze_wakes_on_its_own_at_its_time() {
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .unwrap();
        let dir = tempfile::tempdir().unwrap();
        let (e, mut rx) = Engine::start_on(
            rt.handle().clone(),
            Options {
                paths: Paths::in_dir(dir.path()),
                factory: Arc::new(|_, _| None),
                pricer: Arc::new(|_, _| 0),
                features: Default::default(),
            },
        );
        let (due, later) = (e.create().id, e.create().id);
        let far = now_ms() + 86_400_000;
        e.set_snoozed(&later, Some(far));
        let past = now_ms() - 1;
        e.set_snoozed(&due, Some(past));
        // The list as it is told: first with the snooze set, then woken.
        let woken = rt.block_on(async {
            tokio::time::timeout(Duration::from_secs(20), async {
                let mut set = false;
                loop {
                    let Some(ev) = rx.recv().await else {
                        panic!("the engine stopped");
                    };
                    let EngineEvent::Conversations(list) = ev else {
                        continue;
                    };
                    let snoozed = list.iter().find(|m| m.id == due).and_then(|m| m.snoozed);
                    match snoozed {
                        Some(at) if at == past => set = true,
                        None if set => return list,
                        _ => {}
                    }
                }
            })
            .await
            .expect("the snooze never woke")
        });
        let later = woken.iter().find(|m| m.id == later).unwrap();
        assert_eq!(later.snoozed, Some(far), "the one still to come stays");
        // One that comes to wait for the user (an approval) is back from its snooze for good.
        e.inner.emit(EngineEvent::Approval {
            id: later.id.clone(),
            approval: alpaa_core::Approval {
                id: "p1".into(),
                need: alpaa_core::Need::Command,
                tool: "Bash".into(),
                what: "ls".into(),
                why: None,
                input: serde_json::Value::Null,
                covers: Default::default(),
            },
        });
        rt.block_on(async {
            tokio::time::timeout(Duration::from_secs(20), async {
                loop {
                    match rx.recv().await {
                        Some(EngineEvent::Conversations(list))
                            if list.iter().any(|m| m.id == later.id && m.snoozed.is_none()) =>
                        {
                            return;
                        }
                        Some(_) => {}
                        None => panic!("the engine stopped"),
                    }
                }
            })
            .await
            .expect("the approval did not end the snooze")
        });
        e.shutdown();
    }
}
