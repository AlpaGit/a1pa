//! Save before asking GPUI to terminate. Its final quit hook has only a 100 ms grace period,
//! so normal close actions prepare on a worker while the UI event loop is still running.

use alpaa_engine::Engine;
use gpui::{App, AppContext, Global};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

struct Preparation(Arc<Engine>);
impl Global for Preparation {}

static STARTED: AtomicBool = AtomicBool::new(false);
static READY: AtomicBool = AtomicBool::new(false);
static REQUESTING: AtomicBool = AtomicBool::new(false);
static WORKER: Mutex<Option<JoinHandle<()>>> = Mutex::new(None);

pub fn install(engine: &Arc<Engine>, cx: &mut App) {
    // The quit coordinator shares the one engine across UI and shutdown threads.
    cx.set_global(Preparation(Arc::clone(engine)));
}

pub fn ready() -> bool {
    READY.load(Ordering::Acquire)
}

fn start(cx: &mut App) -> Option<tokio::sync::oneshot::Receiver<()>> {
    let preparation = cx.try_global::<Preparation>()?;
    if STARTED.swap(true, Ordering::AcqRel) {
        return None;
    }
    // Owned by the shutdown worker after GPUI releases its windows and globals.
    let engine = Arc::clone(&preparation.0);
    crate::composer::flush_drafts(&engine, cx);
    // A restart is no departure: the front ends served wait for the next host.
    let by_user = crate::background::quit_by_user() && !crate::restart::asked();
    let (send, receive) = tokio::sync::oneshot::channel();
    let worker = std::thread::spawn(move || {
        crate::instance::close(by_user);
        engine.shutdown();
        READY.store(true, Ordering::Release);
        let _ = send.send(());
    });
    // INVARIANT: the lock only takes/stores a JoinHandle; no panicking operation runs under it.
    *WORKER.lock().expect("quit worker lock") = Some(worker);
    Some(receive)
}

/// Called before cx.quit, with live windows: no synchronous worker wait on the UI thread.
pub fn request(cx: &mut App) {
    if ready() || cx.try_global::<Preparation>().is_none() {
        cx.quit();
        return;
    }
    if STARTED.load(Ordering::Acquire) || REQUESTING.swap(true, Ordering::AcqRel) {
        return;
    }
    cx.spawn(async move |cx| {
        loop {
            // Only a confirmed empty private desktop permits a normal shutdown. A failed enumeration
            // keeps the engine and its guard alive, without blocking the UI or opening a bench.
            let occupied = cx
                .background_spawn(async { alpaa_engine::bench::has_windows() })
                .await;
            // The work goes to another app now, by the user's word: no window keeps it here, nor
            // a1pa reopened meanwhile, whose data folder that app waits for.
            let at_once = cx
                .update(|cx| {
                    cx.try_global::<Preparation>()
                        .is_some_and(|p| p.0.leaves_at_once())
                })
                .unwrap_or(false);
            if !at_once && cx.update(|_| crate::background::quit_pending()).ok() != Some(true) {
                REQUESTING.store(false, Ordering::Release);
                return;
            }
            if at_once || matches!(occupied, Ok(false)) {
                REQUESTING.store(false, Ordering::Release);
                let receive = cx.update(start).ok().flatten();
                if let Some(receive) = receive {
                    if receive.await.is_err() {
                        tracing::error!("the shutdown worker stopped before completion");
                    }
                    let _ = cx.update(|cx| cx.quit());
                }
                return;
            }
            if cx.update(crate::background::held_by_bench).ok() != Some(true) {
                // Reopening a1pa cancels the pending quit; closing the bench later must not
                // terminate a conversation the user has deliberately brought back.
                REQUESTING.store(false, Ordering::Release);
                return;
            }
            cx.background_executor()
                .timer(std::time::Duration::from_secs(1))
                .await;
        }
    })
    .detach();
}

/// A platform termination bypassing our actions cannot be canceled by GPUI's final hook.
/// Start cleanup without blocking that hook; run's caller joins it after the event loop ends.
pub fn last_chance(cx: &mut App) {
    drop(start(cx));
}

/// Outside GPUI's event loop, including Windows' direct system termination path. The normal
/// pre-quit path has already finished, so joining here returns immediately.
pub fn finish_after_loop() {
    // INVARIANT: as in start(), the lock guards no operation that can panic.
    let worker = WORKER.lock().expect("quit worker lock").take();
    if let Some(worker) = worker
        && worker.join().is_err()
    {
        tracing::error!("the shutdown worker panicked");
    }
}
