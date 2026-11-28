//! Antigravity's databases read straight: tool steps on demand, steps still being made,
//! a database written while it is read, a WAL left alone, metadata that fails, the
//! encrypted ones, the list's glance.

use super::*;

#[test]
fn antigravity_tool_steps_come_only_when_asked() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("c.db");
    let db = conversation(&path, Pb::new());
    steps(&db);
    assert_eq!(
        kinds(&read(&path, false)),
        [
            (Kind::User, "Fix the build, please."),
            (Kind::Ai, "I will run the tests."),
            (Kind::Ai, "The tests pass."),
        ]
    );
    assert_eq!(
        kinds(&read(&path, true)),
        [
            (Kind::User, "Fix the build, please."),
            (Kind::Ai, "I will run the tests."),
            (Kind::Tool, "run_command {\"cmd\":\"cargo test\"}"),
            (Kind::Echo, "test result: ok"),
            (Kind::Ai, "The tests pass."),
        ]
    );
}

#[test]
fn a_step_still_made_waits_unless_left_for_good_in_the_middle() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("c.db");
    let db = conversation(&path, Pb::new());
    put(
        &db,
        0,
        USER,
        DONE,
        step(USER, DONE, T, said("Fix the build.")),
    );
    let cut = Pb::new().text(1, "Let me lo");
    put(
        &db,
        1,
        REPLY,
        GENERATING,
        step(REPLY, GENERATING, T + 1, cut),
    );
    put(
        &db,
        2,
        USER,
        DONE,
        step(USER, DONE, T + 2, said("Still there?")),
    );
    let asks = Pb::new().text(1, "May I run it?");
    put(&db, 3, REPLY, WAITING, step(REPLY, WAITING, T + 3, asks));
    let changed = antigravity::stamp(&path).1;
    let (msgs, at) = read_at(&path, 0, false, changed, &|| false);
    assert_eq!(kinds(&msgs), [(Kind::User, "Fix the build.")]);
    assert_eq!(
        at,
        Some(1),
        "a step being made waits while its conversation moves"
    );
    // Still for a while: the one in the middle will never end; the one at the end may.
    let later = changed + Duration::from_secs(11 * 60);
    let (msgs, at) = read_at(&path, 1, false, later, &|| false);
    assert_eq!(
        kinds(&msgs),
        [(Kind::Ai, "Let me lo"), (Kind::User, "Still there?")]
    );
    assert_eq!(at, Some(3));
    assert_eq!(
        antigravity::len(&path).unwrap(),
        3,
        "up to date while it waits"
    );
    // Its answer comes on the same line: the conversation grows, and it is read.
    put(
        &db,
        3,
        REPLY,
        DONE,
        step(REPLY, DONE, T + 3, reply("Done.")),
    );
    assert_eq!(antigravity::len(&path).unwrap(), 4);
    let (msgs, _) = read_at(&path, 3, false, SystemTime::now(), &|| false);
    assert_eq!(kinds(&msgs), [(Kind::Ai, "Done.")]);
}

#[test]
fn a_database_written_while_it_is_read_alone_logs_nothing() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("c.db");
    // Closed: no WAL, no shared memory, read alone.
    steps(&conversation(&path, Pb::new()));
    let writer = RefCell::new(None);
    let starts = || {
        let db = Connection::open(&path).unwrap();
        put(&db, 5, USER, DONE, step(USER, DONE, T + 5, said("More.")));
        *writer.borrow_mut() = Some(db);
        false
    };
    let (msgs, at) = read_at(&path, 0, false, SystemTime::now(), &starts);
    assert!(msgs.is_empty() && at.is_none(), "{msgs:?} {at:?}");
}

#[test]
fn a_wal_left_without_its_shared_memory_is_read_from_a_copy() {
    let tmp = tempfile::tempdir().unwrap();
    let live = tmp.path().join("live.db");
    let db = conversation(&live, Pb::new());
    steps(&db);
    // Antigravity cut short: its WAL stays, its shared memory does not.
    let left = tmp.path().join("left");
    std::fs::create_dir_all(&left).unwrap();
    let path = left.join("c.db");
    std::fs::copy(&live, &path).unwrap();
    std::fs::copy(tmp.path().join("live.db-wal"), left.join("c.db-wal")).unwrap();
    assert_eq!(read(&path, false).len(), 3);
    let mut there: Vec<String> = std::fs::read_dir(&left)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    there.sort();
    assert_eq!(there, ["c.db", "c.db-wal"], "nothing made beside it");
}

#[test]
fn metadata_that_fails_to_read_leaves_the_conversation_unread() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("c.db");
    let db = Connection::open(&path).unwrap();
    db.execute_batch(
        "CREATE TABLE steps (idx integer, step_type integer, status integer,
             step_payload blob, PRIMARY KEY (idx));
         CREATE TABLE trajectory_metadata_blob (id text, other blob, PRIMARY KEY (id));",
    )
    .unwrap();
    put(
        &db,
        0,
        USER,
        DONE,
        step(USER, DONE, T, said("Open the page.")),
    );
    let mut map = Steps::new(false, 0, None);
    let read = antigravity::read(
        &path,
        0,
        &mut map,
        SystemTime::now(),
        &|| false,
        &mut |_, _, _| panic!("nothing is logged"),
    );
    assert!(matches!(read, Err(Problem::Unreadable(_))), "{read:?}");
}

#[test]
fn encrypted_ones_alone_are_said_and_a_known_one_unread_stays_to_import() {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path();
    let dir = home
        .join(".gemini")
        .join("antigravity")
        .join("conversations");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("old.pb"), [0x9c, 0x41, 0x07]).unwrap();
    let agy = |known: &HashMap<String, Known>| {
        let sources = detect::scan(home, known, &HashMap::new(), &mut HashMap::new());
        let s = sources
            .into_iter()
            .find(|s| s.origin == Origin::Antigravity);
        s.map(|s| (s.found, s.pending(), s.locked))
    };
    assert_eq!(agy(&HashMap::new()), Some((0, 0, 1)));
    std::fs::write(dir.join(format!("{ID}.db")), "not a database").unwrap();
    let key = format!("agy:{ID}");
    let src = (key.clone(), 2, 3).into();
    let known = HashMap::from([(
        key,
        Known {
            id: "x".into(),
            src,
            trashed: false,
        },
    )]);
    assert_eq!(agy(&known), Some((1, 1, 1)));
}

#[test]
fn the_list_reads_a_title_a_folder_and_the_last_reply_alone() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("c.db");
    let workspace = Pb::new().text(1, "file:///d%3A/work");
    let db = conversation(&path, Pb::new().msg(1, workspace));
    steps(&db);
    let about = antigravity::look(&path, false, Some("Build fix")).unwrap();
    assert_eq!(about.title(), "Build fix");
    assert_eq!(about.cwd.as_deref(), Some("D:\\work"));
    assert_eq!(about.last, Some(((T + 4) * 1000 + 500) as i64));
    let about = antigravity::look(&path, false, None).unwrap();
    assert_eq!(about.title(), "Fix the build, please.");
}
