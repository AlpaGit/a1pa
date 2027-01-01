use std::sync::Arc;
use std::time::{Duration, Instant};

use super::*;
use crate::Options;
use crate::config::Paths;
use crate::host::{Claim, Who, WindowClaim, claim, claim_window, held, try_take};

/// The app that held a1pa died: nothing asks again, and a1pa goes on by itself.
#[test]
fn a_hold_not_asked_again_ends_by_itself() {
    let dir = tempfile::tempdir().unwrap();
    let paths = Paths::in_dir(dir.path());
    crate::import::tests_home(&paths.data, None);
    let (engine, _events) = Engine::start(Options {
        paths,
        factory: Arc::new(|_, _| None),
        pricer: Arc::new(|_, _| 0),
    })
    .unwrap();
    assert_eq!(engine.hold().turns, []);
    assert!(engine.inner.holds());
    let start = Instant::now();
    while engine.inner.holds() {
        assert!(start.elapsed() < Duration::from_secs(20), "held for ever");
        std::thread::sleep(Duration::from_millis(5));
    }
    engine.shutdown();
}

/// Under the mark, no front end takes the folder, however it asks; the mark gone, one does.
#[test]
fn no_front_end_hosts_a_folder_whose_work_moved() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path();
    let open = vec!["paseo".to_string(), "--show".to_string()];
    mark(data, open.clone(), Vec::new()).unwrap();
    assert_eq!(moved(data).unwrap().open, open);
    assert!(matches!(claim(data, Who::Window), Claim::Moved));
    assert!(matches!(claim(data, Who::Terminal), Claim::Moved));
    assert!(matches!(
        claim_window(data, Duration::ZERO),
        WindowClaim::Decided(Claim::Moved)
    ));
    assert!(try_take(data).is_none());
    assert!(!held(data), "the folder itself is free");
    // One that does not read stands all the same.
    std::fs::write(data.join(MOVED), b"{").unwrap();
    assert!(matches!(claim(data, Who::Terminal), Claim::Moved));

    come_back(data, Back::default()).unwrap();
    assert_eq!(moved(data), None);
    assert!(matches!(claim(data, Who::Terminal), Claim::Host(_)));
}

/// One holder at a time, whatever its app, until it lets go or dies.
#[test]
fn the_work_has_one_holder() {
    let dir = tempfile::tempdir().unwrap();
    let held = lock_work(dir.path()).unwrap();
    assert!(lock_work(dir.path()).is_none());
    drop(held);
    assert!(lock_work(dir.path()).is_some());
}

/// The program asked says it went well, and yet the mark stands: a1pa does not take the work.
#[test]
fn the_work_is_back_once_its_mark_is_gone() {
    let dir = tempfile::tempdir().unwrap();
    let ends_well: Vec<String> = match cfg!(windows) {
        true => ["cmd", "/c", "exit", "0"].map(String::from).into(),
        false => vec!["true".into()],
    };
    mark(dir.path(), Vec::new(), ends_well).unwrap();
    assert!(!ask_back(dir.path()));
    // Nothing to ask with.
    mark(dir.path(), Vec::new(), Vec::new()).unwrap();
    assert!(!ask_back(dir.path()));
}
