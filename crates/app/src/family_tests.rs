use super::*;
use alpaa_engine::conversations::Parent;
use alpaa_engine::subchats::track::Tracks;

fn meta(id: &str, created: i64, parent: Option<(&str, u64)>) -> Meta {
    Meta {
        id: id.into(),
        title: id.into(),
        created,
        updated: created,
        pick: None,
        parent: parent.map(|(id, at)| Parent { id: id.into(), at }),
        trashed: None,
        draft: String::new(),
        edit: None,
        files: Vec::new(),
        queue: Vec::new(),
        folders: Vec::new(),
        src: None,
        marks: Vec::new(),
        pinned: None,
        snoozed: None,
        settled: false,
        back: None,
        mode: None,
        python_only: false,
        sessions: Default::default(),
        review: None,
        web: None,
        unreleased: false,
        to_project: false,
        by_hand: false,
        sending: Vec::new(),
        profile: None,
        goal: None,
        launched_by: None,
        reviewer: false,
        copy: None,
        answer_to: Vec::new(),
        run: None,
        mail: Vec::new(),
        ran: Vec::new(),
        wakes: Vec::new(),
        prompt: 0,
        questions: Vec::new(),
        auto_answers: None,
        subagents: None,
        ended: false,
        room: None,
        carries_on: None,
        forked: None,
        plan: None,
        came_back: None,
        background: Vec::new(),
        background_tools: false,
        late_tools: 0,
        titled: None,
        known_as: Vec::new(),
    }
}

#[test]
fn one_row_per_family_showing_the_latest() {
    let list = vec![
        meta("a", 1, None),
        meta("b", 2, None),
        meta("a2", 3, Some(("a", 4))),
        meta("a3", 4, Some(("a2", 6))),
    ];
    let f = families(&list);
    assert_eq!(f.len(), 2);
    assert_eq!(f[0].root, "a");
    assert_eq!(f[0].latest.id, "a3");
    assert_eq!(f[0].members, vec!["a3", "a2", "a"]);
    assert_eq!(f[1].root, "b");
}

#[test]
fn trashed_members_leave_the_family() {
    let mut list = vec![meta("a", 1, None), meta("a2", 2, Some(("a", 0)))];
    list[1].trashed = Some(5);
    let f = families(&list);
    assert_eq!(f[0].members, vec!["a"]);
    list[0].trashed = Some(5);
    assert!(families(&list).is_empty());
}

#[test]
fn versions_of_an_edited_message() {
    // a: messages 0..10. b edits message 4 of a; c edits message 4 of b; d edits message 8
    // of c; e edits message 2 of a.
    let list = vec![
        meta("a", 1, None),
        meta("b", 2, Some(("a", 4))),
        meta("c", 3, Some(("b", 4))),
        meta("d", 4, Some(("c", 8))),
        meta("e", 5, Some(("a", 2))),
    ];
    let forks = Forks::new(&list);
    let v = |cur: &str, k: u64| forks.versions(cur, k);
    assert_eq!(
        v("a", 4),
        Some((0, vec!["a".into(), "b".into(), "c".into()]))
    );
    assert_eq!(
        v("b", 4),
        Some((1, vec!["a".into(), "b".into(), "c".into()]))
    );
    // d sees message 4 through c.
    assert_eq!(
        v("d", 4),
        Some((2, vec!["a".into(), "b".into(), "c".into()]))
    );
    assert_eq!(v("d", 8), Some((1, vec!["c".into(), "d".into()])));
    assert_eq!(v("a", 2), Some((0, vec!["a".into(), "e".into()])));
    // A conversation that holds message 4 of another (forked after it) is forked at 4:
    // that fork is a version of the message it holds.
    let inherited = vec![
        meta("p", 1, None),
        meta("q", 2, Some(("p", 8))),
        meta("r", 3, Some(("q", 4))),
    ];
    let forks = Forks::new(&inherited);
    assert_eq!(
        forks.versions("r", 4),
        Some((1, vec!["p".into(), "r".into()]))
    );
    assert_eq!(
        forks.versions("q", 4),
        Some((0, vec!["p".into(), "r".into()]))
    );
    let forks = Forks::new(&list);
    let v = |cur: &str, k: u64| forks.versions(cur, k);
    // A message nobody edited has one version.
    assert_eq!(v("c", 6), None);
    assert_eq!(v("e", 4), None);
}

#[test]
fn chosen_branch_is_never_hijacked_by_a_siblings_unseen_mark_or_newer_update() {
    // Parent "a" later gets a newer updated timestamp (e.g. a background wake) while the user
    // has been working in branch "b".
    let mut a = meta("a", 1, None);
    a.updated = 200;
    let mut b = meta("b", 2, Some(("a", 4)));
    b.updated = 100;
    let list = [a, b];
    let f = &families(&list)[0];
    let tracks = Tracks::new(&list);
    let (refs, _) = split_with_tracks(&list, &tracks, |id| list.iter().find(|m| m.id == id));
    let f_ref = &refs[0];
    assert_eq!(f.latest.id, "a", "a has the newer timestamp");
    let a_id = "a".to_string();
    // User switched to another chat, "a" finished unseen and is newer: chosen "b" still wins.
    assert_eq!(
        pick_member(
            f,
            Some("other"),
            |_| false,
            Some("b"),
            |_| false,
            Some(&a_id)
        ),
        "b"
    );
    assert_eq!(
        pick_member_ref(
            f_ref,
            Some("other"),
            |_| false,
            Some("b"),
            |_| false,
            Some("a")
        ),
        "b"
    );
    // Active pane beats everything.
    assert_eq!(
        pick_member(
            f,
            Some("a"),
            |m| m == "b",
            Some("b"),
            |_| false,
            Some(&a_id)
        ),
        "a"
    );
    assert_eq!(
        pick_member_ref(
            f_ref,
            Some("a"),
            |m| m == "b",
            Some("b"),
            |_| false,
            Some("a")
        ),
        "a"
    );
    // Another open pane beats remembered branch and unseen mark.
    assert_eq!(
        pick_member(
            f,
            Some("other"),
            |m| m == "b",
            Some("a"),
            |_| false,
            Some(&a_id)
        ),
        "b"
    );
    assert_eq!(
        pick_member_ref(
            f_ref,
            Some("other"),
            |m| m == "b",
            Some("a"),
            |_| false,
            Some("a")
        ),
        "b"
    );
    // Untouched family: a working branch wins before a sibling's unseen mark.
    assert_eq!(
        pick_member(f, Some("other"), |_| false, None, |m| m == "b", Some(&a_id)),
        "b"
    );
    assert_eq!(
        pick_member_ref(
            f_ref,
            Some("other"),
            |_| false,
            None,
            |m| m == "b",
            Some("a")
        ),
        "b"
    );
    // Untouched idle family: unseen mark wins over latest.
    let b_id = "b".to_string();
    assert_eq!(
        pick_member(f, Some("other"), |_| false, None, |_| false, Some(&b_id)),
        "b"
    );
    assert_eq!(
        pick_member_ref(f_ref, Some("other"), |_| false, None, |_| false, Some("b")),
        "b"
    );
    // A trashed chosen branch (absent from `f.members`) falls back cleanly.
    assert_eq!(
        pick_member(f, Some("other"), |_| false, Some("gone"), |_| false, None),
        "a"
    );
    assert_eq!(
        pick_member_ref(
            f_ref,
            Some("other"),
            |_| false,
            Some("gone"),
            |_| false,
            None
        ),
        "a"
    );
}

#[test]
fn forks_and_split_stay_sparse_and_exact_at_thousands_of_conversations() {
    // Mirrors a real large archive: thousands of settled sub-conversations with only a few forks.
    let mut list = Vec::with_capacity(4_006);
    let root = meta("root", 1, None);
    list.push(root);
    for i in 0..4_000 {
        let mut m = meta(&format!("c-{i}"), 10 + i, None);
        m.launched_by = Some("root".into());
        m.settled = i < 3_980;
        list.push(m);
    }
    list.push(meta("fork-root", 5_000, None));
    list.push(meta("fork-1", 5_001, Some(("fork-root", 2))));
    list.push(meta("fork-2", 5_002, Some(("fork-1", 2))));

    let forks = Forks::new(&list);
    // Only the forked family enters `nodes` (3 entries, not 4,004).
    assert_eq!(forks.nodes.len(), 3);
    assert_eq!(
        forks.versions("fork-1", 2),
        Some((
            1,
            vec!["fork-root".into(), "fork-1".into(), "fork-2".into()]
        ))
    );
    assert_eq!(forks.versions("c-0", 2), None);

    let tracks = Tracks::new(&list);
    let by_id: HashMap<&str, &Meta> = list.iter().map(|m| (m.id.as_str(), m)).collect();
    let (top, attached) = split_with_tracks(&list, &tracks, |id| by_id.get(id).copied());
    // 1 root + 3,980 settled (not attached) + 1 fork family = 3,982 top-level, 20 active attached.
    assert_eq!(top.len(), 3_982);
    assert_eq!(attached.len(), 20);
    assert_eq!(top[0].root, "fork-root");
    assert_eq!(
        top[0].members.as_slice(),
        &["fork-2", "fork-1", "fork-root"]
    );
}
