//! One engine per data folder (docs/MEMORY.md §2.4, `alpaa_engine::host`): the window hosts it.
//! A second launch on the same folder hands over to the first, which comes to the front, then
//! quits; a window that starts while a terminal hosts takes the folder over from it; terminals
//! started while the window runs are its clients. There is never a "conversation locked" error,
//! and never two engines on one folder.

use std::path::Path;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use alpaa_engine::Engine;
use alpaa_engine::host::{self, Knocked, Knocking, Seat, Serving, Who, WindowClaim};

/// How long a window waits for the running a1pa to answer before it shows itself anyway: one
/// that runs answers in a few milliseconds.
const PATIENCE: Duration = Duration::from_millis(250);

/// The window serving the other front ends, for the life of the process.
static SERVING: OnceLock<Serving> = OnceLock::new();

/// This process's place among the front ends on its data folder.
pub enum Claim {
    /// It hosts: it starts the engine, then `serve`s the others once its window is open.
    First(First),
    /// A window runs on this folder and was asked to come to the front: quit.
    HandedOver,
    /// The lock could not even be taken (a folder that can't be written): run all the same.
    Alone,
    /// Another app has a1pa's work: it is shown instead, and this run quits.
    Moved,
    /// The running a1pa does not answer yet: the window shows a calm state at once, and the
    /// knocking goes on (`Knocking::wait`) until it hosts or the other comes forward.
    Busy(Knocking),
}

/// The folder held. `quiet`: a scripted run's, which never brings anything to the front.
pub struct First {
    seat: Seat,
    quiet: bool,
}

pub fn claim(data: &Path) -> Claim {
    match host::claim_window(data, PATIENCE) {
        WindowClaim::Decided(host::Claim::Host(seat)) => Claim::First(First::of(seat)),
        WindowClaim::Decided(host::Claim::Shown | host::Claim::Client) => Claim::HandedOver,
        WindowClaim::Decided(host::Claim::Alone) => Claim::Alone,
        WindowClaim::Decided(host::Claim::Moved) => Claim::Moved,
        WindowClaim::Busy(knocking) => Claim::Busy(knocking),
    }
}

/// A scripted run's claim: the folder if it is free (terminals started on it are its clients,
/// so captures can show them), else None: it knocks at no one's door, and never runs a second
/// engine beside the one holding it.
pub fn claim_quietly(data: &Path) -> Option<First> {
    host::try_take(data).map(|seat| First { seat, quiet: true })
}

impl First {
    /// The folder, held after a wait (`Claim::Busy`).
    pub fn of(seat: Seat) -> First {
        First { seat, quiet: false }
    }

    /// Serves the terminals with `engine`; `show` runs each time a second launch asks this
    /// window to come to the front.
    pub fn serve(self, engine: Arc<Engine>, show: impl Fn() + Send + Sync + 'static) {
        let quiet = self.quiet;
        let serving = self.seat.serve(engine, Who::Window, move |k| {
            if k == Knocked::Show && !quiet {
                show();
            }
        });
        if SERVING.set(serving).is_err() {
            tracing::warn!("single instance: this window already serves");
        }
    }
}

/// The window quits: no terminal's command runs here from now on (each one is asked again of
/// the terminal that takes the folder once this process lets it go). `by_user`: the user quit
/// a1pa on purpose, which its clients are told (a command that waits stops there).
pub fn close(by_user: bool) {
    if let Some(serving) = SERVING.get() {
        serving.close(by_user);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::{Duration, Instant};

    use alpaa_engine::config::Paths;
    use alpaa_engine::{Options, demo};

    #[test]
    fn a_second_launch_on_a_folder_hands_over_and_another_folder_runs_apart() {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::in_dir(&dir.path().join("a"));
        let Claim::First(first) = claim(&paths.data) else {
            panic!("the first launch must run");
        };
        // Never the machine's home: nothing of the user's is scanned or imported.
        alpaa_engine::import::tests_home(&paths.data, None);
        // A test's engine: its index closes at once when it shuts down (below), before the
        // test's folder goes; it skips the flush to the disk itself.
        alpaa_engine::tests_without_disk_flush();
        let options = Options {
            paths: paths.clone(),
            factory: demo::factory(Duration::from_millis(1), None),
            pricer: Arc::new(|_: &alpaa_core::Pick, _: &alpaa_core::Usage| 0),
        };
        let (engine, _events) = Engine::start(options).unwrap();
        let engine = Arc::new(engine);
        let shown = Arc::new(AtomicUsize::new(0));
        let s = shown.clone();
        first.serve(Arc::clone(&engine), move || {
            s.fetch_add(1, Ordering::SeqCst);
        });
        let handed_over = match claim(&paths.data) {
            Claim::HandedOver => true,
            // A host slower than the window's patience (a loaded machine): the window shows its
            // calm state and knocks on, as here, for the 5 s a host's answer is given.
            Claim::Busy(knocking) => {
                let (tx, rx) = std::sync::mpsc::channel();
                std::thread::spawn(move || tx.send(knocking.wait()));
                matches!(
                    rx.recv_timeout(Duration::from_secs(5)),
                    Ok(host::Claim::Shown)
                )
            }
            Claim::First(_) | Claim::Alone | Claim::Moved => false,
        };
        assert!(handed_over, "a second launch hands over");
        let start = Instant::now();
        while shown.load(Ordering::SeqCst) == 0 {
            assert!(
                start.elapsed() < Duration::from_secs(5),
                "never asked to show"
            );
            std::thread::sleep(Duration::from_millis(10));
        }
        // Another data folder (a throwaway A1PA_DATA): an instance of its own.
        let b = Paths::in_dir(&dir.path().join("b"));
        assert!(matches!(claim(&b.data), Claim::First(_)));
        // The process keeps serving it (`SERVING`); its files let go before the folder goes.
        engine.shutdown();
    }
}
