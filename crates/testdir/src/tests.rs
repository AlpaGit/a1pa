use std::time::SystemTime;

use super::*;

/// A test's folder is named for its process; a sweep takes only what processes that ended left:
/// one whose file is gone (an end under Windows) and one whose file is free and old (under Unix).
/// A running process's (its file held), one whose free file was made a moment ago, this
/// process's own, and every other name stay: a1pa's own folders, an older test's, another
/// program's, a name cut short.
#[test]
fn a_sweep_takes_only_what_ended_processes_left() {
    let temp = tempdir().unwrap();
    let ours = format!("{HEAD}{}-", std::process::id());
    let name = temp.path().file_name().and_then(|n| n.to_str()).unwrap();
    assert!(name.starts_with(&ours), "{name}");

    let at = temp.path();
    let dir = |name: &str| {
        let path = at.join(name);
        std::fs::create_dir(&path).unwrap();
        std::fs::write(path.join("data"), "x").unwrap();
        path
    };
    let old = SystemTime::now() - FRESH * 2;
    let ended = [dir("a1pa-test-11-aaaaaa-x"), dir("a1pa-test-12-bbbbbb-y")];
    let free = at.join("a1pa-test-12-bbbbbb.lock");
    File::create(&free).unwrap().set_modified(old).unwrap();
    let held = hold(&at.join("a1pa-test-13-cccccc.lock")).unwrap();
    held.set_modified(old).unwrap();
    std::fs::write(at.join("a1pa-test-14-dddddd.lock"), "").unwrap();
    let kept = [
        dir("a1pa-test-13-cccccc-z"),
        dir("a1pa-test-14-dddddd-w"),
        dir("a1pa-test-15-eeeeee-v"),
        dir("a1pa-test-claude-16-0"),
        dir("a1pa-claude-chat"),
        dir(".tmpAbCdEf"),
        dir("a1pa-test-17-ffffff"),
        dir("a1pa-test-18-gggg-u"),
    ];

    assert_eq!(sweep(at, "15-eeeeee"), 3);
    for path in ended.iter().chain([&free]) {
        assert!(!path.exists(), "{}", path.display());
    }
    for path in &kept {
        assert!(path.join("data").exists(), "{}", path.display());
    }
    drop(held);
}
