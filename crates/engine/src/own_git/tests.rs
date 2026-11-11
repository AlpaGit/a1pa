use std::path::Path;

use super::steps::{
    MARK, UNPACKED, empty_trash, home, is_current, needed, same, settle, staging, trash,
};
use super::*;
use crate::config::AgentShell;

fn copy(at: &Path, release: &str) {
    std::fs::create_dir_all(at.join("bin")).unwrap();
    std::fs::write(at.join("bin").join("bash.exe"), b"").unwrap();
    std::fs::write(at.join(MARK), release).unwrap();
}

#[test]
fn a_fetched_package_counts_only_with_its_published_fingerprint() {
    use sha2::{Digest, Sha256};
    let digest = Sha256::digest(b"abc");
    let hex = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
    assert!(same(&digest, hex));
    assert!(!same(&digest, &hex.replace('a', "b")));
    assert!(!same(&digest, &hex[..62]));
}

#[test]
fn a_copy_is_made_only_where_the_user_has_no_git_bash() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path();
    assert!(needed(data, AgentShell::Bash, false));
    assert!(!needed(data, AgentShell::PowerShell, false));
    assert!(!needed(data, AgentShell::Bash, true));
    copy(&home(data), VERSION);
    assert!(!needed(data, AgentShell::Bash, false));
    copy(&home(data), "2.40.0.windows.1");
    // A copy of an older release follows the pin, whatever the shell: the git panel may run it.
    assert!(needed(data, AgentShell::PowerShell, false));
}

#[test]
fn a_staged_copy_goes_in_place_at_the_start_and_an_unfinished_one_goes() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path();
    copy(&home(data), "2.40.0.windows.1");
    copy(&staging(data).join(UNPACKED), VERSION);
    assert!(settle(data, false));
    assert!(is_current(&home(data)));
    assert!(!staging(data).exists());
    empty_trash(data);
    assert!(!trash(data).exists());

    // Unpacked halfway (no mark yet): it goes, the checked package beside it stays.
    std::fs::create_dir_all(staging(data).join(UNPACKED).join("bin")).unwrap();
    std::fs::write(staging(data).join("PortableGit.7z.exe"), b"checked").unwrap();
    settle(data, false);
    assert!(!staging(data).join(UNPACKED).exists());
    assert!(staging(data).join("PortableGit.7z.exe").exists());
    assert!(is_current(&home(data)));
}

#[test]
fn the_copy_goes_once_the_user_has_git_for_windows() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path();
    copy(&home(data), VERSION);
    copy(&staging(data).join(UNPACKED), VERSION);
    assert!(settle(data, true));
    assert!(!home(data).exists());
    assert!(!staging(data).exists());
    empty_trash(data);
    assert!(!trash(data).exists());
}
