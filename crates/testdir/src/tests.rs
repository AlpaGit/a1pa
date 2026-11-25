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

/// A link to a folder, as a1pa makes one to share a CLI's folder: a junction under Windows (no
/// rights needed), a symbolic link elsewhere.
fn link(target: &Path, at: &Path) {
    #[cfg(windows)]
    {
        let made = std::process::Command::new("cmd.exe")
            .args(["/C", "mklink", "/J"])
            .arg(at)
            .arg(target)
            .output()
            .unwrap();
        assert!(made.status.success(), "{made:?}");
    }
    #[cfg(unix)]
    std::os::unix::fs::symlink(target, at).unwrap();
}

/// A test's folder goes with what it holds, never with what a link in it points to: removed
/// when the test drops it, or by a later sweep, the folder its link reaches stays whole (a
/// link into the user's own CLI folder would otherwise empty it).
#[test]
fn a_tests_folder_goes_without_what_its_links_point_to() {
    let kept = tempdir().unwrap();
    std::fs::write(kept.path().join("precious"), "x").unwrap();

    let dropped = tempdir().unwrap();
    link(kept.path(), &dropped.path().join("projects"));
    let at = dropped.path().to_path_buf();
    drop(dropped);
    assert!(!at.exists());
    assert!(kept.path().join("precious").is_file());

    let swept = named("swept-with-a-link").unwrap();
    std::fs::create_dir_all(&swept).unwrap();
    link(kept.path(), &swept.join("projects"));
    assert!(remove(&swept));
    assert!(!swept.exists());
    assert!(kept.path().join("precious").is_file());
}
