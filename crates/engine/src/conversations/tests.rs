use super::*;

#[test]
fn titles() {
    assert_eq!(title_from("  \n Hello there \nmore"), "Hello there");
    let long = "word ".repeat(30);
    let t = title_from(&long);
    assert!(t.ends_with('…') && t.chars().count() <= 61);
}

/// What is sent keeps a pasted block's indentation and its line breaks inside; only the blank
/// lines before it and the whitespace after it go.
#[test]
fn a_message_goes_word_for_word_less_its_blank_ends() {
    assert_eq!(
        as_sent("\n  \n    fn main() {\n\n    }\n\n"),
        "    fn main() {\n\n    }"
    );
    assert_eq!(as_sent("  hello  "), "  hello");
    assert_eq!(as_sent(" \n \t "), "");
}

#[test]
fn create_update_reload() {
    let dir = tempfile::tempdir().unwrap();
    let mut c = Conversations::load(dir.path(), Saver::inline());
    let a = c.create(None, None, String::new(), Vec::new());
    std::thread::sleep(std::time::Duration::from_millis(2));
    let b = c.create(
        None,
        Some(Parent {
            id: a.id.clone(),
            at: 3,
        }),
        "B".into(),
        vec!["D:/work".into(), "D:/site".into()],
    );
    c.update(&a.id, |m| {
        m.title = "A".into();
        m.updated = now_ms() + 10;
        m.draft = "half typed".into();
    });
    let c = Conversations::load(dir.path(), Saver::inline());
    let list = c.list();
    assert_eq!(list.len(), 2);
    assert_eq!(list[0].title, "A");
    assert_eq!(list[0].draft, "half typed");
    assert_eq!(list[1].parent, Some(Parent { id: a.id, at: 3 }));
    assert_eq!(list[1].id, b.id);
    assert_eq!(
        list[1].folders,
        vec![PathBuf::from("D:/work"), PathBuf::from("D:/site")]
    );
    assert!(list[0].folders.is_empty());
}

/// Metas written when a conversation had one folder at most still load, as a list of one;
/// none is written back under the old name.
#[test]
fn a_single_folder_from_older_metas() {
    let read = |json: &str| serde_json::from_str::<Meta>(json).expect("meta");
    let base = r#""id":"x","created":1,"updated":1"#;
    assert_eq!(
        read(&format!(r#"{{{base},"folder":"D:/work"}}"#)).folders,
        vec![PathBuf::from("D:/work")]
    );
    assert_eq!(
        read(&format!(r#"{{{base},"folders":["D:/a","D:/b"]}}"#)).folders,
        vec![PathBuf::from("D:/a"), PathBuf::from("D:/b")]
    );
    assert!(
        read(&format!(r#"{{{base},"folder":null}}"#))
            .folders
            .is_empty()
    );
    let none = read(&format!("{{{base}}}"));
    assert!(none.folders.is_empty());
    assert!(
        !serde_json::to_string(&none)
            .expect("json")
            .contains("folder")
    );

    // On disk, through a reload.
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("x")).unwrap();
    std::fs::write(
        dir.path().join("x").join("meta.json"),
        format!(r#"{{{base},"title":"old","folder":"D:/work"}}"#),
    )
    .unwrap();
    let mut c = Conversations::load(dir.path(), Saver::inline());
    assert_eq!(
        c.get("x").map(|m| m.folders.clone()),
        Some(vec![PathBuf::from("D:/work")])
    );
    c.update("x", |m| m.folders.push("D:/site".into()));
    let written = std::fs::read_to_string(dir.path().join("x").join("meta.json")).unwrap();
    assert!(written.contains(r#""folders":["#) && !written.contains(r#""folder":"#));
    let c = Conversations::load(dir.path(), Saver::inline());
    assert_eq!(c.get("x").map(|m| m.folders.len()), Some(2), "{written}");
}

/// A queued message's id lives in RAM only: the file holds the texts, as plain strings, and
/// nothing at all for an empty queue; read back, each message gets an id of its own.
#[test]
fn queued_ids_are_never_written() {
    let dir = tempfile::tempdir().unwrap();
    let mut c = Conversations::load(dir.path(), Saver::inline());
    let a = c.create(None, None, String::new(), Vec::new());
    let path = dir.path().join(&a.id).join("meta.json");
    assert!(!std::fs::read_to_string(&path).unwrap().contains("queue"));
    c.update(&a.id, |m| {
        m.queue = vec![
            Queued::new(Out::text("one".into())),
            Queued::new(Out::text("one".into())),
        ];
    });
    let ids: Vec<u64> = c.get(&a.id).unwrap().queue.iter().map(|q| q.id).collect();
    assert_ne!(ids[0], ids[1], "two equal texts are two messages");
    let written = std::fs::read_to_string(&path).unwrap();
    assert!(written.contains(r#""queue":["one","one"]"#), "{written}");
    let c = Conversations::load(dir.path(), Saver::inline());
    let back = &c.get(&a.id).unwrap().queue;
    let texts: Vec<&str> = back.iter().map(|q| q.text.as_str()).collect();
    assert_eq!(texts, vec!["one", "one"]);
    assert_ne!(back[0].id, back[1].id);
    assert!(back.iter().all(|q| !ids.contains(&q.id)));
}

/// An edit kept by an older build (`[first, text]`, its files still with its message) reads as
/// one whose files are read again; one of this build writes its chips, none included.
#[test]
fn an_edit_is_written_with_its_chips() {
    let old: Edit = serde_json::from_str(r#"[3,"words"]"#).unwrap();
    assert_eq!(
        (old.first, old.text.as_str(), old.files.clone()),
        (3, "words", None)
    );
    let none = Edit {
        files: Some(Vec::new()),
        ..old.clone()
    };
    assert_eq!(serde_json::to_string(&none).unwrap(), r#"[3,"words",[]]"#);
    let chips = Edit {
        files: Some(vec![Attachment {
            id: "i".into(),
            name: "n".into(),
        }]),
        ..old
    };
    let written = serde_json::to_string(&chips).unwrap();
    assert_eq!(written, r#"[3,"words",[["i","n"]]]"#);
    assert_eq!(serde_json::from_str::<Edit>(&written).unwrap(), chips);
}

/// A new conversation begins with the prompt of now (the sub-agents paragraph); one that began
/// before keeps its own, and so does a branch of it.
#[test]
fn a_conversation_keeps_the_prompt_it_began_with() {
    let dir = tempfile::tempdir().unwrap();
    let mut c = Conversations::load(dir.path(), Saver::inline());
    let new = c.create(None, None, String::new(), Vec::new());
    assert_eq!(new.prompt, PROMPT);
    // One that began before: its meta has no `prompt`.
    c.update(&new.id, |m| m.prompt = 0);
    let branch = c.create(
        None,
        Some(Parent {
            id: new.id.clone(),
            at: 2,
        }),
        String::new(),
        Vec::new(),
    );
    assert_eq!(branch.prompt, 0);
    let c = Conversations::load(dir.path(), Saver::inline());
    assert!(c.list().iter().all(|m| m.prompt == 0));
}

/// A meta there at the start that did not read is listed afresh and never written until it
/// reads; read at last (`adopt`), it keeps all it held (its title, the conversation it carries
/// on) and takes the change made here meanwhile.
#[test]
fn a_meta_not_read_at_the_start_keeps_all_it_held_once_it_reads() {
    let dir = tempfile::tempdir().unwrap();
    let id = "0001";
    let folder = dir.path().join(id);
    let path = folder.join("meta.json");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("lock"), b"").unwrap();
    // There, but not as this version reads it (a newer one wrote it).
    std::fs::write(&path, br#"{"id":["a newer shape"]}"#).unwrap();
    let mut c = Conversations::load(dir.path(), Saver::inline());
    c.set_writer(Arc::new(crate::sync::MetaWrite {
        inner: std::sync::Weak::new(),
    }));
    c.update(id, |m| m.draft = "typed".into());
    assert_eq!(
        std::fs::read(&path).unwrap(),
        br#"{"id":["a newer shape"]}"#,
        "written while it was not read"
    );
    let mut users = fresh(id.into(), None, None, String::new(), Vec::new());
    users.title = "Plan".into();
    users.carries_on = Some("0000".into());
    std::fs::write(&path, serde_json::to_vec(&users).unwrap()).unwrap();
    c.adopt(users);
    let disk: Meta = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    assert_eq!(disk.title, "Plan");
    assert_eq!(disk.carries_on.as_deref(), Some("0000"));
    assert_eq!(disk.draft, "typed");
}

/// A meta a machine that stopped right after its write left as zeros never reads: the title and
/// folders the user gives it back are written, and still there at the next start.
#[test]
fn a_meta_left_as_zeros_keeps_what_the_user_gives_it_back_across_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let id = "0001";
    let folder = dir.path().join(id);
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("lock"), b"").unwrap();
    std::fs::write(folder.join("meta.json"), [0u8; 346]).unwrap();
    let load = || {
        let mut c = Conversations::load(dir.path(), Saver::inline());
        c.set_writer(Arc::new(crate::sync::MetaWrite {
            inner: std::sync::Weak::new(),
        }));
        c
    };
    let mut c = load();
    c.update(id, |m| {
        m.title = "Plan".into();
        m.folders = vec![PathBuf::from("D:/work")];
    });
    drop(c);
    let again = load().list();
    assert_eq!(again.len(), 1);
    assert_eq!(again[0].title, "Plan");
    assert_eq!(again[0].folders, vec![PathBuf::from("D:/work")]);
}
