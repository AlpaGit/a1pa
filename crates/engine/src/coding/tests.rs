use std::path::PathBuf;

use alpaa_core::{Mode, Work};

use super::{state, state_with};

#[test]
fn the_turns_state_tells_folders_and_mode_only_when_working() {
    let chat = state(None, false);
    assert!(
        chat.starts_with("Now: ") && chat.ends_with("\n\n"),
        "{chat:?}"
    );
    assert_eq!(
        chat.lines().filter(|l| !l.is_empty()).count(),
        1,
        "the time only: {chat:?}"
    );
    let work = Work::new(
        vec![PathBuf::from("D:/proj"), PathBuf::from("D:/lib")],
        Mode::Supervised,
    )
    .unwrap();
    let coding = state(Some(&work), false);
    assert!(
        coding.contains("Folders: D:/proj, D:/lib (the first is the working directory)\n"),
        "{coding:?}"
    );
    assert!(coding.contains("Mode: supervised"), "{coding:?}");
    assert!(
        coding.contains(".a1pa/screenshots/"),
        "project captures are discoverable: {coding:?}"
    );
    assert!(coding.ends_with("\n\n"));
    let noted = state_with(Some(&work), &[PathBuf::from("Z:/gone")], false);
    assert!(
        noted.contains("Unavailable folders (not found and could not be created): Z:/gone\n"),
        "{noted:?}"
    );
}
