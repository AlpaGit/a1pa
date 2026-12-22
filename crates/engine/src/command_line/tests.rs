use std::path::PathBuf;

use super::args::{Asked, Line, Wait, read};
use super::title_of;
use crate::export::all::Which;

fn line(words: &[&str]) -> Result<Line, String> {
    read(words.iter().map(|w| w.to_string()))
}

/// Each command reads its words and options, `=` or the next word for a value, `--` ending the
/// options; a line not taken says why, with the usage.
#[test]
fn the_command_line_reads_its_commands() {
    assert_eq!(
        line(&[
            "run",
            "fix",
            "the",
            "tests",
            "--model=acct/opus",
            "-f",
            "/w",
            "--no-wait",
            "--json"
        ]),
        Ok(Line {
            asked: Asked::Run {
                text: "fix the tests".into(),
                model: Some(("acct".into(), "opus".into())),
                folders: vec![PathBuf::from("/w")],
                preset: None,
                wait: Wait::No,
            },
            json: true,
        })
    );
    assert_eq!(
        line(&["send", "01a1cdd5498b558d", "--", "-v is the flag"]).map(|l| l.asked),
        Ok(Asked::Send {
            id: "01a1cdd5498b558d".into(),
            text: "-v is the flag".into(),
            wait: Wait::Default,
        })
    );
    assert_eq!(
        line(&["logs", "k3", "--tail", "5"]).map(|l| l.asked),
        Ok(Asked::Logs {
            id: "k3".into(),
            tail: 5,
        })
    );
    assert_eq!(line(&["ls"]).map(|l| l.asked), Ok(Asked::List));
    assert_eq!(
        line(&["debug", "--json"]),
        Ok(Line {
            asked: Asked::Debug,
            json: true
        })
    );
    assert!(line(&["debug", "extra"]).is_err());
    let export = |words: &[&str]| match line(words).map(|l| l.asked) {
        Ok(Asked::ExportAll { which, .. }) => which,
        other => panic!("{other:?}"),
    };
    assert_eq!(export(&["export-all", "/out"]), Which::All);
    assert_eq!(
        export(&["export-all", "/out", "--header-only"]),
        Which::None
    );
    assert_eq!(
        export(&["export-all", "/out", "-c", "a", "-c", "b"]),
        Which::These(vec!["a".into(), "b".into()])
    );
    // A send names its conversation by its id, first or as an option; without one, a new
    // conversation, as `run` starts one.
    let to = |words: &[&str]| match line(words).map(|l| l.asked) {
        Ok(Asked::Send { id, text, .. }) => (Some(id), text),
        Ok(Asked::Run { text, .. }) => (None, text),
        other => panic!("{other:?}"),
    };
    assert_eq!(
        to(&["send", "01a1cdd5498b558d", "go", "on"]),
        (Some("01a1cdd5498b558d".into()), "go on".into())
    );
    assert_eq!(
        to(&["send", "-c", "k3", "go"]),
        (Some("k3".into()), "go".into())
    );
    assert_eq!(to(&["send", "Deploy", "now"]), (None, "Deploy now".into()));
    // After `--`, a first word of digits is the message's, never an id.
    assert_eq!(
        to(&["send", "--", "20261112", "report"]),
        (None, "20261112 report".into())
    );
    // A quoted message that starts with a dash is words, not an option.
    assert_eq!(to(&["send", "- one\n- two"]), (None, "- one\n- two".into()));
    for wrong in [
        &["run"][..],
        &["send", "-c", "k3"],
        &["send", "01a1cdd5498b558d"],
        &["wait"],
        &["run", "x", "--model", "opus"],
        &["logs", "k3", "--tail", "zero"],
        &["run", "x", "--colour"],
        &["fly"],
        // An option that does not go with its command, words after an id that stands alone.
        &["ls", "-n", "5"],
        &["send", "01a1cdd5498b558d", "x", "-m", "a/b"],
        &["wait", "01a1cdd5498b558d", "now"],
    ] {
        let said = line(wrong).unwrap_err();
        assert!(said.contains("a1pa-tui"), "{wrong:?}: {said}");
    }
}

/// A child's title is its task's first line, cut on a word.
#[test]
fn a_childs_title_is_its_first_line() {
    assert_eq!(
        title_of("\n  Fix the parser\nand its tests"),
        "Fix the parser"
    );
    let long = title_of("Rewrite the whole migration module so it streams rows instead of loading");
    assert!(long.ends_with('…') && long.chars().count() <= 41, "{long}");
}

/// Explicit Plan, inherited Plan and a later Plan default all leave children able to execute.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn children_start_with_execution_permissions() {
    use alpaa_core::Mode;
    let dir = tempfile::tempdir().unwrap();
    let e = crate::plans::tests::engine(dir.path());
    let parent = e.create().id;
    for mode in Mode::ALL {
        e.set_mode(&parent, Some(mode));
        for asked in [None, Some(Mode::Plan), Some(Mode::Full)] {
            let mut input = serde_json::json!({ "title": "Worker", "task": "Work" });
            if let Some(asked) = asked {
                input["mode"] = serde_json::to_value(asked).unwrap();
            }
            let id = e.inner.start_child(&parent, &input).await.unwrap().id;
            let expected = Mode::Full;
            let meta = e.conversations().into_iter().find(|m| m.id == id).unwrap();
            assert_eq!(
                meta.mode,
                Some(expected),
                "parent {mode:?}, asked {asked:?}"
            );
            e.apply_setting(crate::setting_list::Change::DefaultMode(Mode::Plan));
            assert_eq!(e.inner.mode_of(&id), expected);
        }
    }
    tokio::task::spawn_blocking(move || e.shutdown())
        .await
        .unwrap();
}

/// From an agent's shell: a child of its conversation, in its folders; its words to another
/// conversation as mail; the journal read back, its count and its last lines.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_agents_command_line_starts_a_child_and_writes_to_another() {
    let dir = tempfile::tempdir().unwrap();
    let e = crate::plans::tests::engine(&dir.path().join("data"));
    let parent = e.create_in(Vec::new()).id;
    let other = e.create_in(Vec::new()).id;
    let child = e
        .cli_child(&parent, "Fix the parser", Vec::new(), None, None)
        .await
        .unwrap();
    // The agent reads that its report comes back to it.
    assert!(child.said.contains("don't wait"), "{}", child.said);
    let meta = e
        .conversations()
        .into_iter()
        .find(|m| m.id == child.id)
        .unwrap();
    assert_eq!(meta.launched_by.as_deref(), Some(parent.as_str()));
    assert_eq!(meta.title, "Fix the parser");
    // A ready-made agent: its child starts as `start_chat` starts one, in the agent's mode.
    let explorer = e
        .cli_child(
            &parent,
            "Find it",
            Vec::new(),
            None,
            Some("explorer".into()),
        )
        .await
        .unwrap();
    let meta = e
        .conversations()
        .into_iter()
        .find(|m| m.id == explorer.id)
        .unwrap();
    assert_eq!(meta.mode, Some(alpaa_core::Mode::Full));
    // Neither an agent nor a preset, or an agent hidden from the agents: no child, and why.
    let none = e
        .cli_child(&parent, "x", Vec::new(), None, Some("Tester".into()))
        .await
        .unwrap_err();
    assert!(none.contains("The agents: explorer, planner"), "{none}");
    e.set_ready_agent(crate::ready::Changed {
        name: "planner".into(),
        hidden: true,
        ..Default::default()
    });
    let hidden = e
        .cli_child(&parent, "x", Vec::new(), None, Some("planner".into()))
        .await
        .unwrap_err();
    assert!(hidden.contains("No agent or preset"), "{hidden}");
    assert!(e.cli_mail(&parent, &other, "hello").is_ok());
    assert!(
        e.cli_mail(&parent, &parent, "me").is_err(),
        "never to itself"
    );
    assert!(e.cli_mail(&parent, "nope", "x").is_err());
    // Its words reach the other conversation's journal, as a report naming who wrote.
    crate::subchats::tests_deliver(&e, &other);
    let end = std::time::Instant::now() + std::time::Duration::from_secs(20);
    let first = loop {
        if let Some(first) = e
            .cli_tail(&other, 5)
            .await
            .and_then(|t| t.into_iter().next())
        {
            break first;
        }
        assert!(std::time::Instant::now() < end, "the words delivered");
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    };
    assert_eq!((first.id, first.kind.as_str()), (0, "work"));
    assert!(first.text.contains("hello"), "{}", first.text);
    // A `run` sent again to a new host finds the child its first host made: none twice.
    let again = e.cli_child_again(&parent, "Fix the parser", 0).unwrap();
    assert_eq!(again.id, child.id);
    assert!(e.cli_reply("nope", None).await.is_none());
    tokio::task::spawn_blocking(move || e.shutdown())
        .await
        .unwrap();
}

/// `ls` and `logs` with no engine read the data folder as it is: the metas, and a conversation's
/// last messages with their pages joined, a branch's past read in its parent's journal; never a
/// path outside the conversations, nor one in the trash.
#[test]
fn ls_and_logs_read_the_folder_with_no_engine() {
    use alpaa_core::Kind;
    use alpaa_memory::store::{MsgRecord, Store};

    use super::offline;
    let dir = tempfile::tempdir().unwrap();
    let paths = crate::config::Paths::in_dir(dir.path());
    let id = "0123456789abcdef";
    let folder = paths.conversations().join(id);
    {
        let (mut s, _, _) = Store::open(&folder).unwrap();
        let rec = |kind, text: &str, more| MsgRecord {
            kind,
            date: 0,
            text: text.into(),
            images: vec![],
            imported: false,
            more,
        };
        s.append_messages(&[
            rec(Kind::User, "hello", false),
            rec(Kind::Agent, "first ", true),
            rec(Kind::Agent, "second", false),
            rec(Kind::User, "bye", false),
        ])
        .unwrap();
    }
    let mut meta = crate::conversations::fresh(id.into(), None, None, "Hi".into(), vec![]);
    let write = |m: &crate::conversations::Meta| {
        std::fs::write(folder.join("meta.json"), serde_json::to_vec(m).unwrap()).unwrap()
    };
    write(&meta);
    let listed = offline::conversations(&paths);
    assert_eq!(
        listed.iter().map(|m| m.id.as_str()).collect::<Vec<_>>(),
        [id]
    );
    let said = offline::tail(&paths, id, 2).unwrap();
    assert_eq!(
        said.iter()
            .map(|l| (l.id, l.kind.as_str(), l.text.as_str()))
            .collect::<Vec<_>>(),
        [(1, Kind::Agent.tag(), "first second"), (3, "user", "bye")]
    );
    // One message: read back from its end, never more.
    let last = offline::tail(&paths, id, 1).unwrap();
    assert_eq!(last.iter().map(|l| l.id).collect::<Vec<_>>(), [3]);
    assert!(offline::tail(&paths, "../x", 2).is_none());
    // A branch cut before "bye": its own reply, then its past in its parent's journal.
    let branch = "fedcba9876543210";
    {
        let parent = alpaa_memory::Memory::open(&folder).unwrap();
        let mem = parent.fork(3, &paths.conversations().join(branch)).unwrap();
        mem.push(vec![alpaa_memory::NewMsg::new(Kind::User, "branch reply")])
            .unwrap();
        mem.close();
        parent.close();
    }
    let mut b = crate::conversations::fresh(branch.into(), None, None, "Hi".into(), vec![]);
    b.parent = Some(crate::conversations::Parent {
        id: id.into(),
        at: 3,
    });
    std::fs::write(
        paths.conversations().join(branch).join("meta.json"),
        serde_json::to_vec(&b).unwrap(),
    )
    .unwrap();
    let said = offline::tail(&paths, branch, 2).unwrap();
    assert_eq!(
        said.iter()
            .map(|l| (l.id, l.text.as_str()))
            .collect::<Vec<_>>(),
        [(1, "first second"), (3, "branch reply")]
    );
    meta.trashed = Some(1);
    write(&meta);
    assert!(offline::tail(&paths, id, 2).is_none());
}

/// A request for the user's answer keeps the command line's host only while a command waits on
/// its conversation (it read it lately): nobody else would answer it.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_approval_keeps_the_host_while_a_command_waits_on_it() {
    let dir = tempfile::tempdir().unwrap();
    let e = crate::plans::tests::engine(&dir.path().join("data"));
    let id = e.create_in(Vec::new()).id;
    let approval = alpaa_core::Approval {
        id: "r1".into(),
        need: alpaa_core::Need::Command,
        tool: "Bash".into(),
        what: "cargo test".into(),
        why: None,
        input: serde_json::Value::Null,
        covers: Default::default(),
    };
    let tell: crate::approvals::Tell = std::sync::Arc::new(|_| {});
    let _asked = e.inner.approvals.ask(&id, None, approval, tell);
    assert_eq!(e.background().awaited, 0, "nobody waits on it");
    assert!(!super::hosted::keeps(e.background()));
    e.cli_reply(&id, None).await;
    assert_eq!(e.background().awaited, 1);
    assert!(super::hosted::keeps(e.background()));
}
