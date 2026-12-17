use super::*;
use alpaa_engine::conversations::Parent;

fn root(i: u64, kind: Kind, text: &str, more: bool) -> Root {
    Root {
        i,
        kind,
        text: text.into(),
        date: 0,
        images: vec![],
        imported: false,
        more,
    }
}

fn meta(id: &str, updated: i64, parent: Option<(&str, u64)>) -> Meta {
    let mut m = crate::app::tests::meta(id, id, updated);
    m.parent = parent.map(|(id, at)| Parent { id: id.into(), at });
    m
}

/// The refusals logged after a message that answered the calls' cards stay with those calls:
/// one line of steps before the message, none of results alone after it.
#[test]
fn results_after_a_message_sent_during_the_call_stay_with_their_calls() {
    let refused = format!("error: {}", alpaa_core::ANSWERED);
    let roots: BTreeMap<u64, Root> = [
        root(0, Kind::Tool, r#"Bash {"command":"git tag v1"}"#, false),
        root(1, Kind::User, "no tag", false),
        root(2, Kind::Echo, &refused, false),
        root(3, Kind::Agent, "Fine.", false),
    ]
    .into_iter()
    .map(|r| (r.i, r))
    .collect();
    let got = items(&roots);
    assert!(
        matches!(&got[..], [Item::Steps { first: 0, last: 2, seen: 2, activity, .. }, Item::User { first: 1, .. }, Item::Agent { first: 3, .. }] if activity.running() == 0),
        "{got:?}"
    );
}

/// Words the agent wrote while a command ran in the background are logged before the command's
/// result: the result stays with its call, one line of steps before the words.
#[test]
fn a_result_after_words_written_while_its_call_ran_stays_with_it() {
    let roots: BTreeMap<u64, Root> = [
        root(0, Kind::Tool, r#"execute {"command":"cargo build"}"#, false),
        root(1, Kind::Agent, "Waiting for the build.", false),
        root(2, Kind::Echo, "ok", false),
        root(3, Kind::Agent, "Done.", false),
    ]
    .into_iter()
    .map(|r| (r.i, r))
    .collect();
    let got = items(&roots);
    assert!(
        matches!(&got[..], [Item::Steps { first: 0, last: 2, seen: 2, activity, .. }, Item::Agent { first: 1, .. }, Item::Agent { first: 3, .. }] if activity.running() == 0),
        "{got:?}"
    );
}

#[test]
fn pages_join_and_steps_fold() {
    let roots: BTreeMap<u64, Root> = [
        root(0, Kind::User, "long ", true),
        root(1, Kind::User, "question", false),
        root(2, Kind::Tool, "recall {\"id\":0}", false),
        root(3, Kind::Echo, "lines", false),
        root(4, Kind::Tool, "recall {\"id\":1}", false),
        root(5, Kind::Echo, "2026", false),
        root(6, Kind::Agent, "answer", false),
        root(7, Kind::User, "next", false),
        root(8, Kind::User, "again", false),
    ]
    .into_iter()
    .map(|r| (r.i, r))
    .collect();
    assert_eq!(
        items(&roots),
        vec![
            Item::User {
                first: 0,
                text: "long question".into()
            },
            Item::Steps {
                first: 2,
                last: 5,
                seen: 4,
                activity: {
                    let mut a = Box::<Activity>::default();
                    for call in ["recall {\"id\":0}", "recall {\"id\":1}"] {
                        a.call(call);
                        a.result("ok");
                    }
                    a
                },
                live: false,
            },
            Item::Agent {
                first: 6,
                text: "answer".into()
            },
            Item::User {
                first: 7,
                text: "next".into()
            },
            Item::User {
                first: 8,
                text: "again".into()
            },
        ]
    );
}

/// A message's images and the files that end it are said on a line before its words, by
/// their names; the fences a model reads never show.
#[test]
fn files_and_images_are_said_before_the_words() {
    let mut with_image = root(0, Kind::User, "look\n\n", true);
    with_image.images = vec![[0; 16]];
    let roots: BTreeMap<u64, Root> = [
        with_image,
        root(1, Kind::User, "notes.md:\n```\na\n```", false),
        root(2, Kind::User, "src/a.rs:3:\n```\nb\n```", false),
    ]
    .into_iter()
    .map(|r| (r.i, r))
    .collect();
    let texts: Vec<String> = items(&roots)
        .into_iter()
        .map(|i| match i {
            Item::User { text, .. } => text,
            _ => String::new(),
        })
        .collect();
    assert_eq!(
        texts,
        vec![
            format!("[{}] [notes.md]\nlook", texts::image()),
            "[src/a.rs:3]".to_string()
        ]
    );
}

#[test]
fn one_row_per_family_showing_the_latest() {
    let list = vec![
        meta("a", 1, None),
        meta("b", 2, None),
        meta("a2", 3, Some(("a", 4))),
    ];
    let f = families(&list);
    assert_eq!(f.len(), 2);
    assert_eq!(f[0].latest.id, "a2");
    assert_eq!(f[0].members, vec!["a2", "a"]);
    assert_eq!(f[1].root, "b");
}

/// The list is the engine's sections: the pinned first, the latest pinned on top; the
/// inactive ones in their folded section, shown once it is open; a pinned one is never put
/// away; a conversation in a folder goes under its project.
#[test]
fn the_list_takes_the_sections() {
    let day = 86_400_000;
    let now = 100 * day;
    let mut list = vec![
        meta("new", now - day, None),
        meta("old", now - 30 * day, None),
        meta("pin-a", now - 2 * day, None),
        meta("pin-old", now - 60 * day, None),
    ];
    list[2].pinned = Some(5);
    list[3].pinned = Some(9);
    let ids = |rows: &[Listed]| -> Vec<String> {
        rows.iter()
            .map(|r| match r {
                Listed::Family(f) => f.latest.id.clone(),
                Listed::Section {
                    section,
                    count,
                    open,
                } => format!("{section:?} {count} {open}"),
                Listed::Project { name, count, .. } => format!("project {name} {count}"),
                Listed::More { hidden, .. } => format!("more {hidden}"),
            })
            .collect()
    };
    let projects = Projects::default();
    let laid = |list: &[Meta], days, open: &HashMap<Section, bool>| {
        let fams = families(list);
        let keys = projects_of(&fams, &projects);
        let placed: Vec<Placed> = fams
            .iter()
            .zip(&keys)
            .map(|(f, k)| Placed {
                project: k.as_deref(),
                pinned: f.pinned,
                updated: f.latest.updated,
                ..Placed::default()
            })
            .collect();
        let layout = Layout {
            projects: &projects,
            grouping: Grouping::Projects,
            days,
            now,
            open,
            more: &Default::default(),
        };
        listed(fams, &placed, &layout)
    };
    let shut = HashMap::new();
    assert_eq!(
        ids(&laid(&list, 7, &shut)),
        [
            "Pinned 2 true",
            "pin-old",
            "pin-a",
            "new",
            "Settled 1 false"
        ]
    );
    let open = HashMap::from([(Section::Settled, true)]);
    assert_eq!(
        ids(&laid(&list, 7, &open)),
        [
            "Pinned 2 true",
            "pin-old",
            "pin-a",
            "new",
            "Settled 1 true",
            "old"
        ]
    );
    // Never put away: no section.
    assert_eq!(laid(&list, 0, &shut).len(), 5);
    list[0].folders = vec!["/work/app".into()];
    assert_eq!(
        ids(&laid(&list, 7, &shut)),
        [
            "Pinned 2 true",
            "pin-old",
            "pin-a",
            "Projects 1 true",
            "project app 1",
            "new",
            "Settled 1 false"
        ]
    );
}

#[test]
fn date_groups() {
    let today = chrono::Local::now().date_naive();
    let now = chrono::Local::now().timestamp_millis();
    let day = 86_400_000;
    assert_eq!(group(now, today), texts::today_group());
    assert_eq!(group(now - 3 * day, today), texts::week_group());
    assert_eq!(group(now - 90 * day, today), texts::older_group());
}
