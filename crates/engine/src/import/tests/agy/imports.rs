//! Antigravity's conversations through the engine: imported once, then only what is new;
//! the list of what the import knows.

use super::*;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_antigravity_conversation_imports_its_words_once_then_only_what_is_new() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let work = root.join("work");
    std::fs::create_dir_all(&work).unwrap();
    let gemini = root.join("home").join(".gemini").join("antigravity");
    let dir = gemini.join("conversations");
    let workspace = Pb::new().text(1, &uri(&work));
    let db = conversation(&dir.join(format!("{ID}.db")), Pb::new().msg(1, workspace));
    steps(&db);
    // Still being written: it waits for the next import.
    let half = Pb::new().text(1, "Now the do");
    put(
        &db,
        5,
        REPLY,
        GENERATING,
        step(REPLY, GENERATING, T + 5, half),
    );
    // A subagent's conversation (its parent named): not the user's.
    let sub = conversation(
        &dir.join(format!("{SUB}.db")),
        Pb::new().text(5, ID).int(17, 1),
    );
    put(
        &sub,
        0,
        USER,
        DONE,
        step(USER, DONE, T, said("Open the page.")),
    );
    // Nothing yet but the user's words, still pending.
    let late = conversation(&dir.join(format!("{LATE}.db")), Pb::new());
    put(
        &late,
        0,
        USER,
        PENDING,
        step(USER, PENDING, T, said("And the docs?")),
    );
    let titles = Connection::open(gemini.join("conversation_summaries.db")).unwrap();
    titles
        .execute_batch(&format!(
            "CREATE TABLE conversation_summaries (conversation_id text,
                 title text NOT NULL DEFAULT '', PRIMARY KEY (conversation_id));
             INSERT INTO conversation_summaries VALUES ('{ID}', 'Build fix'), ('{SUB}', '');"
        ))
        .unwrap();
    drop(titles);

    let engine = start(root);
    let v = run(&engine, What::Local(Origin::Antigravity)).await;
    let last = v.last.expect("an outcome");
    assert_eq!((last.created.len(), last.problem), (1, None));
    let key = format!("agy:{ID}");
    let meta = meta_of(&engine, &key);
    assert_eq!(meta.title, "Build fix");
    assert_eq!(meta.created, (T * 1000 + 500) as i64, "the step's own date");
    assert_eq!(meta.folders, std::slice::from_ref(&work));
    let recs = journal(root, &meta.id);
    let got: Vec<(Kind, &str)> = recs.iter().map(|r| (r.kind, r.text.as_str())).collect();
    assert_eq!(got[0].0, Kind::Note);
    let opening = format!("Antigravity session in {}, from ", work.display());
    assert!(got[0].1.starts_with(&opening), "{}", got[0].1);
    assert_eq!(
        got[1..],
        [
            (Kind::User, "Fix the build, please."),
            (Kind::Ai, "I will run the tests."),
            (Kind::Ai, "The tests pass."),
        ]
    );
    assert!(
        recs.iter()
            .all(|r| r.imported && !r.text.contains("secret"))
    );
    assert_eq!(meta.src.clone().expect("its source").at, 5);
    let sub_key = format!("agy:{SUB}");
    assert!(
        engine
            .conversations()
            .iter()
            .all(|m| m.src.as_ref().is_none_or(|s| s.key != sub_key))
    );

    // The reply ends, the user writes again in a step Antigravity cleared since (its items are
    // all it keeps), and the pending words are taken in place: only they come.
    let done = reply("Now the docs are done.");
    put(&db, 5, REPLY, DONE, step(REPLY, DONE, T + 5, done));
    let cleared = Pb::new().msg(3, Pb::new().text(1, "Thanks!"));
    put(&db, 6, USER, CLEARED, step(USER, CLEARED, T + 6, cleared));
    put(
        &late,
        0,
        USER,
        DONE,
        step(USER, DONE, T, said("And the docs?")),
    );
    let v = run(&engine, What::Local(Origin::Antigravity)).await;
    let last = v.last.expect("an outcome");
    assert_eq!((last.created.len(), last.updated, last.messages), (1, 1, 4));
    let recs = journal(root, &meta.id);
    let got: Vec<(Kind, &str)> = recs.iter().map(|r| (r.kind, r.text.as_str())).collect();
    assert_eq!(
        got[4..],
        [
            (Kind::Ai, "Now the docs are done."),
            (Kind::User, "Thanks!")
        ]
    );
    let late = journal(root, &meta_of(&engine, &format!("agy:{LATE}")).id);
    assert_eq!(late[1].text, "And the docs?");
    engine.shutdown();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn one_picked_in_part_then_finished_in_place_is_listed_with_what_is_new() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let dir = root.join("home").join(".gemini").join("antigravity-cli");
    let db = conversation(
        &dir.join("conversations").join(format!("{ID}.db")),
        Pb::new(),
    );
    put(
        &db,
        0,
        USER,
        DONE,
        step(USER, DONE, T, said("Fix the build.")),
    );
    let half = Pb::new().text(1, "Look");
    put(
        &db,
        1,
        REPLY,
        GENERATING,
        step(REPLY, GENERATING, T + 1, half),
    );
    put(
        &db,
        2,
        USER,
        DONE,
        step(USER, DONE, T + 2, said("Still there?")),
    );
    let engine = start(root);
    look(&engine).await;
    let key = format!("agy:{ID}");
    pick(&engine, &[&key]).await;
    // The reply waited for ends in place; the list is looked at again, its folders kept.
    put(
        &db,
        1,
        REPLY,
        DONE,
        step(REPLY, DONE, T + 1, reply("Looked.")),
    );
    engine.import_list_file(root.join("no-export.zip"));
    listed(&engine, |l| {
        l.exports.iter().any(|(_, s)| matches!(s, Shelf::Failed(_)))
    })
    .await;
    let l = settled(&engine).await;
    assert!(
        matches!(row(&l, &key).state, State::Grown(_, Some(2))),
        "{:?}",
        row(&l, &key).state
    );
    engine.shutdown();
}
