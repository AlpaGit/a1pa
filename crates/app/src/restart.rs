//! Restarting on a newer version (`alpaa_engine::update`): a quit like any other (the drafts
//! written, the engine let go, its turns resumed by the next one, `docs/MEMORY.md` §7), except that
//! the front ends a1pa serves are not told the user left (a command that waits keeps waiting for
//! the next host), and that the program starts again from its place once this process let its
//! data folder go, so the new version hosts it. Reopening a1pa while the quit waits (a bench
//! window still open) cancels the restart with the quit.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use gpui::App;

/// How long after the gesture the new window may still come to the front: a restart held back
/// by the bench's windows starts later, behind what the user does by then.
const FRONT_FOR: Duration = Duration::from_secs(10);

/// The user asked to restart: the quit under way ends by starting the program again.
static ASKED: AtomicBool = AtomicBool::new(false);
/// When they asked.
static AT: Mutex<Option<Instant>> = Mutex::new(None);

/// Quits, then starts a1pa again on the version in place.
pub fn restart(cx: &mut App) {
    ASKED.store(true, Ordering::SeqCst);
    if let Ok(mut at) = AT.lock() {
        *at = Some(Instant::now());
    }
    crate::background::quit(cx);
}

/// Whether the quit under way is a restart.
pub fn asked() -> bool {
    ASKED.load(Ordering::SeqCst)
}

/// The quit waiting was cancelled (a1pa reopened): no restart at its end.
pub fn cancel() {
    ASKED.store(false, Ordering::SeqCst);
}

/// Last in `main`, once the engine let its folder go: the program again, if a restart was asked.
pub fn relaunch_if_asked() {
    let front = AT
        .lock()
        .ok()
        .and_then(|at| *at)
        .is_some_and(|at| at.elapsed() < FRONT_FOR);
    if asked()
        && let Err(e) = alpaa_engine::versions::relaunch(front)
    {
        tracing::warn!("restart: a1pa could not start again: {e}");
    }
}
