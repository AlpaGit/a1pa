use std::cell::RefCell;
use std::rc::Rc;

use super::*;

/// What a fake run does once started: shows itself, then ends with a code (None: runs on).
#[derive(Clone, Copy)]
struct Act {
    shows: bool,
    ends: Option<i32>,
}

struct Fake {
    act: Act,
    killed: bool,
}

impl Running for Fake {
    fn try_wait(&mut self) -> Option<i32> {
        if self.killed {
            return Some(1);
        }
        self.act.ends
    }

    fn wait(&mut self) -> i32 {
        self.act.ends.unwrap_or(0)
    }

    fn kill(&mut self) {
        self.killed = true;
    }
}

const NAME: &str = "a1pa.exe";
const TUI: &str = "a1pa-tui.exe";

/// An install: the new version in place (its programs and a library the old one lacks), the old
/// one in `previous`, the new one on trial. Each program's bytes say which version it is.
fn install() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    std::fs::write(d.join(NAME), b"new").unwrap();
    std::fs::write(d.join(TUI), b"new").unwrap();
    std::fs::write(d.join("ggml-new.dll"), b"new").unwrap();
    std::fs::create_dir_all(d.join(PREVIOUS)).unwrap();
    std::fs::write(d.join(PREVIOUS).join(NAME), b"old").unwrap();
    std::fs::write(d.join(PREVIOUS).join(TUI), b"old").unwrap();
    std::fs::create_dir_all(d.join(TRIAL_DIR)).unwrap();
    std::fs::write(d.join(TRIAL_DIR).join("a1pa"), b"").unwrap();
    std::fs::write(d.join(TRIAL_DIR).join("a1pa-tui"), b"").unwrap();
    dir
}

/// Launches program `name` of the install at `dir`, each version doing what `acts` says (by the
/// bytes of the program in place when it starts), after `meanwhile` (what another launch does
/// as the run on trial starts); the runs started (version, on trial) and the exit code.
fn launch_with(
    dir: &Path,
    name: &str,
    front: Front,
    acts: &[(&str, Act)],
    meanwhile: &dyn Fn(),
) -> (Vec<(String, bool)>, i32) {
    let seen = Rc::new(RefCell::new(Vec::new()));
    let log = Rc::clone(&seen);
    let mut spawn = |program: &Path, signal: Option<&Path>| -> io::Result<Box<dyn Running>> {
        let version = std::fs::read_to_string(program).unwrap();
        log.borrow_mut().push((version.clone(), signal.is_some()));
        let act = acts.iter().find(|(v, _)| *v == version).unwrap().1;
        if let Some(signal) = signal {
            meanwhile();
            if act.shows {
                std::fs::write(signal, b"").unwrap();
            }
        }
        Ok(Box::new(Fake { act, killed: false }))
    };
    let code = run(
        dir,
        OsStr::new(name),
        &front,
        &mut spawn,
        Duration::ZERO,
        Duration::ZERO,
        &Say::new(&|| {}),
    );
    let seen = seen.borrow().clone();
    (seen, code)
}

fn launch(dir: &Path, front: Front, acts: &[(&str, Act)]) -> (Vec<(String, bool)>, i32) {
    launch_with(dir, NAME, front, acts, &|| {})
}

fn decided(dir: &Path, name: &str) -> Decision {
    decide(dir, OsStr::new(name), &Say::new(&|| {}))
}

fn read(path: PathBuf) -> String {
    std::fs::read_to_string(path).unwrap()
}

/// The folders a failed version went to.
fn failed(dir: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| {
            p.file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("failed")
        })
        .collect()
}

const SHOWS: Act = Act {
    shows: true,
    ends: None,
};
const CRASH: Act = Act {
    shows: false,
    ends: Some(101),
};

#[test]
fn a_version_that_fails_at_start_gives_the_hand_back_to_the_one_before() {
    // It crashes before its first image: set aside, the one before is put back at the same path
    // and started, off trial.
    let dir = install();
    let d = dir.path();
    let (seen, code) = launch(d, Front::Window, &[("new", CRASH), ("old", SHOWS)]);
    assert_eq!(seen, [("new".into(), true), ("old".into(), false)]);
    assert_eq!(code, 0);
    assert_eq!(read(d.join(NAME)), "old");
    assert_eq!(read(d.join(TUI)), "old");
    // The library only the failed version had goes with it; no mark, no `previous` is left,
    // and the plan is done.
    assert!(!d.join("ggml-new.dll").exists());
    assert!(!d.join(TRIAL_DIR).exists() && !d.join(PREVIOUS).exists());
    assert!(!rollback::pending(d));
    let failed = failed(d);
    assert_eq!(failed.len(), 1);
    assert_eq!(read(failed[0].join(NAME)), "new");
    assert_eq!(read(failed[0].join("ggml-new.dll")), "new");
    // The next launch runs the version put back as itself.
    assert_eq!(decided(d, NAME), Decision::Run);

    // Silent a minute: stopped, set aside the same way. The terminal waits for the one put back
    // and leaves with its code.
    let dir = install();
    let stuck = Act {
        shows: false,
        ends: None,
    };
    let old_ends = Act {
        shows: false,
        ends: Some(3),
    };
    let (seen, code) = launch(
        dir.path(),
        Front::Terminal,
        &[("new", stuck), ("old", old_ends)],
    );
    assert_eq!(seen, [("new".into(), true), ("old".into(), false)]);
    assert_eq!(code, 3);
    assert_eq!(read(dir.path().join(NAME)), "old");
}

#[test]
fn a_version_that_shows_itself_passes_and_one_that_leaves_on_purpose_stays_on_trial() {
    // A second launch hands over before any image (0), or a terminal has no terminal to draw on
    // (`LEFT`, said as 1): not failures, still on trial.
    let dir = install();
    let d = dir.path();
    for (ends, code) in [(0, 0), (LEFT, 1)] {
        let left = Act {
            shows: false,
            ends: Some(ends),
        };
        assert_eq!(
            launch(d, Front::Window, &[("new", left)]),
            (vec![("new".into(), true)], code)
        );
        assert_eq!(decided(d, NAME), Decision::Watch);
    }
    // It shows itself: its trial passed, the version stays, the one before is kept beside, and
    // the terminal's mark is its own (that program has not shown itself yet).
    let (seen, code) = launch(d, Front::Window, &[("new", SHOWS)]);
    assert_eq!((seen, code), (vec![("new".into(), true)], 0));
    assert_eq!(decided(d, NAME), Decision::Run);
    assert_eq!(read(d.join(NAME)), "new");
    assert_eq!(read(d.join(PREVIOUS).join(NAME)), "old");
    assert_eq!(
        decided(d, TUI),
        Decision::Watch,
        "the terminal is still on trial"
    );
    // The terminal is waited for once it showed itself, its code passed on.
    let ends = Act {
        shows: true,
        ends: Some(7),
    };
    let (_, code) = launch_with(d, TUI, Front::Terminal, &[("new", ends)], &|| {});
    assert_eq!(code, 7);
    assert!(!d.join(TRIAL_DIR).exists());
}

#[test]
fn another_launch_at_once_is_never_taken_for_a_trial_passed_and_never_rolls_back_twice() {
    // The terminal fails and puts the version before back while the window starts on trial;
    // the window's run fails too: nothing more moves, the version put back starts.
    let dir = install();
    let d = dir.path();
    let sibling = || {
        assert!(matches!(
            rollback::roll_back(d, OsStr::new(TUI)),
            Ok(rollback::Rollback::Done(_))
        ));
    };
    let (seen, code) = launch_with(
        d,
        NAME,
        Front::Window,
        &[("new", CRASH), ("old", SHOWS)],
        &sibling,
    );
    assert_eq!(
        (seen, code),
        (vec![("new".into(), true), ("old".into(), false)], 0)
    );
    assert_eq!(read(d.join(NAME)), "old");
    assert_eq!(failed(d).len(), 1, "one rollback");

    // The same program, launched twice: the first shows itself while the second's run fails.
    // The version works: nothing is put back, and that run's code is passed on.
    let dir = install();
    let d = dir.path();
    let passed = || std::fs::remove_file(d.join(TRIAL_DIR).join("a1pa")).unwrap();
    let (seen, code) = launch_with(d, NAME, Front::Window, &[("new", CRASH)], &passed);
    assert_eq!((seen, code), (vec![("new".into(), true)], 101));
    assert_eq!(read(d.join(NAME)), "new");
    assert!(failed(d).is_empty() && !rollback::pending(d));
    // Its mark gone while it runs: left to run, unwatched, and nothing moves.
    let dir = install();
    let d = dir.path();
    let runs_on = Act {
        shows: false,
        ends: None,
    };
    let passed = || std::fs::remove_file(d.join(TRIAL_DIR).join("a1pa")).unwrap();
    let (_, code) = launch_with(d, NAME, Front::Window, &[("new", runs_on)], &passed);
    assert_eq!(code, 0);
    assert_eq!(read(d.join(NAME)), "new");
}

#[test]
fn a_rollback_cut_short_is_finished_by_the_next_launch() {
    // The machine went down midway: the plan is written, the failed version's own library went,
    // the terminal is back, the window not yet. And a step that cannot be done (in the way, and
    // its place aside taken) leaves the plan for the launch after.
    let dir = install();
    let d = dir.path();
    let gone = d.join("failed-1-1");
    std::fs::create_dir_all(gone.join("a1pa.exe.in-use").join("taken")).unwrap();
    std::fs::write(
        d.join("rolling"),
        "failed-1-1\nout ggml-new.dll\nback a1pa-tui.exe\nback a1pa.exe\nend\n",
    )
    .unwrap();
    std::fs::rename(d.join("ggml-new.dll"), gone.join("ggml-new.dll")).unwrap();
    std::fs::rename(d.join(TUI), gone.join(TUI)).unwrap();
    std::fs::rename(d.join(PREVIOUS).join(TUI), d.join(TUI)).unwrap();
    std::fs::remove_file(d.join(NAME)).unwrap();
    std::fs::create_dir_all(d.join(NAME).join("in-the-way")).unwrap();
    assert_eq!(decided(d, NAME), Decision::Watch);
    assert!(rollback::pending(d), "kept for the next launch");
    // Out of the way: the next launch finishes the plan, and runs the version put back.
    std::fs::remove_dir_all(d.join(NAME)).unwrap();
    std::fs::write(d.join(NAME), b"new").unwrap();
    std::fs::remove_dir_all(gone.join("a1pa.exe.in-use")).unwrap();
    assert_eq!(decided(d, NAME), Decision::Run);
    assert!(!rollback::pending(d));
    assert_eq!(read(d.join(NAME)), "old");
    assert_eq!(read(d.join(TUI)), "old");
    assert_eq!(read(gone.join(NAME)), "new");
    assert!(!d.join("ggml-new.dll").exists() && !d.join(PREVIOUS).exists());
}
