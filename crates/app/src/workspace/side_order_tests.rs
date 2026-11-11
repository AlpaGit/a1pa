use std::collections::HashMap;
use std::path::PathBuf;

use alpaa_engine::conversations::Meta;
use alpaa_engine::projects::Projects;
use alpaa_engine::sections::{Grouping, Placed, Section};

use super::*;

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
            smart: Default::default(),
            review: None,
            to_project: false,
            by_hand: false,
            sending: Vec::new(),
            profile: None,
            goal: None,
            launched_by: None,
            reviewer: false,
            answer_to: Vec::new(),
            run: None,
            mail: Vec::new(),
            wakes: Vec::new(),
            prompt: 0,
            questions: Vec::new(),
            auto_answers: None,
            room: None,
            carries_on: None,
            plan: None,
        },
        pinned: None,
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
        now: chrono::Utc::now().timestamp_millis(),
        open: &open,
    };
    grouped(families, &placed, &Projects::default(), &layout)
}

/// With no project, the list is the one it always was: the pinned under their section, then
/// the others under their day headings; with projects, those go under their project, the others
/// under Conversations, with no day heading; flat, under Active.
#[test]
fn the_list_takes_its_sections_and_its_days_where_no_section_heads() {
    let _lang = crate::strings::tests::in_lang(alpaa_engine::lang::Lang::En);
    let now = chrono::Utc::now().timestamp_millis();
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
        names(&rows(&list, &with, Grouping::Flat)),
        ["[Pinned 1+]", "p", "[Active 2+]", "a", "b"]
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
    let rows = held(&old, fresh.clone(), &shown(&fresh), Some("a"));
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
        names(&held(&old, fresh.clone(), &shown(&fresh), Some("a"))),
        ["#Today", "a", "b", "#Yesterday", "c", "[Settled 2]", "d"]
    );
    assert_eq!(
        names(&held(&old, fresh.clone(), &shown(&fresh), Some("d"))),
        ["#Today", "d", "a", "b", "#Yesterday", "c", "[Settled 2]"]
    );

    // c to the trash: its heading goes with it.
    let fresh = vec![family("a", 30), family("b", 20)];
    assert_eq!(
        names(&held(&old, fresh.clone(), &shown(&fresh), Some("a"))),
        ["#Today", "a", "b", "[Settled 2]"]
    );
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
        names(&held(&old, families, &now, Some("a"))),
        ["#Today", "a", "[Settled 2]"]
    );
}

/// Every section and project open, the list's order with the section each family is under (the
/// key to the next turn ended unseen goes into folded ones); a folded project holds the ids of
/// its own conversations, for its mark, and never a settled one of its folder.
#[test]
fn the_unfolded_order_reaches_folded_sections_and_a_folded_project_holds_its_own() {
    let now = chrono::Utc::now().timestamp_millis();
    let list = vec![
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
    };
    assert_eq!(
        unfolded(&placed, &Projects::default(), &layout),
        [
            (0, Some(Section::Projects)),
            (1, Some(Section::Projects)),
            (2, Some(Section::Settled))
        ]
    );
    let open = HashMap::new();
    let mut closed = Projects::default();
    closed.states.insert(
        PathBuf::from("/work/app"),
        alpaa_engine::projects::ProjectState {
            closed: true,
            ..Default::default()
        },
    );
    let layout = Layout {
        grouping: Grouping::Projects,
        days: 7,
        now,
        open: &open,
    };
    let rows = grouped(&list, &placed, &closed, &layout);
    let held = rows.iter().find_map(|r| match r {
        SideRow::Project { held, .. } => Some(held.clone()),
        _ => None,
    });
    assert_eq!(held, Some(vec!["a".to_string(), "b".to_string()]));
}
