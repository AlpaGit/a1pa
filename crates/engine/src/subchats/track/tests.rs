use super::*;

fn meta(id: &str, updated: i64, launched_by: Option<&str>, branch_of: Option<&str>) -> Meta {
    let mut m: Meta = serde_json::from_value(serde_json::json!({
        "id": id, "created": updated, "updated": updated,
    }))
    .expect("a meta");
    m.launched_by = launched_by.map(str::to_string);
    m.parent = branch_of.map(|p| crate::conversations::Parent {
        id: p.to_string(),
        at: 2,
    });
    m
}

/// P started K and T; K started G; K was branched into K2; P was branched into P2.
fn family() -> Vec<Meta> {
    vec![
        meta("p", 1, None, None),
        meta("p2", 9, None, Some("p")),
        meta("k", 2, Some("p"), None),
        meta("k2", 5, None, Some("k")),
        meta("t", 3, Some("p"), None),
        meta("g", 4, Some("k"), None),
    ]
}

#[test]
fn a_track_holds_one_row_per_child_family_and_follows_its_parents_branches() {
    let list = family();
    let kids = children(&list, "p");
    let rows: Vec<(&str, &str, usize)> = kids
        .iter()
        .map(|c| (c.root.id.as_str(), c.latest.id.as_str(), c.members.len()))
        .collect();
    assert_eq!(rows, [("k", "k2", 2), ("t", "t", 1)]);
    // A branch of the parent shares the children started before it was cut: they show in its
    // track too; one started after is the parent's alone.
    assert_eq!(children(&list, "p2").len(), 2);
    let mut later = family();
    later.push(meta("late", 10, Some("p"), None));
    assert_eq!(children(&later, "p2").len(), 2);
    assert_eq!(children(&later, "p").len(), 3);
    // Below the parent, at any depth, branches included: what stops and goes to the trash with it.
    let mut below: Vec<&str> = tree(&list, "p", |_| true)
        .iter()
        .map(|m| m.id.as_str())
        .collect();
    below.sort_unstable();
    assert_eq!(below, ["g", "k", "k2", "t"]);
    // A grandchild is in its own parent's track, not its grandparent's.
    let k: Vec<&str> = children(&list, "k2")
        .iter()
        .map(|c| c.root.id.as_str())
        .collect();
    assert_eq!(k, ["g"]);
    let mut gone = family();
    gone[4].settled = true;
    gone[2].trashed = Some(1);
    assert!(children(&gone, "p").is_empty());
}

#[test]
fn what_calls_in_a_grandchild_or_a_childs_branch_rises_to_the_list() {
    let list = family();
    let tracks = Tracks::new(&list);
    for id in ["k", "k2", "t", "g"] {
        assert!(tracks.attached(id), "{id}");
        assert_eq!(tracks.top(id), "p", "{id}");
    }
    assert!(!tracks.attached("p") && !tracks.attached("p2"));
    let risen = |calling: &[&str]| -> Vec<&str> {
        let mut v: Vec<&str> = tracks
            .risen(&list, |m| calling.contains(&m.id.as_str()))
            .into_iter()
            .collect();
        v.sort_unstable();
        v
    };
    assert_eq!(risen(&["g"]), ["p"]);
    assert_eq!(risen(&["k2"]), ["p"]);
    assert!(risen(&["p2"]).is_empty());
    // The grandchild's call marks each one above it: the child's row leads to it.
    let mut below: Vec<&str> = tracks.below(&list, |m| m.id == "g").into_iter().collect();
    below.sort_unstable();
    assert_eq!(below, ["k", "p"]);
    // A parent in the trash leaves its children in the list; a tidied child is in the list too,
    // and what it started rises to it.
    let mut list = family();
    list[0].trashed = Some(1);
    list[2].settled = true;
    let tracks = Tracks::new(&list);
    assert!(!tracks.attached("k") && !tracks.attached("t") && !tracks.attached("k2"));
    assert_eq!(tracks.top("g"), "k");
}

#[test]
fn one_rule_says_what_a_child_does_and_its_family_shows_the_most_pressing() {
    let f = |asks, blocked, working, failed| {
        state(Facts {
            asks,
            blocked,
            working,
            failed,
        })
    };
    assert_eq!(f(true, true, true, true), State::Waiting);
    assert_eq!(f(false, true, true, true), State::Blocked);
    assert_eq!(f(false, false, true, true), State::Working);
    assert_eq!(f(false, false, false, true), State::Failed);
    assert_eq!(f(false, false, false, false), State::AtRest);
    // Work in one branch says more than an old failure in another.
    assert_eq!(
        most([State::AtRest, State::Failed, State::Working]),
        State::Working
    );
    assert_eq!(most([State::AtRest, State::Failed]), State::Failed);
    assert_eq!(
        line(&[State::Working, State::Blocked, State::Waiting]).as_deref(),
        Some("1 working, 2 wait")
    );
    assert_eq!(
        line(&[State::AtRest, State::AtRest, State::AtRest]).as_deref(),
        Some("3 sub-conversations")
    );
    assert_eq!(State::Blocked.words(), "waits");
}

#[test]
fn both_languages_carry_the_same_placeholders() {
    fn holes(s: &str) -> Vec<&str> {
        let mut v: Vec<&str> = s
            .split('{')
            .skip(1)
            .filter_map(|p| p.split_once('}').map(|(h, _)| h))
            .collect();
        v.sort_unstable();
        v
    }
    for (name, fr, en) in super::WORDS {
        assert!(!fr.trim().is_empty() && !en.trim().is_empty(), "{name}");
        assert_eq!(holes(fr), holes(en), "{name}: placeholders differ");
    }
}

/// A conversation started by `parent`, at rest.
fn started_by(engine: &Engine, parent: &str) -> String {
    let id = engine.create().id;
    engine
        .inner
        .convs
        .lock()
        .update(&id, |m| m.launched_by = Some(parent.to_string()));
    id
}

fn meta_of(engine: &Engine, id: &str) -> Meta {
    engine
        .conversations()
        .into_iter()
        .find(|m| m.id == id)
        .expect("the conversation is listed")
}

/// Redo of a trash takes again the children that went with it, and no other: one started
/// since, or kept then by its pane (closed since), stays out of the trash.
#[tokio::test]
async fn a_trash_done_again_takes_the_same_children_and_no_other() {
    crate::tests_without_disk_flush();
    let dir = tempfile::tempdir().unwrap();
    let engine = crate::plans::tests::engine(dir.path());
    engine.tests_without_search_index();
    let parent = engine.create().id;
    let went = started_by(&engine, &parent);
    let shown = started_by(&engine, &parent);
    engine.keep_panes(Some(crate::panes::Layout(
        vec![parent.clone(), shown.clone()],
        0,
        0,
        0,
        false,
    )));
    engine.trash(&parent);
    let with = engine.trashed_with(&parent);
    assert_eq!(with, std::slice::from_ref(&went));
    engine.restore(&parent);
    engine.keep_panes(None);
    let since = started_by(&engine, &parent);
    engine.trash_again(&parent, &with);
    let trashed = |id: &str| meta_of(&engine, id).trashed.is_some();
    assert!(trashed(&parent) && trashed(&went));
    assert!(!trashed(&shown), "kept by its pane then");
    assert!(!trashed(&since), "started since");
    // Undo after it gives back the same set.
    engine.restore(&parent);
    assert!(!trashed(&parent) && !trashed(&went));
    engine.shutdown();
}

/// Redo of a tidy settles the same children the same way as the tidy: a child's own moment
/// back in the list stays, and a child come to rest since stays in the track.
#[tokio::test]
async fn a_tidy_done_again_keeps_what_the_tidy_keeps() {
    crate::tests_without_disk_flush();
    let dir = tempfile::tempdir().unwrap();
    let engine = crate::plans::tests::engine(dir.path());
    engine.tests_without_search_index();
    let parent = engine.create().id;
    let child = started_by(&engine, &parent);
    engine
        .inner
        .convs
        .lock()
        .update(&child, |m| m.back = Some(1_000));
    let ids = engine.tidy(&parent);
    assert_eq!(ids, std::slice::from_ref(&child));
    engine.untidy(&parent, ids.clone());
    let since = started_by(&engine, &parent);
    assert_eq!(engine.retidy(&parent, &ids), std::slice::from_ref(&child));
    let again = meta_of(&engine, &child);
    assert!(again.settled);
    assert_eq!(
        again.back,
        Some(1_000),
        "the tidy keeps it, so does its redo"
    );
    assert!(!meta_of(&engine, &since).settled, "not in the group");
    engine.shutdown();
}
