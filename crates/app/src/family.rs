//! Branches, as the user sees them (AGENTS.md §3, docs/MEMORY.md §8): editing or regenerating a
//! message makes a new conversation that forks the old one there. The list shows one row per
//! family of branches, and the edited message offers its versions, "‹ 2/3 ›".

use std::collections::{HashMap, HashSet, VecDeque};

use alpaa_engine::conversations::Meta;

/// The branches that grew from one conversation.
#[derive(Clone, Debug, PartialEq)]
pub struct Family {
    /// The conversation they all come from.
    pub root: String,
    /// Members not in the trash, most recently updated first.
    pub members: Vec<String>,
    /// The most recently updated member: what the row shows and opens.
    pub latest: Meta,
    /// When its root was pinned (None: not pinned).
    pub pinned: Option<i64>,
    /// When its root was made (ms since the epoch); its oldest member's, if the root is gone.
    pub created: i64,
}

/// The conversations by family, most recently updated first. A family whose members are all in
/// the trash is not shown.
pub fn families(list: &[Meta]) -> Vec<Family> {
    grouped(list, false)
}

/// Attached families for the sidebar tree, grouped just like its top-level rows.
pub fn track_families(list: &[Meta]) -> Vec<Family> {
    grouped(list, true)
}

fn grouped(list: &[Meta], attached: bool) -> Vec<Family> {
    // Borrowed index: each branch finds its ancestors without rescanning the snapshot.
    let by_id: HashMap<&str, &Meta> = list.iter().map(|m| (m.id.as_str(), m)).collect();
    let root_of = |m: &Meta| -> String {
        let mut at = m;
        // A parent that no longer exists ends the walk; the bound guards against a cycle in a
        // damaged index.
        for _ in 0..list.len() {
            match at.parent.as_ref().and_then(|p| by_id.get(p.id.as_str())) {
                Some(p) => at = p,
                None => break,
            }
        }
        // Owned: this id becomes the family's key after the snapshot borrow ends.
        at.id.clone()
    };
    // Owned result and grouping index, built once per list change rather than per drawn row.
    let mut out: Vec<Family> = Vec::new();
    let mut index: HashMap<String, usize> = HashMap::new();
    // A conversation another one started lives in its track until the user detaches it.
    let tracks = alpaa_engine::subchats::track::Tracks::new(list);
    // Borrowed sortable view: the shared snapshot itself keeps its order.
    let mut sorted: Vec<&Meta> = list
        .iter()
        .filter(|m| m.trashed.is_none() && tracks.attached(&m.id) == attached)
        .collect();
    sorted.sort_by(|a, b| b.updated.cmp(&a.updated).then_with(|| b.id.cmp(&a.id)));
    for m in sorted {
        let root = root_of(m);
        // Owned ids and latest meta survive the snapshot in the virtualized list's family.
        // Existing families append only an id; their latest record is already the first one.
        match index.get(&root) {
            Some(&k) => {
                out[k].members.push(m.id.clone());
                // A root gone: the family dates from its oldest member.
                out[k].created = out[k].created.min(m.created);
            }
            None => {
                index.insert(root.clone(), out.len());
                let root_meta = by_id.get(root.as_str());
                let pinned = root_meta.and_then(|r| r.pinned);
                let created = root_meta.map_or(m.created, |r| r.created);
                out.push(Family {
                    root,
                    members: vec![m.id.clone()],
                    latest: m.clone(),
                    pinned,
                    created,
                });
            }
        }
    }
    out
}

/// The topmost existing ancestor of `id` in `list` through its branch chain (bounded against a
/// cycle in a damaged index). Returns `None` when `id` is not in `list`.
pub fn root_of<'a>(list: &'a [Meta], id: &str) -> Option<&'a str> {
    let mut at = list.iter().find(|m| m.id == id)?;
    for _ in 0..list.len() {
        match at
            .parent
            .as_ref()
            .and_then(|p| list.iter().find(|m| m.id == p.id))
        {
            Some(p) => at = p,
            None => break,
        }
    }
    Some(at.id.as_str())
}

/// Which branch of `family` a list row represents and opens:
/// 1. The branch shown in the active pane (`current`), if any.
/// 2. A branch shown in another pane (`shown`), if any.
/// 3. The branch the user last chose in this family (`chosen`), if still live.
/// 4. When none was chosen yet in this run: a branch currently at work, else the most telling
///    unseen mark (`unseen`), else the most recently updated branch (`family.latest`).
pub fn pick_member<'a>(
    family: &'a Family,
    current: Option<&str>,
    shown: impl Fn(&str) -> bool,
    chosen: Option<&str>,
    at_work: impl Fn(&str) -> bool,
    unseen: Option<&'a String>,
) -> &'a String {
    if let Some(cur) = current
        && let Some(m) = family.members.iter().find(|m| m.as_str() == cur)
    {
        return m;
    }
    if let Some(m) = family.members.iter().find(|m| shown(m)) {
        return m;
    }
    if let Some(c) = chosen
        && let Some(m) = family.members.iter().find(|m| m.as_str() == c)
    {
        return m;
    }
    if let Some(m) = family.members.iter().find(|m| at_work(m)) {
        return m;
    }
    if let Some(m) = unseen
        && let Some(found) = family.members.iter().find(|x| *x == m)
    {
        return found;
    }
    &family.latest.id
}

/// The forks of every conversation, indexed once per list change: the versions of a message are
/// then found in a few steps, whatever the number of conversations (AGENTS.md §8).
#[derive(Default)]
pub struct Forks {
    nodes: HashMap<String, Node>,
    /// The conversations forked at message `k` of a conversation, by its id and `k`.
    children: HashMap<String, HashMap<u64, Vec<String>>>,
    /// The messages some conversation forks at: no other message has versions.
    ats: HashSet<u64>,
}

struct Node {
    parent: Option<(String, u64)>,
    created: i64,
    trashed: bool,
}

impl Forks {
    pub fn new(list: &[Meta]) -> Forks {
        let mut forks = Forks::default();
        for m in list {
            if let Some(p) = &m.parent {
                forks
                    .children
                    .entry(p.id.clone())
                    .or_default()
                    .entry(p.at)
                    .or_default()
                    .push(m.id.clone());
                forks.ats.insert(p.at);
            }
            forks.nodes.insert(
                m.id.clone(),
                Node {
                    parent: m.parent.as_ref().map(|p| (p.id.clone(), p.at)),
                    created: m.created,
                    trashed: m.trashed.is_some(),
                },
            );
        }
        forks
    }

    /// The versions of message `k` as conversation `current` shows it: the conversations that
    /// each hold a different message there, oldest first, and which one `current` sees. None
    /// when there is only one.
    pub fn versions(&self, current: &str, k: u64) -> Option<(usize, Vec<String>)> {
        if !self.ats.contains(&k) {
            return None;
        }
        // The conversation where message k was first written: up the forks made at or after it.
        let (mut base, _) = self.nodes.get_key_value(current)?;
        for _ in 0..self.nodes.len() {
            let up = self.nodes[base.as_str()]
                .parent
                .as_ref()
                .filter(|(_, at)| k <= *at)
                .and_then(|(p, _)| self.nodes.get_key_value(p.as_str()));
            match up {
                Some((p, _)) => base = p,
                None => break,
            }
        }
        // Down from it: a conversation forked at exactly k holds a version of its own; one
        // forked after k holds the version of the one it forks, and its own forks at k are
        // versions too (forks before k hold another message k altogether). Each once: a damaged
        // index with a cycle ends as well.
        let mut versions = vec![base.as_str()];
        let mut seen: HashSet<&str> = HashSet::from([base.as_str()]);
        let mut queue = VecDeque::from([(base.as_str(), 0)]);
        let mut shown = None;
        while let Some((node, version)) = queue.pop_front() {
            if node == current {
                shown = Some(version);
            }
            let forks = self.children.get(node).into_iter().flatten();
            for (&at, kids) in forks.filter(|(at, _)| **at >= k) {
                for kid in kids {
                    if !seen.insert(kid.as_str()) {
                        continue;
                    }
                    let held = if at == k {
                        versions.push(kid.as_str());
                        versions.len() - 1
                    } else {
                        version
                    };
                    queue.push_back((kid.as_str(), held));
                }
            }
        }
        let shown = shown?;
        // Versions in the trash are gone from the list, unless it is the one shown.
        let trashed = |id: &str| self.nodes.get(id).is_none_or(|n| n.trashed);
        let mut kept: Vec<(usize, &str)> = versions
            .into_iter()
            .enumerate()
            .filter(|(v, id)| *v == shown || !trashed(id))
            .collect();
        if kept.len() < 2 {
            return None;
        }
        let created = |id: &str| self.nodes.get(id).map_or(0, |n| n.created);
        kept.sort_by(|(_, a), (_, b)| created(a).cmp(&created(b)).then_with(|| a.cmp(b)));
        let at = kept.iter().position(|(v, _)| *v == shown)?;
        Some((at, kept.into_iter().map(|(_, id)| id.to_string()).collect()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alpaa_engine::conversations::Parent;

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
            smart: Default::default(),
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
            plan: None,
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
    fn root_of_follows_branch_chain_and_stops_on_cycles() {
        let mut a = meta("a", 1, None);
        let b = meta("b", 2, Some(("a", 1)));
        let c = meta("c", 3, Some(("b", 2)));
        assert_eq!(root_of(&[a.clone(), b.clone(), c.clone()], "c"), Some("a"));
        assert_eq!(root_of(&[a.clone(), b.clone(), c.clone()], "missing"), None);
        // Missing parent stops at the topmost present ancestor.
        assert_eq!(root_of(&[b.clone(), c.clone()], "c"), Some("b"));
        // Cycle in a damaged index terminates.
        a.parent = Some(Parent {
            id: "c".into(),
            at: 0,
        });
        assert!(root_of(&[a, b, c], "c").is_some());
    }

    #[test]
    fn chosen_branch_is_never_hijacked_by_a_siblings_unseen_mark_or_newer_update() {
        // Parent "a" later gets a newer updated timestamp (e.g. a background wake) while the user
        // has been working in branch "b".
        let mut a = meta("a", 1, None);
        a.updated = 200;
        let mut b = meta("b", 2, Some(("a", 4)));
        b.updated = 100;
        let f = &families(&[a, b])[0];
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
        // Untouched family: a working branch wins before a sibling's unseen mark.
        assert_eq!(
            pick_member(f, Some("other"), |_| false, None, |m| m == "b", Some(&a_id)),
            "b"
        );
        // Untouched idle family: unseen mark wins over latest.
        let b_id = "b".to_string();
        assert_eq!(
            pick_member(f, Some("other"), |_| false, None, |_| false, Some(&b_id)),
            "b"
        );
        // A trashed chosen branch (absent from `f.members`) falls back cleanly.
        assert_eq!(
            pick_member(f, Some("other"), |_| false, Some("gone"), |_| false, None),
            "a"
        );
    }
}
