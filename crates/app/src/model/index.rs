//! O(1) lookup indices derived from `Model::list`, rebuilt once whenever the snapshot changes so
//! per-frame composer rendering, event diffing, and sidebar layout never scan thousands of
//! conversations linearly.

use std::collections::{HashMap, HashSet, VecDeque};

use alpaa_engine::conversations::Meta;
use alpaa_engine::subchats::track::Child;

use super::Model;

/// Maximum parent/track hops walked in a single query: matches `alpaa_engine::subchats::track`
/// so damaged indices with cycles always terminate.
const MAX_HOPS: usize = 64;

/// Indices pointing into `Model::list` by slice position (never duplicating `Meta` records).
#[derive(Default)]
pub(super) struct ListIndex {
    /// Conversation id to its index in `Model::list`.
    by_id: HashMap<String, usize>,
    /// Conversation carried on from (`carries_on`) to the latest non-trashed continuation index.
    continued_by: HashMap<String, usize>,
    /// Launcher id (`launched_by`) to indices of non-trashed, non-settled child roots.
    active_children: HashMap<String, Vec<usize>>,
    /// Branch parent id (`parent.id`) to indices of direct branches (trashed included so ancestor
    /// walks through a trashed intermediate parent match `track::branch_root`).
    branch_children: HashMap<String, Vec<usize>>,
}

impl ListIndex {
    pub(super) fn from_list(list: &[Meta]) -> Self {
        let mut index = Self::default();
        index.rebuild(list);
        index
    }

    /// Rebuilds all maps in place from `list`, reusing the outer hash-table allocations across
    /// snapshots rather than allocating fresh tables on every list update.
    pub(super) fn rebuild(&mut self, list: &[Meta]) {
        self.by_id.clear();
        self.continued_by.clear();
        self.active_children.clear();
        self.branch_children.clear();
        self.by_id.reserve(list.len());
        for (ix, m) in list.iter().enumerate() {
            // Owned key: `ListIndex` sits alongside `Model::list` and cannot self-borrow across
            // struct moves; only the short id is cloned, never the 1.4 KB `Meta`.
            self.by_id.insert(m.id.clone(), ix);
            if m.trashed.is_none() {
                if let Some(from) = m.carries_on.as_deref() {
                    if let Some(prev) = self.continued_by.get_mut(from) {
                        if list.get(*prev).is_none_or(|p| m.created >= p.created) {
                            *prev = ix;
                        }
                    } else {
                        // Owned key: sparse map, only conversations that have a fresh start.
                        self.continued_by.insert(from.to_string(), ix);
                    }
                }
                if !m.settled
                    && let Some(by) = m.launched_by.as_deref()
                {
                    if let Some(kids) = self.active_children.get_mut(by) {
                        kids.push(ix);
                    } else {
                        // Owned key and small index list: only non-settled active launchers.
                        self.active_children.insert(by.to_string(), vec![ix]);
                    }
                }
            }
            if let Some(parent) = &m.parent {
                if let Some(kids) = self.branch_children.get_mut(&parent.id) {
                    kids.push(ix);
                } else {
                    // Owned key and small index list: only conversations that were forked.
                    self.branch_children.insert(parent.id.clone(), vec![ix]);
                }
            }
        }
    }

    pub(super) fn get<'a>(&self, list: &'a [Meta], id: &str) -> Option<&'a Meta> {
        self.by_id.get(id).and_then(|&ix| list.get(ix))
    }

    pub(super) fn index_of(&self, id: &str) -> Option<usize> {
        self.by_id.get(id).copied()
    }

    /// Topmost existing ancestor of `id` through its branch chain (bounded against cycles).
    pub(super) fn root_of<'a>(&self, list: &'a [Meta], id: &str) -> Option<&'a str> {
        let mut at = self.get(list, id)?;
        for _ in 0..list.len() {
            match at.parent.as_ref().and_then(|p| self.get(list, &p.id)) {
                Some(p) => at = p,
                None => break,
            }
        }
        Some(at.id.as_str())
    }

    /// Branch root up to `MAX_HOPS` steps: matches `alpaa_engine::subchats::track::branch_root`.
    fn branch_root<'a>(&self, list: &'a [Meta], m: &'a Meta) -> &'a Meta {
        let mut at = m;
        for _ in 0..MAX_HOPS {
            match at.parent.as_ref().and_then(|p| self.get(list, &p.id)) {
                Some(p) => at = p,
                None => break,
            }
        }
        at
    }

    /// Whether `m` has no existing branch parent in `list`.
    fn is_branch_root(&self, list: &[Meta], m: &Meta) -> bool {
        m.parent
            .as_ref()
            .is_none_or(|p| self.get(list, &p.id).is_none())
    }

    /// Immediate launcher of an attached conversation: matches `Tracks::parent`.
    fn up_of<'a>(&self, list: &'a [Meta], id: &str) -> Option<&'a str> {
        let root = self.branch_root(list, self.get(list, id)?);
        let by = self.get(list, root.launched_by.as_deref()?)?;
        (by.trashed.is_none() && root.trashed.is_none() && !root.settled && by.id != root.id)
            .then_some(by.id.as_str())
    }

    /// Top-level launcher of an attached conversation: matches `Tracks::top` (returns `None`
    /// when `id` is already top-level).
    pub(super) fn top_of<'a>(&self, list: &'a [Meta], id: &str) -> Option<&'a str> {
        let mut at = self.up_of(list, id)?;
        for _ in 0..MAX_HOPS {
            match self.up_of(list, at) {
                Some(next) => at = next,
                None => break,
            }
        }
        Some(at)
    }

    /// Top-level family containing `id`, resolved in O(family size) without building `Tracks` or
    /// sorting unrelated conversations. Matches `Model::families().find(...)`.
    pub(super) fn family_of(&self, list: &[Meta], id: &str) -> Option<crate::family::Family> {
        let m = self.get(list, id)?;
        if m.trashed.is_some() || self.up_of(list, &m.id).is_some() {
            return None;
        }
        let mut root_meta = m;
        for _ in 0..list.len() {
            match root_meta
                .parent
                .as_ref()
                .and_then(|p| self.get(list, &p.id))
            {
                Some(p) => root_meta = p,
                None => break,
            }
        }
        if !self.branch_children.contains_key(&root_meta.id) {
            return Some(crate::family::Family {
                // Owned: returned `Family` outlives the list borrow.
                root: root_meta.id.clone(),
                // Owned: single-member list for an unbranched conversation.
                members: vec![m.id.clone()],
                // Cloned: only this single matched conversation's `Meta`.
                latest: m.clone(),
                pinned: root_meta.pinned,
                created: root_meta.created,
            });
        }
        // Borrowed BFS over this family's branch tree (including trashed intermediates).
        let mut seen: HashSet<&str> = HashSet::from([root_meta.id.as_str()]);
        let mut queue: VecDeque<&Meta> = VecDeque::from([root_meta]);
        // Borrowed live members of this single family.
        let mut live: Vec<&Meta> = Vec::new();
        while let Some(node) = queue.pop_front() {
            if node.trashed.is_none() && self.up_of(list, &node.id).is_none() {
                live.push(node);
            }
            if let Some(kids) = self.branch_children.get(&node.id) {
                for &ix in kids {
                    if let Some(kid) = list.get(ix)
                        && seen.insert(kid.id.as_str())
                    {
                        queue.push_back(kid);
                    }
                }
            }
        }
        live.sort_by(|a, b| b.updated.cmp(&a.updated).then_with(|| b.id.cmp(&a.id)));
        let latest = *live.first()?;
        let created = live[1..]
            .iter()
            .fold(root_meta.created, |c, x| c.min(x.created));
        Some(crate::family::Family {
            // Owned: returned `Family` outlives the list borrow.
            root: root_meta.id.clone(),
            // Owned: live member ids of this single family.
            members: live.iter().map(|x| x.id.clone()).collect(),
            // Cloned: only the latest member of this single family.
            latest: latest.clone(),
            pinned: root_meta.pinned,
            created,
        })
    }

    /// Conversation that started `id`'s branch family while not in the trash, with that family's
    /// root: matches `alpaa_engine::subchats::track::launcher`.
    pub(super) fn launcher<'a>(&self, list: &'a [Meta], id: &str) -> Option<(&'a Meta, &'a Meta)> {
        let root = self.branch_root(list, self.get(list, id)?);
        let by = self.get(list, root.launched_by.as_deref()?)?;
        (by.trashed.is_none() && by.id != root.id).then_some((root, by))
    }

    /// Latest non-trashed conversation carrying on from `id`: matches `alpaa_engine::fresh::next_of`.
    pub(super) fn next_fresh<'a>(&self, list: &'a [Meta], id: &str) -> Option<&'a Meta> {
        self.continued_by.get(id).and_then(|&ix| list.get(ix))
    }

    /// Active children in the track of `id`: matches `alpaa_engine::subchats::track::children`
    /// without allocating a full-list hash table on every frame.
    pub(super) fn track_children<'a>(&self, list: &'a [Meta], id: &str) -> Vec<Child<'a>> {
        let Some(start) = self.get(list, id) else {
            return Vec::new();
        };
        // Common case: unbranched conversation with no active children allocates nothing at all.
        if start.parent.is_none() {
            let Some(kids) = self.active_children.get(id) else {
                return Vec::new();
            };
            // Borrowed child rows, sized to the few active children of this conversation.
            let mut out: Vec<Child<'a>> = Vec::with_capacity(kids.len());
            for &ix in kids {
                if let Some(root) = list.get(ix) {
                    out.push(self.gather_child(list, root));
                }
            }
            sort_children(&mut out);
            return out;
        }
        // Branched conversation: walk its branch line once (at most MAX_HOPS) to collect shared
        // children started before each branch cut.
        // Borrowed small stack of ancestor ids (at most MAX_HOPS).
        let mut line: Vec<(&'a str, Option<i64>)> = Vec::new();
        let mut at = Some(start);
        let mut before: Option<i64> = None;
        while let Some(m) = at {
            if line.len() >= MAX_HOPS || line.iter().any(|(i, _)| *i == m.id) {
                break;
            }
            line.push((m.id.as_str(), before));
            before = Some(before.map_or(m.created, |b| b.min(m.created)));
            at = m.parent.as_ref().and_then(|p| self.get(list, &p.id));
        }
        // Borrowed child rows for this branch line only.
        let mut out: Vec<Child<'a>> = Vec::new();
        for &(anc, cut) in &line {
            let Some(kids) = self.active_children.get(anc) else {
                continue;
            };
            for &ix in kids {
                let Some(root) = list.get(ix) else {
                    continue;
                };
                if cut.is_none_or(|b| root.created < b) {
                    out.push(self.gather_child(list, root));
                }
            }
        }
        sort_children(&mut out);
        out
    }

    fn gather_child<'a>(&self, list: &'a [Meta], root: &'a Meta) -> Child<'a> {
        // Borrowed member pointers; a single-element Vec for the common unbranched child.
        let mut members = vec![root];
        let mut latest = root;
        if self.is_branch_root(list, root) && self.branch_children.contains_key(&root.id) {
            // Borrowed traversal state, allocated only when a child actually has branches.
            let mut seen: HashSet<&'a str> = HashSet::from([root.id.as_str()]);
            let mut queue: VecDeque<(&'a str, usize)> = VecDeque::from([(root.id.as_str(), 0)]);
            while let Some((node, depth)) = queue.pop_front() {
                if depth >= MAX_HOPS {
                    continue;
                }
                let Some(kids) = self.branch_children.get(node) else {
                    continue;
                };
                for &ix in kids {
                    let Some(kid) = list.get(ix) else {
                        continue;
                    };
                    if !seen.insert(kid.id.as_str()) {
                        continue;
                    }
                    if kid.trashed.is_none() {
                        members.push(kid);
                        if kid.updated > latest.updated {
                            latest = kid;
                        }
                    }
                    queue.push_back((kid.id.as_str(), depth + 1));
                }
            }
        }
        Child {
            root,
            latest,
            members,
        }
    }

    /// Whether any non-trashed descendant below `start` in the tracks satisfies `pred`, up to
    /// `MAX_HOPS` track levels: matches `Tracks::new(list).below(list, pred).contains(&start.id)`
    /// while visiting only `start`'s active subtree.
    pub(super) fn has_track_descendant(
        &self,
        list: &[Meta],
        start: &Meta,
        pred: impl Fn(&Meta) -> bool,
    ) -> bool {
        if start.trashed.is_some() || !self.active_children.contains_key(&start.id) {
            return false;
        }
        // Borrowed BFS state, allocated only for launchers that actually have active children.
        let mut seen: HashSet<&str> = HashSet::from([start.id.as_str()]);
        let mut queue: VecDeque<(&str, usize)> = VecDeque::from([(start.id.as_str(), 0)]);
        while let Some((by, depth)) = queue.pop_front() {
            if depth >= MAX_HOPS {
                continue;
            }
            let Some(kids) = self.active_children.get(by) else {
                continue;
            };
            for &root_ix in kids {
                let Some(root) = list.get(root_ix) else {
                    continue;
                };
                if root.id == by || !self.is_branch_root(list, root) {
                    continue;
                }
                if pred(root) {
                    return true;
                }
                if seen.insert(root.id.as_str()) {
                    queue.push_back((root.id.as_str(), depth + 1));
                }
                if self.branch_children.contains_key(&root.id) {
                    // Borrowed branch walk for forked child tracks only.
                    let mut b_seen: HashSet<&str> = HashSet::from([root.id.as_str()]);
                    let mut b_queue: VecDeque<(&str, usize)> =
                        VecDeque::from([(root.id.as_str(), 0)]);
                    while let Some((node, b_depth)) = b_queue.pop_front() {
                        if b_depth >= MAX_HOPS {
                            continue;
                        }
                        let Some(branches) = self.branch_children.get(node) else {
                            continue;
                        };
                        for &b_ix in branches {
                            let Some(branch) = list.get(b_ix) else {
                                continue;
                            };
                            if !b_seen.insert(branch.id.as_str()) {
                                continue;
                            }
                            if branch.trashed.is_none() {
                                if pred(branch) {
                                    return true;
                                }
                                if seen.insert(branch.id.as_str()) {
                                    queue.push_back((branch.id.as_str(), depth + 1));
                                }
                            }
                            b_queue.push_back((branch.id.as_str(), b_depth + 1));
                        }
                    }
                }
            }
        }
        false
    }
    /// Applies an incremental conversation delta to `list` and updates this index. Returns `true`
    /// when indices were rebuilt (add, remove, re-order, or structural field change) and `false`
    /// on the O(delta) in-place fast path.
    pub(super) fn apply_delta(
        &mut self,
        list: &mut Vec<Meta>,
        set: Vec<Meta>,
        gone: Vec<String>,
    ) -> bool {
        if set.is_empty() && gone.is_empty() {
            return false;
        }
        let mut structural = !gone.is_empty();
        let mut reorder = false;
        if !gone.is_empty() {
            list.retain(|m| !gone.contains(&m.id));
        }
        for m in set {
            if let Some(ix) = gone.is_empty().then(|| self.index_of(&m.id)).flatten()
                && let Some(slot) = list.get_mut(ix)
            {
                if slot.updated != m.updated {
                    reorder = true;
                    structural = true;
                }
                if slot.trashed != m.trashed
                    || slot.carries_on != m.carries_on
                    || slot.settled != m.settled
                    || slot.launched_by != m.launched_by
                    || slot.parent != m.parent
                    || slot.created != m.created
                {
                    structural = true;
                }
                *slot = m;
            } else if let Some(slot) = list.iter_mut().find(|x| x.id == m.id) {
                if slot.updated != m.updated {
                    reorder = true;
                }
                *slot = m;
                structural = true;
            } else {
                list.push(m);
                reorder = true;
                structural = true;
            }
        }
        if reorder {
            alpaa_engine::conversations::sort_list(list);
        }
        if structural {
            self.rebuild(list);
        }
        structural
    }
}

fn sort_children(out: &mut [Child<'_>]) {
    out.sort_by(|a, b| {
        b.latest
            .updated
            .cmp(&a.latest.updated)
            .then_with(|| b.root.id.cmp(&a.root.id))
    });
}

impl Model {
    /// The top-level family of a conversation, resolved in O(family size) via `list_index`.
    pub fn family_of(&self, id: &str) -> Option<crate::family::Family> {
        self.list_index.family_of(&self.list, id)
    }

    pub fn meta(&self, id: &str) -> Option<&Meta> {
        self.list_index.get(&self.list, id)
    }

    /// Mutable reference to `id`'s metadata for in-place edits of non-indexed fields (`draft`,
    /// `files`, `mode`, `plan`, `review`, `unreleased`). Structural changes go through
    /// `replace_list` or `upsert_front` so `list_index` stays coherent.
    pub(super) fn meta_mut(&mut self, id: &str) -> Option<&mut Meta> {
        let ix = self.list_index.index_of(id)?;
        self.list.get_mut(ix)
    }

    /// Replaces the conversation list snapshot and rebuilds its O(1) lookup indices.
    pub(super) fn replace_list(&mut self, list: Vec<Meta>) {
        self.list = list;
        self.list_index.rebuild(&self.list);
        self.list_rev += 1;
        self.forks_rev += 1;
    }

    /// Applies an incremental conversation delta to `self.list` and `self.list_index`.
    pub(super) fn apply_delta(&mut self, set: Vec<Meta>, gone: Vec<String>) {
        if set.is_empty() && gone.is_empty() {
            return;
        }
        let structural = self.list_index.apply_delta(&mut self.list, set, gone);
        self.list_rev += 1;
        if structural {
            self.forks_rev += 1;
        }
    }

    /// Updates an existing conversation or inserts a new one at the front of `list`, keeping
    /// `list_index` in sync.
    pub(super) fn upsert_front(&mut self, meta: Meta) {
        if let Some(ix) = self.list_index.index_of(&meta.id)
            && let Some(slot) = self.list.get_mut(ix)
        {
            *slot = meta;
        } else {
            self.list.insert(0, meta);
        }
        self.list_index.rebuild(&self.list);
        self.list_rev += 1;
        self.forks_rev += 1;
    }

    /// Topmost existing ancestor of `id` through its branch chain, resolved via `list_index`.
    pub fn root_of(&self, id: &str) -> Option<&str> {
        self.list_index.root_of(&self.list, id)
    }

    /// Top-level launcher of an attached conversation (`Tracks::top`), or `None` when top-level.
    pub fn top_of(&self, id: &str) -> Option<&str> {
        self.list_index.top_of(&self.list, id)
    }

    /// Conversation that started `id`'s branch family while not in the trash, with that family's
    /// root (`alpaa_engine::subchats::track::launcher`), resolved via `list_index`.
    pub fn launcher(&self, id: &str) -> Option<(&Meta, &Meta)> {
        self.list_index.launcher(&self.list, id)
    }

    /// Latest non-trashed conversation carrying on from `id` (`alpaa_engine::fresh::next_of`),
    /// resolved via `list_index`.
    pub fn next_fresh(&self, id: &str) -> Option<&Meta> {
        self.list_index.next_fresh(&self.list, id)
    }

    /// Active children in `id`'s track (`alpaa_engine::subchats::track::children`), resolved via
    /// `list_index` without scanning unrelated conversations.
    pub fn track_children(&self, id: &str) -> Vec<Child<'_>> {
        self.list_index.track_children(&self.list, id)
    }

    /// Whether any active track descendant below `start` satisfies `pred` (`Tracks::below`),
    /// walking only `start`'s active subtree.
    pub fn has_track_descendant(&self, start: &Meta, pred: impl Fn(&Meta) -> bool) -> bool {
        self.list_index
            .has_track_descendant(&self.list, start, pred)
    }

    /// Which branch of borrowed `family` a list row, shortcut, or badge represents.
    pub fn family_member_ref<'a>(&self, family: &crate::family::FamilyRef<'a>) -> &'a str {
        crate::family::pick_member_ref(
            family,
            self.current.as_deref(),
            |m| self.panes.holds(m),
            self.chosen_branches.get(family.root).map(String::as_str),
            |m| self.threads.get(m).is_some_and(|t| t.at_work()),
            self.seen
                .worst(family.members.iter().copied())
                .map(|(m, _)| m),
        )
    }

    /// Metadata of the branch `family_member_ref` picks for `family`, falling back to `family.latest`.
    pub fn family_meta_ref<'a>(&'a self, family: &crate::family::FamilyRef<'a>) -> &'a Meta {
        self.meta(self.family_member_ref(family))
            .unwrap_or(family.latest)
    }
}

#[cfg(test)]
#[path = "index_tests.rs"]
mod tests;
