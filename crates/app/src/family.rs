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

impl Family {
    /// Borrowed view of this owned family so shared layout helpers work on both borrowed and
    /// materialized rows without duplicating logic.
    pub fn borrowed(&self) -> FamilyRef<'_> {
        FamilyRef {
            root: self.root.as_str(),
            members: match self.members.as_slice() {
                [one] => MembersRef::One(one.as_str()),
                // Allocated only when an owned multi-branch family is adapted for a one-off lookup.
                many => MembersRef::Many(many.iter().map(String::as_str).collect()),
            },
            latest: &self.latest,
            pinned: self.pinned,
            created: self.created,
        }
    }
}

/// Members of a borrowed family: avoids a heap allocation for the common single-branch case.
pub enum MembersRef<'a> {
    One(&'a str),
    Many(Vec<&'a str>),
}

impl<'a> MembersRef<'a> {
    pub fn as_slice(&self) -> &[&'a str] {
        match self {
            MembersRef::One(id) => std::slice::from_ref(id),
            MembersRef::Many(ids) => ids.as_slice(),
        }
    }

    pub fn len(&self) -> usize {
        self.as_slice().len()
    }

    pub fn contains(&self, id: &str) -> bool {
        self.as_slice().contains(&id)
    }

    pub fn iter(&self) -> std::slice::Iter<'_, &'a str> {
        self.as_slice().iter()
    }

    fn push(&mut self, id: &'a str) {
        match self {
            MembersRef::One(first) => {
                // Allocated only for families that actually have multiple branches.
                *self = MembersRef::Many(vec![*first, id]);
            }
            MembersRef::Many(ids) => ids.push(id),
        }
    }
}

/// Borrowed view of one family of branches from a list snapshot: lets the sidebar lay out
/// sections and folded groups without cloning metadata for rows that stay hidden.
pub struct FamilyRef<'a> {
    pub root: &'a str,
    /// Members not in the trash, most recently updated first.
    pub members: MembersRef<'a>,
    /// The most recently updated member.
    pub latest: &'a Meta,
    pub pinned: Option<i64>,
    pub created: i64,
}

impl<'a> FamilyRef<'a> {
    /// Materializes an owned `Family` for a row that will actually be shown in the sidebar.
    pub fn to_owned_family(&self) -> Family {
        Family {
            // Owned: the virtualized row keeps its family snapshot past the model borrow.
            root: self.root.to_string(),
            // Owned: member ids outlive the model borrow in the sidebar row.
            members: self.members.iter().map(|m| (*m).to_string()).collect(),
            // Cloned: only for rows emitted into `side_rows`, never for folded sections.
            latest: self.latest.clone(),
            pinned: self.pinned,
            created: self.created,
        }
    }
}

/// The conversations by family, most recently updated first. A family whose members are all in
/// the trash is not shown.
pub fn families(list: &[Meta]) -> Vec<Family> {
    // Borrowed index: each branch finds its ancestors without rescanning the snapshot.
    let by_id: HashMap<&str, &Meta> = list.iter().map(|m| (m.id.as_str(), m)).collect();
    // A conversation another one started lives in its track until the user detaches it.
    let tracks = alpaa_engine::subchats::track::Tracks::new(list);
    let (top, _) = split_with_tracks(list, &tracks, |id| by_id.get(id).copied());
    // Owned result for callers that retain owned families past the snapshot borrow.
    top.iter().map(FamilyRef::to_owned_family).collect()
}

/// Splits non-trashed conversations into `(top_level, attached)` borrowed families in one pass,
/// reusing a caller-built `Tracks` and O(1) `lookup` so thousands of folded conversations incur
/// zero `Meta` clones and zero per-family heap allocations.
pub fn split_with_tracks<'a>(
    list: &'a [Meta],
    tracks: &alpaa_engine::subchats::track::Tracks<'a>,
    lookup: impl Fn(&str) -> Option<&'a Meta>,
) -> (Vec<FamilyRef<'a>>, Vec<FamilyRef<'a>>) {
    // Borrowed parent ids: only conversations referenced as a branch parent (typically a handful)
    // can share a family with another conversation.
    let parent_ids: HashSet<&'a str> = list
        .iter()
        .filter_map(|m| m.parent.as_ref().map(|p| p.id.as_str()))
        .collect();
    // Borrowed sortable pointers: the shared snapshot keeps its own order.
    let mut sorted: Vec<&'a Meta> = list.iter().filter(|m| m.trashed.is_none()).collect();
    sorted.sort_by(|a, b| b.updated.cmp(&a.updated).then_with(|| b.id.cmp(&a.id)));
    // Allocated: one borrowed view per live family, avoiding Meta/String clones until emitted.
    let mut top: Vec<FamilyRef<'a>> = Vec::with_capacity(sorted.len());
    let mut attached: Vec<FamilyRef<'a>> = Vec::new();
    // Tiny index built only for families involved in branch chains.
    let mut top_index: HashMap<&'a str, usize> = HashMap::new();
    let mut attached_index: HashMap<&'a str, usize> = HashMap::new();
    for m in sorted {
        let is_attached = tracks.attached(&m.id);
        let (out, index) = if is_attached {
            (&mut attached, &mut attached_index)
        } else {
            (&mut top, &mut top_index)
        };
        if m.parent.is_none() && !parent_ids.contains(m.id.as_str()) {
            out.push(FamilyRef {
                root: m.id.as_str(),
                members: MembersRef::One(m.id.as_str()),
                latest: m,
                pinned: m.pinned,
                created: m.created,
            });
            continue;
        }
        let mut root_meta = m;
        // Bounded against cycles in a damaged index.
        for _ in 0..list.len() {
            match root_meta.parent.as_ref().and_then(|p| lookup(&p.id)) {
                Some(p) => root_meta = p,
                None => break,
            }
        }
        let root = root_meta.id.as_str();
        match index.get(root) {
            Some(&k) => {
                out[k].members.push(m.id.as_str());
                // A root gone: the family dates from its oldest member.
                out[k].created = out[k].created.min(m.created);
            }
            None => {
                index.insert(root, out.len());
                out.push(FamilyRef {
                    root,
                    members: MembersRef::One(m.id.as_str()),
                    latest: m,
                    pinned: root_meta.pinned,
                    created: root_meta.created,
                });
            }
        }
    }
    (top, attached)
}

/// Shared branch selection priority over either owned (`String`) or borrowed (`&str`) member lists.
fn pick_from_members<'a, S: AsRef<str>>(
    members: &'a [S],
    current: Option<&str>,
    shown: impl Fn(&str) -> bool,
    chosen: Option<&str>,
    at_work: impl Fn(&str) -> bool,
    unseen: Option<&str>,
) -> Option<&'a S> {
    if let Some(cur) = current
        && let Some(m) = members.iter().find(|m| m.as_ref() == cur)
    {
        return Some(m);
    }
    if let Some(m) = members.iter().find(|m| shown(m.as_ref())) {
        return Some(m);
    }
    if let Some(c) = chosen
        && let Some(m) = members.iter().find(|m| m.as_ref() == c)
    {
        return Some(m);
    }
    if let Some(m) = members.iter().find(|m| at_work(m.as_ref())) {
        return Some(m);
    }
    if let Some(u) = unseen
        && let Some(found) = members.iter().find(|x| x.as_ref() == u)
    {
        return Some(found);
    }
    None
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
    pick_from_members(
        &family.members,
        current,
        shown,
        chosen,
        at_work,
        unseen.map(String::as_str),
    )
    .unwrap_or(&family.latest.id)
}

/// Same selection priority as `pick_member`, operating on a borrowed `FamilyRef` without owned
/// `String` handles.
pub fn pick_member_ref<'a>(
    family: &FamilyRef<'a>,
    current: Option<&str>,
    shown: impl Fn(&str) -> bool,
    chosen: Option<&str>,
    at_work: impl Fn(&str) -> bool,
    unseen: Option<&str>,
) -> &'a str {
    pick_from_members(
        family.members.as_slice(),
        current,
        shown,
        chosen,
        at_work,
        unseen,
    )
    .copied()
    .unwrap_or(family.latest.id.as_str())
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
        // First pass: index only conversations that actually fork another conversation.
        for m in list {
            if let Some(p) = &m.parent {
                // Owned: `Forks` outlives the list snapshot inside `ThreadView`.
                forks
                    .children
                    .entry(p.id.clone())
                    .or_default()
                    .entry(p.at)
                    .or_default()
                    .push(m.id.clone());
                forks.ats.insert(p.at);
                forks.nodes.insert(
                    m.id.clone(),
                    Node {
                        parent: Some((p.id.clone(), p.at)),
                        created: m.created,
                        trashed: m.trashed.is_some(),
                    },
                );
            }
        }
        if forks.children.is_empty() {
            return forks;
        }
        // Second pass: add only root conversations referenced as a fork parent; unbranched
        // conversations can never have multiple versions and stay out of `nodes`.
        for m in list {
            if m.parent.is_none() && forks.children.contains_key(&m.id) {
                // Owned: `Forks` outlives the list snapshot inside `ThreadView`.
                forks.nodes.insert(
                    m.id.clone(),
                    Node {
                        parent: None,
                        created: m.created,
                        trashed: m.trashed.is_some(),
                    },
                );
            }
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
#[path = "family_tests.rs"]
mod tests;
