//! The Projects section of the list (`sections`): each project and its rows.

use std::path::Path;

use super::{Choices, Placed, Row, SHOWN, Section, Urgent};

/// The Projects section: the pinned projects first, the latest pinned on top, then each project
/// in the order it was made (its oldest conversation's birth), so that a project keeps its place
/// whatever moves in it, its conversations by recency (`ks` comes sorted so); last, quieter, the
/// pinned projects none of whose conversations is active (they hold none here).
pub(super) fn projects(
    out: &mut Vec<Row>,
    families: &[Placed],
    ks: &[usize],
    open: bool,
    choices: &Choices,
) {
    let pin = |key: &Path| {
        choices
            .pinned
            .iter()
            .find(|(p, _)| *p == key)
            .map(|&(_, at)| at)
    };
    // Each project and its conversations, in the order its first (latest) one comes.
    let mut groups: Vec<(&Path, Vec<usize>)> = Vec::new();
    for &k in ks {
        let Some(key) = families[k].project else {
            continue;
        };
        match groups.iter_mut().find(|(g, _)| *g == key) {
            Some((_, v)) => v.push(k),
            // One list per project, of its conversations shown.
            None => groups.push((key, vec![k])),
        }
    }
    // When each project was made: the birth of its oldest conversation among all of them
    // (settled and snoozed ones too), read once per project.
    let born = |key: &Path| {
        families
            .iter()
            .filter(|p| p.project == Some(key))
            .map(|p| p.created)
            .min()
    };
    // Projects born at the same moment take the order of their paths, never that of their
    // activity, which the groups came in.
    groups
        .sort_by_cached_key(|&(key, _)| (std::cmp::Reverse(pin(key)), born(key), key.as_os_str()));
    // The few pinned projects with nothing active, apart to be sorted.
    let mut idle: Vec<(&Path, i64)> = choices
        .pinned
        .iter()
        .filter(|(key, _)| groups.iter().all(|(g, _)| g != key))
        .copied()
        .collect();
    idle.sort_by_key(|&(_, at)| std::cmp::Reverse(at));
    out.push(Row::Section {
        section: Section::Projects,
        count: groups.len() + idle.len(),
        open,
    });
    if !open {
        return;
    }
    for (key, members) in groups {
        let shown = (choices.project)(key);
        out.push(Row::Project {
            // Owned: the row outlives the families it was read from.
            key: key.to_path_buf(),
            count: members.len(),
            open: shown,
            urgent: members
                .iter()
                .filter_map(|&k| Urgent::of(&families[k]))
                .min(),
        });
        if shown {
            project_rows(out, families, key, &members, (choices.more)(key));
        }
    }
    out.extend(idle.into_iter().map(|(key, _)| Row::Project {
        // Owned: the row outlives the choices it was read from.
        key: key.to_path_buf(),
        count: 0,
        open: (choices.project)(key),
        urgent: None,
    }));
}

/// An open project's rows: its conversations by recency, those sharing a working copy together
/// under the copy's line where the first of them comes; past `SHOWN`, only those still to see
/// and the one shown; then its "Show more" when it hides some, and once open (`more`), the rows
/// it shows after it.
fn project_rows(
    out: &mut Vec<Row>,
    families: &[Placed],
    key: &Path,
    members: &[usize],
    more: bool,
) {
    // What "Show more" hides: past the first `SHOWN`, those not still to see, never the one
    // shown; with it open, nothing.
    let behind = |i: usize, k: usize| i >= SHOWN && !families[k].pending() && !families[k].shown;
    let hidden = members
        .iter()
        .enumerate()
        .filter(|&(i, &k)| behind(i, k))
        .count();
    let seen = |i: usize, k: usize| more || !behind(i, k);
    let shared = |copy: &Path| {
        members
            .iter()
            .filter(|&&k| families[k].copy == Some(copy))
            .count()
            > 1
    };
    // The copies whose line is drawn, each once (a few); with "Show more" open, the rows it
    // showed, after its button (a few indices), so the button stays where it was clicked.
    let mut drawn: Vec<&Path> = Vec::new();
    let mut after: Vec<usize> = Vec::new();
    for (i, &k) in members.iter().enumerate() {
        let copy = families[k].copy.filter(|c| shared(c));
        match copy {
            Some(copy) if drawn.contains(&copy) => {}
            Some(copy) => {
                drawn.push(copy);
                // Its conversations, in sight or not: they come with their line, all together.
                let under: Vec<usize> = members
                    .iter()
                    .enumerate()
                    .filter(|&(j, &m)| families[m].copy == Some(copy) && seen(j, m))
                    .map(|(_, &m)| m)
                    .collect();
                if under.is_empty() {
                    continue;
                }
                out.push(Row::Copy {
                    // Owned: the row outlives the families it was read from.
                    copy: copy.to_path_buf(),
                    count: under.len(),
                });
                out.extend(under.into_iter().map(Row::InCopy));
            }
            None if behind(i, k) && more => after.push(k),
            None if seen(i, k) => out.push(Row::Family(k)),
            None => {}
        }
    }
    if hidden > 0 {
        out.push(Row::More {
            // Owned: as above.
            key: key.to_path_buf(),
            hidden,
            open: more,
        });
    }
    out.extend(after.into_iter().map(Row::Family));
}
