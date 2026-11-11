use std::path::Path;

use super::*;

const DAY: i64 = 86_400_000;
const NOW: i64 = 100 * DAY;

fn none(_: Section) -> Option<bool> {
    None
}

fn all_open(_: &Path) -> bool {
    true
}

fn laid(families: &[Placed], grouping: Grouping) -> Vec<Row> {
    let choices = Choices {
        section: &none,
        project: &all_open,
        pinned: &[],
    };
    rows(families, grouping, 7, NOW, &choices)
}

fn at(updated: i64) -> Placed<'static> {
    Placed {
        updated,
        ..Placed::default()
    }
}

fn heading(section: Section, count: usize, open: bool) -> Row {
    Row::Section {
        section,
        count,
        open,
    }
}

/// Without any project, the list is the one it always was: the pinned, then the others by
/// recency with no heading; the inactive ones settled, folded, at the bottom.
#[test]
fn without_a_project_the_list_stays_as_it_was() {
    let families = [
        at(NOW - DAY),
        Placed {
            pinned: Some(5),
            ..at(NOW - 30 * DAY)
        },
        at(NOW - 2 * DAY),
        at(NOW - 20 * DAY),
    ];
    assert_eq!(
        laid(&families, Grouping::Projects),
        vec![
            heading(Section::Pinned, 1, true),
            Row::Family(1),
            Row::Family(0),
            Row::Family(2),
            heading(Section::Settled, 1, false),
        ]
    );
}

/// The rooms at hand have their own section after the pinned, in either layout; a pinned room
/// stays with the pinned.
#[test]
fn rooms_have_their_own_section() {
    let room = |updated| Placed {
        room: true,
        ..at(updated)
    };
    let families = [
        at(NOW - DAY),
        room(NOW - 2 * DAY),
        room(NOW),
        Placed {
            pinned: Some(5),
            ..room(NOW - 3 * DAY)
        },
    ];
    let rooms = vec![
        heading(Section::Pinned, 1, true),
        Row::Family(3),
        heading(Section::Rooms, 2, true),
        Row::Family(2),
        Row::Family(1),
    ];
    let mut by_project = rooms.clone();
    by_project.push(Row::Family(0));
    assert_eq!(laid(&families, Grouping::Projects), by_project);
    let mut flat = rooms;
    flat.extend([heading(Section::Active, 1, true), Row::Family(0)]);
    assert_eq!(laid(&families, Grouping::Flat), flat);
}

/// Projects hold their active conversations, each project by its latest activity, a working
/// one in its place; the ones with no folder follow; snoozed and settled go to the bottom.
#[test]
fn conversations_go_under_their_project() {
    let (app, site) = (Path::new("C:/work/app"), Path::new("C:/work/site"));
    let families = [
        Placed {
            project: Some(app),
            ..at(NOW - 3 * DAY)
        },
        Placed {
            project: Some(site),
            working: true,
            ..at(NOW - DAY)
        },
        at(NOW - 2 * DAY),
        Placed {
            project: Some(app),
            waiting: true,
            ..at(NOW - 4 * DAY)
        },
        Placed {
            project: Some(app),
            snoozed: Some(NOW + DAY),
            ..at(NOW)
        },
    ];
    assert_eq!(
        laid(&families, Grouping::Projects),
        vec![
            heading(Section::Projects, 2, true),
            Row::Project {
                key: site.into(),
                count: 1,
                open: true,
                waiting: 0
            },
            Row::Family(1),
            Row::Project {
                key: app.into(),
                count: 2,
                open: true,
                waiting: 1
            },
            Row::Family(0),
            Row::Family(3),
            heading(Section::Conversations, 1, true),
            Row::Family(2),
            heading(Section::Snoozed, 1, false),
        ]
    );
    // A closed project says how many it holds, and shows none of them.
    let closed = |p: &Path| p != app;
    let choices = Choices {
        section: &none,
        project: &closed,
        pinned: &[],
    };
    let rows = rows(&families, Grouping::Projects, 7, NOW, &choices);
    let k = rows
        .iter()
        .position(|r| matches!(r, Row::Project { key, .. } if key == app))
        .expect("the project");
    assert!(matches!(
        &rows[k],
        Row::Project {
            open: false,
            count: 2,
            ..
        }
    ));
    assert_eq!(rows[k + 1], heading(Section::Conversations, 1, true));
    // What it holds, for its mark: its active and working ones, not the snoozed one.
    let held: Vec<usize> = (0..families.len())
        .filter(|&k| held_by(&families[k], app, 7, NOW))
        .collect();
    assert_eq!(held, [0, 3]);
}

/// A pinned project comes first, before one more recently active; a pinned project with nothing
/// active stays, after the others, holding none; with only such a project, the section shows.
#[test]
fn pinned_projects_come_first_and_stay() {
    let (app, site, old) = (
        Path::new("C:/work/app"),
        Path::new("C:/work/site"),
        Path::new("C:/work/old"),
    );
    let families = [
        Placed {
            project: Some(site),
            ..at(NOW - DAY)
        },
        Placed {
            project: Some(app),
            ..at(NOW - 2 * DAY)
        },
        Placed {
            project: Some(old),
            ..at(NOW - 30 * DAY)
        },
    ];
    let project = |key: &Path, count| Row::Project {
        key: key.into(),
        count,
        open: true,
        waiting: 0,
    };
    let pinned = [(app, 1), (old, 2)];
    let choices = Choices {
        section: &none,
        project: &all_open,
        pinned: &pinned,
    };
    assert_eq!(
        rows(&families, Grouping::Projects, 7, NOW, &choices),
        vec![
            heading(Section::Projects, 3, true),
            project(app, 1),
            Row::Family(1),
            project(site, 1),
            Row::Family(0),
            project(old, 0),
            heading(Section::Settled, 1, false),
        ]
    );
    let only = [Placed {
        project: Some(old),
        ..at(NOW - 30 * DAY)
    }];
    let rows = rows(&only, Grouping::Projects, 7, NOW, &choices);
    assert_eq!(rows[0], heading(Section::Projects, 2, true));
}

/// Flat: Pinned, Active, Working folded, Snoozed, Settled; a snoozed conversation that waits
/// for the user comes back early, one past its time is back; settled by hand stays settled.
#[test]
fn the_flat_list_has_the_working_and_waiting_sections() {
    let families = [
        at(NOW - DAY),
        Placed {
            working: true,
            ..at(NOW)
        },
        Placed {
            snoozed: Some(NOW + DAY),
            waiting: true,
            ..at(NOW - 3 * DAY)
        },
        Placed {
            snoozed: Some(NOW - 1),
            ..at(NOW - 2 * DAY)
        },
        Placed {
            settled: true,
            ..at(NOW)
        },
        Placed {
            snoozed: Some(NOW + 2 * DAY),
            ..at(NOW)
        },
    ];
    assert_eq!(
        laid(&families, Grouping::Flat),
        vec![
            heading(Section::Active, 3, true),
            Row::Family(0),
            Row::Family(3),
            Row::Family(2),
            heading(Section::Working, 1, false),
            heading(Section::Snoozed, 1, false),
            heading(Section::Settled, 1, false),
        ]
    );
}

/// What waits for the user is never out of sight: not among the working ones folded, nor
/// settled; what works is never settled for its inactivity; one brought back from the settled
/// ones counts its inactivity from then.
#[test]
fn what_waits_or_works_stays_in_sight() {
    let families = [
        Placed {
            working: true,
            waiting: true,
            ..at(NOW)
        },
        Placed {
            working: true,
            ..at(NOW - 30 * DAY)
        },
        Placed {
            waiting: true,
            settled: true,
            ..at(NOW - 30 * DAY)
        },
        Placed {
            back: Some(NOW - DAY),
            ..at(NOW - 30 * DAY)
        },
        at(NOW - 30 * DAY),
    ];
    assert_eq!(
        laid(&families, Grouping::Flat),
        vec![
            heading(Section::Active, 3, true),
            Row::Family(0),
            Row::Family(2),
            Row::Family(3),
            heading(Section::Working, 1, false),
            heading(Section::Settled, 1, false),
        ]
    );
    assert!(settled(&families[4], 7, NOW));
    assert!(!settled(&families[3], 7, NOW));
    assert!(!snoozed(&families[0], NOW));
}

/// A subfolder goes with its repository, a worktree with the repository it was made from, a
/// folder out of any repository is its own project.
#[test]
fn a_project_is_the_repository_a_folder_is_in() {
    let dir = tempfile::tempdir().expect("temp dir");
    let repo = dir.path().join("app");
    std::fs::create_dir_all(repo.join(".git/worktrees/fix")).expect("repo");
    std::fs::create_dir_all(repo.join("crates/core")).expect("subfolder");
    let tree = dir.path().join("app-fix");
    std::fs::create_dir_all(&tree).expect("worktree");
    let gitdir = repo.join(".git/worktrees/fix");
    std::fs::write(tree.join(".git"), format!("gitdir: {}\n", gitdir.display()))
        .expect("worktree link");
    let loose = dir.path().join("notes");
    std::fs::create_dir_all(&loose).expect("folder");
    assert_eq!(project_key(&repo), repo);
    assert_eq!(project_key(&repo.join("crates/core")), repo);
    assert_eq!(project_key(&tree), repo);
    // Unless a folder above the temporary one is a repository itself (a home kept in git).
    if dir.path().ancestors().all(|d| !d.join(".git").exists()) {
        assert_eq!(project_key(&loose), loose);
    }
}

/// A snooze ends an hour later, at the next 18:00, at the next 9:00, or on the next Monday at
/// 9:00, in the zone of the moment it was taken.
#[test]
fn a_snooze_ends_at_its_presets_moment() {
    use chrono::{FixedOffset, TimeZone};
    let zone = FixedOffset::east_opt(3600).unwrap();
    // Wednesday 2026-11-11, 10:30 in that zone.
    let now = zone.with_ymd_and_hms(2026, 11, 11, 10, 30, 0).unwrap();
    let at = |y, mo, d, h| {
        zone.with_ymd_and_hms(y, mo, d, h, 0, 0)
            .unwrap()
            .timestamp_millis()
    };
    assert_eq!(
        snooze_until(Snooze::Hour, &now),
        now.timestamp_millis() + 3_600_000
    );
    assert_eq!(snooze_until(Snooze::Evening, &now), at(2026, 11, 11, 18));
    assert_eq!(snooze_until(Snooze::Morning, &now), at(2026, 11, 12, 9));
    assert_eq!(snooze_until(Snooze::Monday, &now), at(2026, 11, 16, 9));
    // Past 18:00, the evening is the next one; before 9:00, the morning is this one; on a
    // Monday past 9:00, Monday is the next one.
    let late = zone.with_ymd_and_hms(2026, 11, 11, 20, 0, 0).unwrap();
    assert_eq!(snooze_until(Snooze::Evening, &late), at(2026, 11, 12, 18));
    let early = zone.with_ymd_and_hms(2026, 11, 11, 7, 0, 0).unwrap();
    assert_eq!(snooze_until(Snooze::Morning, &early), at(2026, 11, 11, 9));
    let monday = zone.with_ymd_and_hms(2026, 11, 16, 12, 0, 0).unwrap();
    assert_eq!(snooze_until(Snooze::Monday, &monday), at(2026, 11, 23, 9));
}
