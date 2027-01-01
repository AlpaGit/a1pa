use std::io::Read;

use alpaa_core::Kind;
use alpaa_memory::{Memory, NewMsg};
use serde_json::{Value, json};

use super::*;
use crate::conversations::{Session, fresh};

const ID: &str = "0123456789abcdef";
const BRANCH: &str = "fedcba9876543210";

fn save(paths: &Paths, meta: &Meta) {
    let dir = paths.conversations().join(&meta.id);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("meta.json"), serde_json::to_vec(meta).unwrap()).unwrap();
}

fn header(folder: &Path) -> Value {
    serde_json::from_slice(&std::fs::read(folder.join(HEADER)).unwrap()).unwrap()
}

/// The lines of a conversation's file.
fn lines(folder: &Path, id: &str) -> Vec<Value> {
    let file = std::fs::File::open(folder.join(MESSAGES).join(format!("{id}.jsonl.zst"))).unwrap();
    let mut text = String::new();
    zstd::Decoder::new(file)
        .unwrap()
        .read_to_string(&mut text)
        .unwrap();
    text.lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect()
}

/// Two conversations, the second a branch of the first cut before its last message, and one in
/// the trash; the first still held open by its owner, as while a1pa runs.
fn filled(paths: &Paths) -> Memory {
    let mut meta = fresh(ID.into(), None, None, "Parser".into(), vec![]);
    meta.sessions.session = Some(Session {
        connector: "work".into(),
        id: "s-1".into(),
        upto: 3,
        folder: String::new(),
    });
    save(paths, &meta);
    let mem = Memory::open(&paths.conversations().join(ID)).unwrap();
    // A reply longer than a page is logged in several: one message for whoever reads it.
    let long = "word ".repeat(alpaa_memory::text::CAP / 4);
    mem.push(vec![
        NewMsg::new(Kind::User, "Fix \"it\""),
        NewMsg::new(Kind::Tool, r#"Bash {"command":"ls"}"#),
        NewMsg::new(Kind::Agent, long),
    ])
    .unwrap();
    let cut = mem.count();
    mem.push(vec![NewMsg::new(Kind::User, "bye")]).unwrap();
    let mut branch = fresh(BRANCH.into(), None, None, "Parser".into(), vec![]);
    branch.created = meta.created + 1;
    branch.parent = Some(crate::conversations::Parent {
        id: ID.into(),
        at: cut,
    });
    let own = mem.fork(cut, &paths.conversations().join(BRANCH)).unwrap();
    own.push(vec![NewMsg::new(Kind::User, "other way")])
        .unwrap();
    own.close();
    save(paths, &branch);
    let mut gone = fresh("00000000000000aa".into(), None, None, "Old".into(), vec![]);
    gone.trashed = Some(1);
    save(paths, &gone);
    mem
}

#[test]
fn everything_out_of_the_trash_is_written_then_only_what_grew() {
    let dir = tempfile::tempdir().unwrap();
    let paths = Paths::in_dir(dir.path());
    let mem = filled(&paths);
    let to = dir.path().join("out");

    let done = run(&paths, &to, &Which::All).unwrap();
    assert_eq!((done.conversations, done.written, done.kept), (2, 2, 0));
    let said = header(&to);
    assert_eq!(
        (&said["format"], &said["version"]),
        (&json!(FORMAT), &json!(1))
    );
    assert_eq!(said["trashed"], 1);
    let first = &said["conversations"][0];
    assert_eq!(
        (&first["id"], &first["title"]),
        (&json!(ID), &json!("Parser"))
    );
    assert_eq!(
        first["session"],
        json!({"connector": "work", "id": "s-1", "upto": 3, "folder": ""})
    );
    let read = lines(&to, ID);
    let kinds: Vec<_> = read.iter().map(|l| l["kind"].as_str().unwrap()).collect();
    assert_eq!(kinds, ["user", "tool", Kind::Agent.tag(), "user"]);
    assert_eq!(read[0]["text"], "Fix \"it\"");
    let long = read[2]["text"].as_str().unwrap();
    assert_eq!(long, "word ".repeat(alpaa_memory::text::CAP / 4));
    // The branch holds its past, read in its parent's journal, then its own words.
    let branch = lines(&to, BRANCH);
    assert_eq!(branch[..3], read[..3]);
    assert_eq!(branch[3]["text"], "other way");
    assert_eq!(branch.len(), 4);

    // Again: nothing to write, then the one that went on.
    let again = run(&paths, &to, &Which::All).unwrap();
    assert_eq!((again.written, again.kept), (0, 2));
    mem.push(vec![NewMsg::new(Kind::Agent, "done")]).unwrap();
    let grown = run(&paths, &to, &Which::All).unwrap();
    assert_eq!((grown.written, grown.kept), (1, 1));
    assert_eq!(lines(&to, ID).last().unwrap()["text"], "done");
    mem.close();
}

#[test]
fn a_few_are_written_by_id_and_the_header_lists_all() {
    let dir = tempfile::tempdir().unwrap();
    let paths = Paths::in_dir(dir.path());
    filled(&paths).close();
    let to = dir.path().join("out");
    let alone = run(&paths, &to, &Which::None).unwrap();
    assert_eq!((alone.conversations, alone.written), (2, 0));
    assert_eq!(header(&to)["conversations"][0].get("file"), None);

    let these = Which::These(vec![BRANCH.into(), "00000000000000aa".into()]);
    let done = run(&paths, &to, &these).unwrap();
    assert_eq!(
        (done.written, done.missing),
        (1, vec!["00000000000000aa".to_string()])
    );
    let said = header(&to);
    assert_eq!(said["conversations"][0].get("file"), None);
    assert_eq!(said["conversations"][1]["file"]["messages"], 4);
}

/// Keys, tokens, sign-in addresses and secret answers stay where they are.
#[test]
fn no_secret_leaves() {
    let dir = tempfile::tempdir().unwrap();
    let paths = Paths::in_dir(dir.path());
    std::fs::create_dir_all(&paths.data).unwrap();
    std::fs::write(
        &paths.config,
        "rules = \"Be brief\"\n\
         [[connector]]\nid = \"api\"\nkind = \"openai-api\"\nname = \"Work\"\nkey = \"SECRET-1\"\n\
         [[connector]]\nid = \"claude\"\nkind = \"anthropic-account\"\nname = \"SECRET-2@mail.test\"\n\
         [mcp.search]\ncommand = \"npx\"\nenv = { TOKEN = \"SECRET-3\" }\n",
    )
    .unwrap();
    std::fs::write(
        paths.data.join("projects.json"),
        r#"{"/work/app":{"name":"App","requests_token":"SECRET-4","requests_url":"https://SECRET-5@x.test"}}"#,
    )
    .unwrap();
    let meta: Meta = serde_json::from_value(json!({
        "id": ID, "created": 1, "updated": 2,
        "questions": [{"n": 1, "questions": [{
            "question": {"text": "Password?", "secret": true},
            "answer": {"answer": {"own": "SECRET-6"}},
        }, {
            "question": {"text": "Color?", "choices": [{"label": "Blue"}, {"label": "Gray"}]},
            "answer": {"answer": {"picked": [1]}, "told": true},
        }], "next": "Paint it"}],
    }))
    .unwrap();
    save(&paths, &meta);
    let to = dir.path().join("out");
    run(&paths, &to, &Which::All).unwrap();
    let text = std::fs::read_to_string(to.join(HEADER)).unwrap();
    assert!(!text.contains("SECRET"), "{text}");
    let said = header(&to);
    let asked = &said["conversations"][0]["questions"];
    assert_eq!(asked[0]["answered"], true);
    assert_eq!(asked[0].get("answer"), None);
    // One call's answers leave together: what was given is said, and which call it is of.
    assert_eq!(
        (&asked[1]["set"], &asked[1]["told"]),
        (&json!(1), &json!(true))
    );
    assert_eq!(asked[1]["answer"], json!({"picked": [1]}));
    assert_eq!(asked[1]["next"], "Paint it");
    assert_eq!(said["settings"]["rules"], "Be brief");
    assert_eq!(said["settings"]["mcp_servers"], json!(["search"]));
    let connectors = said["connectors"].as_array().unwrap();
    let named = |id: &str| {
        connectors
            .iter()
            .find(|c| c["id"] == id)
            .unwrap()
            .get("name")
    };
    assert_eq!(
        (named("api"), named("claude")),
        (Some(&json!("Work")), None)
    );
    assert_eq!(said["projects"][0]["name"], "App");
}

#[test]
fn it_never_writes_in_a1pas_own_data() {
    let dir = tempfile::tempdir().unwrap();
    let paths = Paths::in_dir(dir.path());
    filled(&paths).close();
    let to = paths.data.join("exports").join("one");
    assert!(matches!(
        run(&paths, &to, &Which::All),
        Err(ExportError::InsideData)
    ));
    assert!(!paths.data.join("exports").exists());
}

/// A message logged just before a1pa stopped, which its index never told, is exported all the same.
#[test]
fn a_message_the_index_lost_is_exported() {
    let dir = tempfile::tempdir().unwrap();
    let paths = Paths::in_dir(dir.path());
    let mem = filled(&paths);
    let to = dir.path().join("out");
    run(&paths, &to, &Which::All).unwrap();
    let index = paths.conversations().join(ID).join("main.idx");
    let before = std::fs::read(&index).unwrap();
    mem.push(vec![NewMsg::new(Kind::Agent, "last words")])
        .unwrap();
    mem.close();
    std::fs::write(&index, before).unwrap();

    let done = run(&paths, &to, &Which::All).unwrap();
    assert_eq!((done.written, done.kept), (1, 1));
    assert_eq!(lines(&to, ID).last().unwrap()["text"], "last words");
}

/// Settings that do not parse are read for what they still say, and nothing is written beside
/// them, nor anywhere in a1pa's folders.
#[test]
fn broken_settings_are_left_alone() {
    fn files(dir: &Path, out: &mut Vec<(PathBuf, Vec<u8>)>) {
        for entry in std::fs::read_dir(dir).unwrap().flatten() {
            match entry.path() {
                p if p.is_dir() => files(&p, out),
                p => out.push((p.clone(), std::fs::read(&p).unwrap())),
            }
        }
        out.sort();
    }
    let dir = tempfile::tempdir().unwrap();
    let out = tempfile::tempdir().unwrap();
    let paths = Paths::in_dir(dir.path());
    filled(&paths).close();
    std::fs::write(
        &paths.config,
        "rules = \"Be brief\"\nlist_width = \"wide\"\n",
    )
    .unwrap();
    let (mut before, mut after) = (Vec::new(), Vec::new());
    files(dir.path(), &mut before);
    run(&paths, out.path(), &Which::All).unwrap();
    files(dir.path(), &mut after);
    assert!(
        before == after,
        "{:?}",
        after.iter().map(|(p, _)| p).collect::<Vec<_>>()
    );
    assert_eq!(header(out.path())["settings"]["rules"], "Be brief");
}

/// What the next a1pa would take up is said, each thing once: what its journal holds already is
/// among the messages.
#[test]
fn what_was_under_way_is_said() {
    let dir = tempfile::tempdir().unwrap();
    let paths = Paths::in_dir(dir.path());
    filled(&paths).close();
    let file = paths.conversations().join(ID).join("meta.json");
    let mut meta: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    let pages = 1_000;
    meta["sending"] = json!([[0, "logged"], [pages, "placed"], [null, "sent"]]);
    meta["mail"] = json!([[0, "[A] told"], [null, "[B] to tell"]]);
    meta["queue"] = json!(["queued"]);
    std::fs::write(&file, serde_json::to_vec(&meta).unwrap()).unwrap();
    std::fs::write(
        paths.data.join("waits.json"),
        serde_json::to_vec(&json!({ID: {"wait": [[4, 5]], "cut": true}})).unwrap(),
    )
    .unwrap();
    let to = dir.path().join("out");
    run(&paths, &to, &Which::None).unwrap();
    let said = &header(&to)["conversations"][0];
    assert_eq!(
        (&said["cut"], &said["waiting"]),
        (&json!(true), &json!([4]))
    );
    assert_eq!(
        said["unsent"],
        json!([{"text": "placed"}, {"text": "sent"}])
    );
    assert_eq!(said["reports"], json!(["[B] to tell"]));
    assert_eq!(said["queue"], json!([{"text": "queued"}]));
}
