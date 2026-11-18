//! Attached conversations as a tree under their launcher. The section layout still places
//! top-level families; this pass adds descendants without duplicating them among projects.

use std::collections::{HashMap, HashSet};

use alpaa_engine::conversations::Meta;
use alpaa_engine::subchats::track::Tracks;
use gpui::Context;

use super::Workspace;
use super::side_rows::SideRow;
use crate::family::{Family, track_families};

pub(super) struct Node {
    pub depth: usize,
    pub parent: Option<String>,
    pub children: bool,
    pub open: bool,
    pub last: bool,
    /// Continuing ancestor stems, one bit per visible indentation level.
    pub guides: u8,
}

/// A snapshot is indexed once; descendants move into the virtualized rows, never recursively
/// drawing a nested list. `held` freezes sibling order and defers new children under a pointer.
pub(super) fn expand(
    rows: Vec<SideRow>,
    list: &[Meta],
    closed: &mut HashSet<String>,
    current: Option<&str>,
    reveal: bool,
    held: Option<&[SideRow]>,
) -> (Vec<SideRow>, HashMap<String, Node>, Option<String>) {
    let children = track_families(list);
    let tracks = Tracks::new(list);
    // Borrowed family ids: needed only while resolving each child's immediate launcher.
    let owners: HashMap<&str, (&str, Option<usize>)> = rows
        .iter()
        .filter_map(|r| match r {
            SideRow::Conversation(f) => Some(f.as_ref()),
            _ => None,
        })
        .map(|f| (f, None))
        .chain(children.iter().enumerate().map(|(k, f)| (f, Some(k))))
        .flat_map(|(f, k)| {
            f.members
                .iter()
                .map(move |m| (m.as_str(), (f.root.as_str(), k)))
        })
        .collect();
    // Owned parent ids survive moving each family into its parent's bucket below.
    let parents: Vec<Option<String>> = children
        .iter()
        .map(|f| owners.get(tracks.parent(&f.root)?).map(|p| p.0.to_string()))
        .collect();
    // Owned ancestry survives moving families and finds the nearest visible ancestor of a
    // selected child when the user folds its subtree.
    let mut path = Vec::new();
    if let Some(&(mut at, _)) = current.and_then(|id| owners.get(id)) {
        // Bounded by the snapshot: a damaged ancestry cannot loop or overflow the stack.
        for _ in 0..=children.len() {
            path.push(at.to_string());
            let Some(parent) = owners
                .get(at)
                .and_then(|p| p.1)
                .and_then(|k| parents[k].as_deref())
            else {
                break;
            };
            if reveal {
                closed.remove(parent);
            }
            at = parent;
        }
    }
    // Borrowed ranks: held rows keep their places; unseen children wait until the pointer leaves.
    let ranks: HashMap<&str, usize> = held
        .into_iter()
        .flatten()
        .enumerate()
        .filter_map(|(k, r)| match r {
            SideRow::Conversation(f) => Some((f.root.as_str(), k)),
            _ => None,
        })
        .collect();
    // Owned buckets let the traversal move families into rows rather than clone their metas.
    let mut down: HashMap<String, Vec<Family>> = HashMap::new();
    for (child, parent) in children.into_iter().zip(parents) {
        if let Some(parent) = parent {
            down.entry(parent).or_default().push(child);
        }
    }
    if held.is_some() {
        for kids in down.values_mut() {
            kids.sort_by_key(|f| ranks.get(f.root.as_str()).copied());
        }
    }
    // Owned result: GPUI keeps rows and their navigation facts across frames.
    let mut out = Vec::with_capacity(rows.len() + down.values().map(Vec::len).sum::<usize>());
    let mut nodes = HashMap::new();
    // Reused traversal stack avoids recursion even for a long chain of delegated agents.
    let mut stack = Vec::new();
    for row in rows {
        let SideRow::Conversation(f) = row else {
            out.push(row);
            continue;
        };
        stack.push((f, 0usize, None, true, 0u8));
        while let Some((f, depth, parent, last, guides)) = stack.pop() {
            if nodes.contains_key(&f.root) {
                continue;
            }
            let mut kids = down.remove(&f.root).unwrap_or_default();
            let children = !kids.is_empty();
            if held.is_some() {
                kids.retain(|child| ranks.contains_key(child.root.as_str()));
            }
            let open = !closed.contains(&f.root);
            // Owned key: node facts outlive this moved row and serve click/keyboard handlers.
            nodes.insert(
                f.root.clone(),
                Node {
                    depth,
                    parent,
                    children,
                    open,
                    last,
                    guides,
                },
            );
            if open {
                let last_child = kids.len().saturating_sub(1);
                for (index, child) in kids.into_iter().enumerate().rev() {
                    // Owned launcher id: it survives the parent moving into the result.
                    let guides = guides
                        | if depth > 0 && !last {
                            1 << (depth - 1).min(4)
                        } else {
                            0
                        };
                    stack.push((
                        Box::new(child),
                        depth + 1,
                        Some(f.root.clone()),
                        index == last_child,
                        guides,
                    ));
                }
            }
            out.push(SideRow::Conversation(f));
        }
    }
    let selected = path.into_iter().find(|root| nodes.contains_key(root));
    (out, nodes, selected)
}

impl Workspace {
    /// Opening an attached child from search also reveals its launcher's folded project.
    pub(super) fn reveal_tree_project(&mut self, families: &[Family], cx: &mut Context<Self>) {
        let reveal = {
            let model = self.model.read(cx);
            if model.current == self.listed_current {
                return;
            }
            let Some(top) = model.current.as_ref().and_then(|id| self.side_tops.get(id)) else {
                return;
            };
            let Some(meta) = families
                .iter()
                .find(|f| f.members.contains(top))
                .map(|f| &f.latest)
            else {
                return;
            };
            let Some(folder) = meta
                .in_copy()
                .map(|c| &c.repo)
                .or_else(|| meta.folders.first())
            else {
                return;
            };
            let key = model.projects.of(folder);
            let mut state = model.projects.state(key);
            if !state.closed {
                return;
            }
            state.closed = false;
            // Owned path: the model's project state is updated after its borrow ends.
            (key.to_path_buf(), state)
        };
        self.model.update(cx, |model, _| {
            // Both copies keep their existing project choice; no tree state is persisted.
            model
                .projects
                .states
                .insert(reveal.0.clone(), reveal.1.clone());
            model.engine.set_project(&reveal.0, reveal.1);
        });
    }

    pub(super) fn toggle_current_tree(&mut self, cx: &mut Context<Self>) {
        let model = self.model.read(cx);
        let Some(mut meta) = model.current.as_deref().and_then(|id| model.meta(id)) else {
            return;
        };
        for _ in 0..model.list.len() {
            let Some(parent) = meta.parent.as_ref().and_then(|p| model.meta(&p.id)) else {
                break;
            };
            meta = parent;
        }
        // Owned: the list update needs mutable access after the model's borrow ends.
        let root = meta.id.clone();
        self.toggle_side_tree(&root, cx);
    }

    pub(super) fn toggle_side_tree(&mut self, root: &str, cx: &mut Context<Self>) {
        if !self.side_closed.remove(root) {
            // Owned: the window remembers this fold without changing any conversation record.
            self.side_closed.insert(root.to_string());
        }
        self.relist_now(cx);
        if self
            .side_cursor
            .as_ref()
            .is_some_and(|id| super::side_section::is_root(id) && !self.side_tree.contains_key(id))
        {
            // Owned: a cursor hidden by this fold returns to the row that folded it.
            self.side_cursor = Some(root.to_string());
            self.reveal_side_cursor();
        }
    }
}
