use alpaa_engine::conversations::{Meta, Parent, fresh};
use alpaa_engine::fresh as engine_fresh;
use alpaa_engine::subchats::track::{self, Tracks};

use super::*;

fn meta(id: &str, created: i64, updated: i64) -> Meta {
    let mut m = fresh(id.into(), None, None, id.into(), Vec::new());
    m.created = created;
    m.updated = updated;
    m
}

#[test]
fn matches_engine_lookups_across_branches_fresh_starts_and_tracks() {
    let root = meta("root", 10, 10);
    let mut root_branch = meta("root-b", 30, 35);
    root_branch.parent = Some(Parent {
        id: "root".into(),
        at: 2,
    });
    let mut old_child = meta("child-old", 20, 25);
    old_child.launched_by = Some("root".into());
    // Started after root_branch was cut: belongs to root, not root_branch.
    let mut late_child = meta("child-late", 40, 45);
    late_child.launched_by = Some("root".into());
    // Settled child is ignored by track::children and Tracks::below.
    let mut settled_child = meta("child-settled", 15, 15);
    settled_child.launched_by = Some("root".into());
    settled_child.settled = true;
    // Self-launched conversation must not report itself as its launcher or attached.
    let mut self_launched = meta("self-loop", 12, 12);
    self_launched.launched_by = Some("self-loop".into());
    // Branch of old_child through a trashed intermediate branch.
    let mut mid_trashed = meta("mid-trash", 21, 21);
    mid_trashed.parent = Some(Parent {
        id: "child-old".into(),
        at: 1,
    });
    mid_trashed.trashed = Some(99);
    let mut live_branch = meta("child-old-live", 22, 50);
    live_branch.parent = Some(Parent {
        id: "mid-trash".into(),
        at: 2,
    });
    // Grandchild launched from the live branch of old_child.
    let mut grandchild = meta("grand", 25, 25);
    grandchild.launched_by = Some("child-old-live".into());
    // Fresh-start continuations: equal-created tie must match `max_by_key` (last wins), and a
    // trashed newer one must be ignored.
    let mut next1 = meta("next-1", 60, 60);
    next1.carries_on = Some("root".into());
    let mut next2 = meta("next-2", 70, 70);
    next2.carries_on = Some("root".into());
    let mut next2_tie = meta("next-2-tie", 70, 70);
    next2_tie.carries_on = Some("root".into());
    let mut next_trashed = meta("next-trash", 80, 80);
    next_trashed.carries_on = Some("root".into());
    next_trashed.trashed = Some(100);

    let list = vec![
        root,
        root_branch,
        old_child,
        late_child,
        settled_child,
        self_launched,
        mid_trashed,
        live_branch,
        grandchild,
        next1,
        next2,
        next2_tie,
        next_trashed,
    ];
    let index = ListIndex::from_list(&list);
    let tracks = Tracks::new(&list);
    let all_families = crate::family::families(&list);
    let below_grand = tracks.below(&list, |m| m.id == "grand");
    let below_settled = tracks.below(&list, |m| m.id == "child-settled");

    assert_eq!(index.root_of(&list, "root-b"), Some("root"));
    assert_eq!(index.root_of(&list, "child-old-live"), Some("child-old"));
    assert_eq!(index.root_of(&list, "missing"), None);
    assert_eq!(index.launcher(&list, "self-loop"), None);
    assert_eq!(index.top_of(&list, "self-loop"), None);
    assert_eq!(
        index.next_fresh(&list, "root").map(|m| m.id.as_str()),
        Some("next-2-tie")
    );

    for m in &list {
        assert_eq!(
            index.top_of(&list, &m.id),
            tracks.attached(&m.id).then(|| tracks.top(&m.id)),
            "top_of mismatch for {}",
            m.id
        );
        assert_eq!(
            index.family_of(&list, &m.id),
            all_families
                .iter()
                .find(|f| f.members.contains(&m.id))
                .cloned(),
            "family_of mismatch for {}",
            m.id
        );
        assert_eq!(
            index
                .launcher(&list, &m.id)
                .map(|(r, b)| (r.id.as_str(), b.id.as_str())),
            track::launcher(&list, &m.id).map(|(r, b)| (r.id.as_str(), b.id.as_str())),
            "launcher mismatch for {}",
            m.id
        );
        assert_eq!(
            index.next_fresh(&list, &m.id).map(|n| n.id.as_str()),
            engine_fresh::next_of(&list, &m.id).map(|n| n.id.as_str()),
            "next_fresh mismatch for {}",
            m.id
        );
        let got_kids: Vec<(&str, &str, usize)> = index
            .track_children(&list, &m.id)
            .into_iter()
            .map(|c| (c.root.id.as_str(), c.latest.id.as_str(), c.members.len()))
            .collect();
        let exp_kids: Vec<(&str, &str, usize)> = track::children(&list, &m.id)
            .into_iter()
            .map(|c| (c.root.id.as_str(), c.latest.id.as_str(), c.members.len()))
            .collect();
        assert_eq!(got_kids, exp_kids, "children mismatch for {}", m.id);
        assert_eq!(
            index.has_track_descendant(&list, m, |d| d.id == "grand"),
            below_grand.contains(m.id.as_str()),
            "below(grand) mismatch for {}",
            m.id
        );
        assert_eq!(
            index.has_track_descendant(&list, m, |d| d.id == "child-settled"),
            below_settled.contains(m.id.as_str()),
            "below(settled) mismatch for {}",
            m.id
        );
    }
}

#[test]
fn root_of_follows_branch_chain_and_stops_on_cycles() {
    let mut a = meta("a", 1, 1);
    let mut b = meta("b", 2, 2);
    b.parent = Some(Parent {
        id: "a".into(),
        at: 1,
    });
    let mut c = meta("c", 3, 3);
    c.parent = Some(Parent {
        id: "b".into(),
        at: 2,
    });
    let full = vec![a.clone(), b.clone(), c.clone()];
    let idx = ListIndex::from_list(&full);
    assert_eq!(idx.root_of(&full, "c"), Some("a"));
    assert_eq!(idx.root_of(&full, "missing"), None);
    // Missing parent stops at the topmost present ancestor.
    let partial = vec![b.clone(), c.clone()];
    let partial_idx = ListIndex::from_list(&partial);
    assert_eq!(partial_idx.root_of(&partial, "c"), Some("b"));
    // Cycle in a damaged index terminates.
    a.parent = Some(Parent {
        id: "c".into(),
        at: 0,
    });
    let cycle = vec![a, b, c];
    let cycle_idx = ListIndex::from_list(&cycle);
    assert!(cycle_idx.root_of(&cycle, "c").is_some());
}

#[test]
fn apply_delta_updates_in_place_without_rebuild_and_rebuilds_on_structural_change() {
    let mut list = vec![meta("b", 2, 20), meta("a", 1, 10)];
    let mut idx = ListIndex::from_list(&list);

    // Non-structural edit (title/draft with identical `updated`): O(1) in place, zero rebuild.
    let mut edited = list[1].clone();
    edited.title = "renamed".into();
    assert!(!idx.apply_delta(&mut list, vec![edited], Vec::new()));
    assert_eq!(
        idx.get(&list, "a").map(|m| m.title.as_str()),
        Some("renamed")
    );
    assert_eq!(list[0].id, "b");
    assert_eq!(list[1].id, "a");

    // Bumping `updated` re-orders the slice and rebuilds indices accurately.
    let mut bumped = list[1].clone();
    bumped.updated = 30;
    assert!(idx.apply_delta(&mut list, vec![bumped], Vec::new()));
    assert_eq!(list[0].id, "a");
    assert_eq!(list[1].id, "b");
    assert_eq!(idx.index_of("a"), Some(0));
    assert_eq!(idx.index_of("b"), Some(1));

    // Inserting a child and removing an old conversation keeps indices exact.
    let mut child = meta("c", 3, 25);
    child.launched_by = Some("a".into());
    assert!(idx.apply_delta(&mut list, vec![child], vec!["b".into()]));
    assert_eq!(list.len(), 2);
    assert_eq!(idx.get(&list, "b"), None);
    assert_eq!(idx.top_of(&list, "c"), Some("a"));
    assert_eq!(idx.track_children(&list, "a").len(), 1);
}
