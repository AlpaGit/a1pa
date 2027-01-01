use std::collections::HashMap;
use std::path::PathBuf;

use alpaa_engine::conversations::Meta;
use alpaa_engine::projects::Projects;
use alpaa_engine::sections::{Grouping, Placed, Section};
use alpaa_engine::subchats::track::Tracks;

use super::*;
use crate::family::Family;

fn family_refs(families: &[Family]) -> Vec<FamilyRef<'_>> {
    families.iter().map(Family::borrowed).collect()
}

fn expand_list(
    rows: Vec<SideRow>,
    list: &[Meta],
    closed: &mut std::collections::HashSet<String>,
    current: Option<&str>,
    reveal: bool,
    held: Option<&[SideRow]>,
) -> (
    Vec<SideRow>,
    std::collections::HashMap<String, crate::workspace::side_tree::Node>,
    Option<String>,
) {
    let tracks = Tracks::new(list);
    let by_id: std::collections::HashMap<&str, &Meta> =
        list.iter().map(|m| (m.id.as_str(), m)).collect();
    let (_, children) =
        crate::family::split_with_tracks(list, &tracks, |id| by_id.get(id).copied());
    crate::workspace::side_tree::expand(rows, &children, &tracks, closed, current, reveal, held)
}

/// The tests' moment, 2026-11-08 at 10:00 local time (ms since the epoch): nothing they lay out
/// depends on the day they run.
fn now() -> i64 {
    use chrono::TimeZone;
    chrono::Local
        .with_ymd_and_hms(2026, 11, 8, 10, 0, 0)
        .single()
        .map_or(0, |d| d.timestamp_millis())
}

fn family(id: &str, updated: i64) -> Family {
    Family {
        root: id.into(),
        members: vec![id.into()],
        latest: Meta {
            id: id.into(),
            title: id.into(),
            created: 0,
            updated,
            pick: None,
            parent: None,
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
        },
        pinned: None,
        created: 0,
    }
}

fn names(rows: &[SideRow]) -> Vec<String> {
    rows.iter()
        .map(|r| match r {
            SideRow::Heading(l) => format!("#{l}"),
            SideRow::Section {
                section,
                count,
                open,
            } => format!("[{section:?} {count}{}]", if *open { "+" } else { "" }),
            SideRow::Project {
                name, count, open, ..
            } => format!("<{name} {count}{}>", if *open { "+" } else { "" }),
            SideRow::Copy { branch, .. } => format!("({branch})"),
            SideRow::More { hidden, .. } => format!("...{hidden}"),
            SideRow::Conversation(f) => f.root.clone(),
        })
        .collect()
}

/// The rows of `families`, each with its project (`projects`), laid out by `grouping`.
fn rows(families: &[Family], projects: &[Option<PathBuf>], grouping: Grouping) -> Vec<SideRow> {
    let placed: Vec<Placed> = families
        .iter()
        .zip(projects)
        .map(|(f, p)| Placed {
            project: p.as_deref(),
            pinned: f.pinned,
            updated: f.latest.updated,
            ..Placed::default()
        })
        .collect();
    let open = HashMap::new();
    let layout = Layout {
        grouping,
        days: 7,
        now: now(),
        open: &open,
        more: &Default::default(),
    };
    let refs = family_refs(families);
    grouped(&refs, &placed, &Projects::default(), &layout)
}

/// With no project, the list is the one it always was: the pinned under their section, then
/// the others under their day headings; with projects, those go under their project, the others
/// under Conversations, with no day heading; by status, the pinned first among the rest.
#[test]
fn the_list_takes_its_sections_and_its_days_where_no_section_heads() {
    let _lang = crate::strings::tests::in_lang(alpaa_engine::lang::Lang::En);
    let now = now();
    let pinned = Family {
        pinned: Some(1),
        ..family("p", now - 5)
    };
    let list = vec![pinned, family("a", now), family("b", now - 1)];
    let none = vec![None, None, None];
    assert_eq!(
        names(&rows(&list, &none, Grouping::Projects)),
        ["[Pinned 1+]", "p", "#Today", "a", "b"]
    );
    let app = Some(PathBuf::from("/work/app"));
    let with = vec![None, app.clone(), None];
    assert_eq!(
        names(&rows(&list, &with, Grouping::Projects)),
        [
            "[Pinned 1+]",
            "p",
            "[Projects 1+]",
            "<app 1+>",
            "a",
            "[Conversations 1+]",
            "b"
        ]
    );
    assert_eq!(
        names(&rows(&list, &with, Grouping::Status)),
        ["[Done 3+]", "p", "a", "b"]
    );
    // An inactive one goes in Settled, folded, its count said.
    let old = vec![family("a", now), family("z", now - 30 * 86_400_000)];
    assert_eq!(
        names(&rows(&old, &[None, None], Grouping::Projects)),
        ["#Today", "a", "[Settled 1]"]
    );
    assert!(Section::Settled.folded_at_first());
}

/// The list laid out now showing each of `families`, as `held` reads it.
fn shown(families: &[Family]) -> Vec<SideRow> {
    families
        .iter()
        .map(|f| SideRow::Conversation(Box::new(f.clone())))
        .collect()
}

/// Under the pointer, a reply arriving in a lower row moves nothing: the row shows what it
/// shows now, in its place. A new conversation goes at the end, unless the user just made it;
/// a conversation gone takes a heading left alone with it; a section's row stays.
#[test]
fn a_held_list_moves_no_row() {
    let old = vec![
        SideRow::Heading("Today"),
        SideRow::Conversation(Box::new(family("a", 30))),
        SideRow::Conversation(Box::new(family("b", 20))),
        SideRow::Heading("Yesterday"),
        SideRow::Conversation(Box::new(family("c", 10))),
        SideRow::Section {
            section: Section::Settled,
            count: 2,
            open: false,
        },
    ];
    // A reply in c: by recency it would come first.
    let fresh = vec![family("c", 40), family("a", 30), family("b", 20)];
    let rows = held(&old, &family_refs(&fresh), &shown(&fresh), Some("a"));
    assert_eq!(
        names(&rows),
        ["#Today", "a", "b", "#Yesterday", "c", "[Settled 2]"]
    );
    let SideRow::Conversation(c) = &rows[4] else {
        panic!("c in its place")
    };
    assert_eq!(c.latest.updated, 40, "showing what it shows now");

    // Made elsewhere (an import): at the end; made by the user: first.
    let fresh = vec![
        family("d", 50),
        family("a", 30),
        family("b", 20),
        family("c", 10),
    ];
    assert_eq!(
        names(&held(&old, &family_refs(&fresh), &shown(&fresh), Some("a"))),
        ["#Today", "a", "b", "#Yesterday", "c", "[Settled 2]", "d"]
    );
    assert_eq!(
        names(&held(&old, &family_refs(&fresh), &shown(&fresh), Some("d"))),
        ["#Today", "d", "a", "b", "#Yesterday", "c", "[Settled 2]"]
    );

    // c to the trash: its heading goes with it.
    let fresh = vec![family("a", 30), family("b", 20)];
    assert_eq!(
        names(&held(&old, &family_refs(&fresh), &shown(&fresh), Some("a"))),
        ["#Today", "a", "b", "[Settled 2]"]
    );
}

/// Rows changing above and below the first row shown (the conversation left, the one opened)
/// leave it where it is, at the same offset; gone, the next row that stayed takes its place.
#[test]
fn the_first_row_shown_stays_when_rows_around_it_change() {
    let old = vec![
        SideRow::Heading("Today"),
        SideRow::Conversation(Box::new(family("a", 30))),
        SideRow::Conversation(Box::new(family("b", 20))),
        SideRow::Conversation(Box::new(family("c", 10))),
        SideRow::Conversation(Box::new(family("d", 5))),
    ];
    let top = ListOffset {
        item_ix: 2,
        offset_in_item: px(7.),
    };
    // a and d show something new, and a new row comes above b.
    let new = vec![
        SideRow::Heading("Today"),
        SideRow::Conversation(Box::new(family("e", 40))),
        SideRow::Conversation(Box::new(family("a", 35))),
        SideRow::Conversation(Box::new(family("b", 20))),
        SideRow::Conversation(Box::new(family("c", 10))),
        SideRow::Conversation(Box::new(family("d", 6))),
    ];
    // The row and its offset: GPUI's `ListOffset` has no equality.
    let kept = |new: &[SideRow]| kept_top(&old, new, top).map(|t| (t.item_ix, t.offset_in_item));
    assert_eq!(kept(&new), Some((3, px(7.))));

    // b to the trash: c, under it, comes first.
    let new = vec![
        SideRow::Heading("Today"),
        SideRow::Conversation(Box::new(family("a", 35))),
        SideRow::Conversation(Box::new(family("c", 10))),
    ];
    assert_eq!(kept(&new), Some((2, px(0.))));
}

/// Under the pointer, the conversations a folded section hides stay hidden when the list
/// changes: they are not new, and never show under the folded heading.
#[test]
fn a_held_list_keeps_a_folded_section_folded() {
    let old = vec![
        SideRow::Heading("Today"),
        SideRow::Conversation(Box::new(family("a", 30))),
        SideRow::Section {
            section: Section::Settled,
            count: 2,
            open: false,
        },
    ];
    // A reply in a; y and z sit in Settled, folded: the list laid out now shows only a.
    let families = vec![family("a", 40), family("y", 2), family("z", 1)];
    let now = shown(&families[..1]);
    assert_eq!(
        names(&held(&old, &family_refs(&families), &now, Some("a"))),
        ["#Today", "a", "[Settled 2]"]
    );
}

/// Every section and project open, the list's order with the section each family is under (the
/// key to the next turn ended unseen goes into folded ones).
#[test]
fn the_unfolded_order_reaches_folded_sections() {
    let now = now();
    let list = [
        family("a", now),
        family("b", now - 1),
        family("z", now - 30 * 86_400_000),
    ];
    let app = Some(PathBuf::from("/work/app"));
    let projects = vec![app.clone(), app.clone(), app];
    let placed: Vec<Placed> = list
        .iter()
        .zip(&projects)
        .map(|(f, p)| Placed {
            project: p.as_deref(),
            updated: f.latest.updated,
            ..Placed::default()
        })
        .collect();
    let mut open = HashMap::new();
    open.insert(Section::Projects, false);
    let layout = Layout {
        grouping: Grouping::Projects,
        days: 7,
        now,
        open: &open,
        more: &Default::default(),
    };
    assert_eq!(
        unfolded(&placed, &Projects::default(), &layout),
        [
            (0, Some(Section::Projects)),
            (1, Some(Section::Projects)),
            (2, Some(Section::Settled))
        ]
    );
}

#[test]
fn the_sidebar_tree_keeps_launchers_branches_and_the_selected_child_together() {
    let parent = family("parent", 1).latest;
    let mut child = family("child", 2).latest;
    child.launched_by = Some(parent.id.clone());
    let mut fork = family("child-branch", 3).latest;
    fork.parent = Some(alpaa_engine::conversations::Parent {
        id: child.id.clone(),
        at: 0,
    });
    let mut grandchild = family("grandchild", 4).latest;
    grandchild.launched_by = Some(fork.id.clone());
    let list = vec![parent, child, fork, grandchild];
    let roots = || {
        crate::family::families(&list)
            .into_iter()
            .map(|f| SideRow::Conversation(Box::new(f)))
            .collect()
    };
    let mut closed = std::collections::HashSet::new();
    let (rows, nodes, selected) =
        expand_list(roots(), &list, &mut closed, Some("grandchild"), false, None);
    assert_eq!(names(&rows), ["parent", "child", "grandchild"]);
    assert_eq!(nodes["child"].parent.as_deref(), Some("parent"));
    assert_eq!(nodes["grandchild"].parent.as_deref(), Some("child"));
    assert_eq!(nodes["grandchild"].depth, 2);
    assert_eq!(selected.as_deref(), Some("grandchild"));
    if let SideRow::Conversation(child) = &rows[1] {
        assert_eq!(child.latest.id, "child-branch");
        assert_eq!(child.members.len(), 2);
    } else {
        panic!("the child's family is missing");
    }
    closed.insert("child".into());
    let (rows, _, selected) =
        expand_list(roots(), &list, &mut closed, Some("grandchild"), false, None);
    assert_eq!(names(&rows), ["parent", "child"]);
    assert_eq!(selected.as_deref(), Some("child"));
    let (held, nodes, _) = expand_list(
        roots(),
        &list,
        &mut closed,
        Some("grandchild"),
        false,
        Some(&rows),
    );
    assert_eq!(names(&held), ["parent", "child"]);
    assert!(nodes["child"].children && !nodes["child"].open);
    closed.insert("parent".into());
    let (rows, _, selected) =
        expand_list(roots(), &list, &mut closed, Some("grandchild"), true, None);
    assert_eq!(names(&rows), ["parent", "child", "grandchild"]);
    assert_eq!(selected.as_deref(), Some("grandchild"));
    assert!(closed.is_empty());
}

#[test]
fn tree_stems_continue_past_descendants_until_the_last_sibling() {
    let parent = family("parent", 1).latest;
    let mut first = family("first", 4).latest;
    first.launched_by = Some(parent.id.clone());
    let mut last = family("last", 2).latest;
    last.launched_by = Some(parent.id.clone());
    let mut grandchild = family("grandchild", 3).latest;
    grandchild.launched_by = Some(first.id.clone());
    let list = vec![parent, first, last, grandchild];
    let roots = crate::family::families(&list)
        .into_iter()
        .map(|f| SideRow::Conversation(Box::new(f)))
        .collect();
    let (rows, nodes, _) = expand_list(
        roots,
        &list,
        &mut std::collections::HashSet::new(),
        None,
        false,
        None,
    );
    assert_eq!(names(&rows), ["parent", "first", "grandchild", "last"]);
    assert!(!nodes["first"].last);
    assert_eq!(nodes["grandchild"].guides, 1);
    assert!(nodes["last"].last);
    assert_eq!(nodes["last"].guides, 0);
}

#[test]
fn a_tree_under_the_pointer_keeps_siblings_in_place_and_defers_a_new_agent() {
    let parent = family("parent", 1).latest;
    let mut a = family("a", 2).latest;
    let mut b = family("b", 3).latest;
    a.launched_by = Some(parent.id.clone());
    b.launched_by = Some(parent.id.clone());
    let mut list = vec![parent, a, b];
    let roots = |list: &[Meta]| {
        crate::family::families(list)
            .into_iter()
            .map(|f| SideRow::Conversation(Box::new(f)))
            .collect()
    };
    let mut closed = std::collections::HashSet::new();
    let (old, _, _) = expand_list(roots(&list), &list, &mut closed, None, false, None);
    assert_eq!(names(&old), ["parent", "b", "a"]);
    list[1].updated = 10;
    let mut new = family("new", 20).latest;
    new.launched_by = Some("parent".into());
    list.push(new);
    let (held, _, _) = expand_list(roots(&list), &list, &mut closed, None, false, Some(&old));
    assert_eq!(names(&held), ["parent", "b", "a"]);
    let (fresh, _, _) = expand_list(roots(&list), &list, &mut closed, None, false, None);
    assert_eq!(names(&fresh), ["parent", "new", "a", "b"]);
    // Detaching a child gives it a normal top-level row without copying its conversation.
    list[1].launched_by = None;
    let (detached, nodes, _) = expand_list(roots(&list), &list, &mut closed, None, false, None);
    assert_eq!(names(&detached), ["a", "parent", "new", "b"]);
    assert_eq!(nodes["a"].depth, 0);
    assert!(nodes["a"].parent.is_none());
}
