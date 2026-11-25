//! Waits for a time of the wall clock (a usage limit's reset, a retry after an outage). A
//! monotonic clock does not count a machine's sleep on macOS and Linux: a laptop shut across the
//! time waited for would go on hours late. The wall clock is looked at every `TICK`, so the wait
//! ends at most that long after the machine wakes. A wall clock set back (a correction, a manual
//! change) never stretches it either: it also ends once its length has gone by on the monotonic
//! clock, whichever comes first.

use std::time::Duration;

use super::now_ms;

/// How often a wait looks at the wall clock.
const TICK: Duration = Duration::from_secs(10);

/// Waits until `at` (ms since the epoch) on the limits' clock (`limits::now_ms`): a limit's
/// reset, a turn asked again after an outage.
pub(crate) async fn sleep_until(at: i64) {
    sleep_until_with(at, now_ms, TICK).await;
}

/// Waits until `at` (ms since the epoch) on the system's clock (`conversations::now_ms`), which
/// the wake-ups, reminders and scheduled tasks read their times on: in a test on a paused clock,
/// the wait still ends once its length went by on that clock.
pub(crate) async fn sleep_until_system(at: i64) {
    sleep_until_with(at, crate::conversations::now_ms, TICK).await;
}

async fn sleep_until_with(at: i64, now: impl Fn() -> i64, tick: Duration) {
    let span = |left: i64| Duration::from_millis(u64::try_from(left).unwrap_or(0));
    let deadline = tokio::time::Instant::now() + span(at - now());
    loop {
        let left = at - now();
        let mono = deadline.saturating_duration_since(tokio::time::Instant::now());
        if left <= 0 || mono.is_zero() {
            return;
        }
        tokio::time::sleep(span(left).min(mono).min(tick)).await;
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicI64, Ordering};

    use super::*;

    /// A clock the test moves.
    fn clock() -> (Arc<AtomicI64>, impl Fn() -> i64) {
        let at = Arc::new(AtomicI64::new(0));
        let read = {
            let at = at.clone();
            move || at.load(Ordering::SeqCst)
        };
        (at, read)
    }

    // On the paused clock, as the other two: each wait lasts what its logic says, whatever the
    // load of the machine (a bound on the real clock only measured that load).
    #[tokio::test(start_paused = true)]
    async fn a_wait_ends_on_the_wall_clock_after_a_sleep() {
        // An hour to wait; a moment in, the machine sleeps two hours. Its monotonic clock
        // (macOS, Linux) never counted them: a wait on it would go on for most of an hour.
        let (at, read) = clock();
        let start = tokio::time::Instant::now();
        let jump = tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(30)).await;
            at.store(2 * 3_600_000, Ordering::SeqCst);
        });
        tokio::time::timeout(
            Duration::from_secs(5),
            sleep_until_with(3_600_000, read, Duration::from_millis(10)),
        )
        .await
        .expect("still waiting after the wall clock passed its time");
        assert!(start.elapsed() < Duration::from_secs(1));
        jump.await.unwrap();
    }

    #[tokio::test(start_paused = true)]
    async fn a_clock_set_back_never_stretches_a_wait() {
        // 150 ms to wait; at once, the clock goes back an hour.
        let (at, read) = clock();
        at.store(3_600_000, Ordering::SeqCst);
        let start = tokio::time::Instant::now();
        let target = 3_600_000 + 150;
        let back = tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(10)).await;
            at.store(0, Ordering::SeqCst);
        });
        tokio::time::timeout(
            Duration::from_secs(5),
            sleep_until_with(target, read, Duration::from_millis(10)),
        )
        .await
        .expect("the clock set back stretched the wait");
        assert!(start.elapsed() >= Duration::from_millis(140));
        back.await.unwrap();
    }

    #[tokio::test(start_paused = true)]
    async fn a_short_wait_takes_its_own_time() {
        let start = tokio::time::Instant::now();
        let at = now_ms() + 120;
        sleep_until(at).await;
        assert!(now_ms() >= at);
        assert!(start.elapsed() < Duration::from_secs(2));
    }
}
