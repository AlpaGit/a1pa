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

fn none_more(_: &Path) -> bool {
    false
}

fn laid(families: &[Placed], grouping: Grouping) -> Vec<Row> {
    let choices = Choices {
        section: &none,
        project: &all_open,
        pinned: &[],
        more: &none_more,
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
    // By status, the rooms after the statuses; a pinned one goes by its status.
    assert_eq!(
        laid(&families, Grouping::Status),
        vec![
            heading(Section::Done, 2, true),
            Row::Family(3),
            Row::Family(0),
            heading(Section::Rooms, 2, true),
            Row::Family(2),
            Row::Family(1),
        ]
    );
}

/// Projects hold their active conversations, each project in the order it was made (its oldest
/// conversation, a snoozed one too) whatever its activity, a working one in its place; the ones
/// with no folder follow; snoozed and settled go to the bottom.
#[test]
fn conversations_go_under_their_project() {
    let (app, site) = (Path::new("C:/work/app"), Path::new("C:/work/site"));
    let families = [
        Placed {
            project: Some(app),
            created: NOW - 6 * DAY,
            ..at(NOW - 3 * DAY)
        },
        Placed {
            project: Some(site),
            working: true,
            created: NOW - 8 * DAY,
            ..at(NOW - DAY)
        },
        at(NOW - 2 * DAY),
        Placed {
            project: Some(app),
            waiting: true,
            created: NOW - 7 * DAY,
            ..at(NOW - 4 * DAY)
        },
        Placed {
            project: Some(app),
            snoozed: Some(NOW + DAY),
            created: NOW - 20 * DAY,
            ..at(NOW)
        },
    ];
    assert_eq!(
        laid(&families, Grouping::Projects),
        vec![
            heading(Section::Projects, 2, true),
            Row::Project {
                key: app.into(),
                count: 2,
                open: true,
                urgent: Some(Urgent::Waiting),
            },
            Row::Family(0),
            Row::Family(3),
            Row::Project {
                key: site.into(),
                count: 1,
                open: true,
                urgent: Some(Urgent::Working),
            },
            Row::Family(1),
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
        more: &none_more,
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
    assert!(matches!(&rows[k + 1], Row::Project { key, .. } if key == site));
}

/// Projects born at the same moment keep the order of their paths, whichever was active last.
#[test]
fn projects_born_together_keep_their_paths_order() {
    let (a, b) = (Path::new("C:/work/a"), Path::new("C:/work/b"));
    let born = NOW - 5 * DAY;
    let families = [
        Placed {
            project: Some(b),
            created: born,
            ..at(NOW - DAY)
        },
        Placed {
            project: Some(a),
            created: born,
            ..at(NOW - 2 * DAY)
        },
    ];
    let project = |key: &Path| Row::Project {
        key: key.into(),
        count: 1,
        open: true,
        urgent: None,
    };
    assert_eq!(
        laid(&families, Grouping::Projects),
        vec![
            heading(Section::Projects, 2, true),
            project(a),
            Row::Family(1),
            project(b),
            Row::Family(0),
        ]
    );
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
        urgent: None,
    };
    let pinned = [(app, 1), (old, 2)];
    let choices = Choices {
        section: &none,
        project: &all_open,
        pinned: &pinned,
        more: &none_more,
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

/// By status: what needs the user, what failed, what ended unseen, what works, the rest, each
/// with its pinned first; a snoozed conversation that waits for the user comes back early, one
/// past its time is back; settled by hand stays settled.
#[test]
fn the_list_by_status_has_its_sections() {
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
        Placed {
            failed_unseen: true,
            ..at(NOW - 4 * DAY)
        },
        Placed {
            done_unseen: true,
            ..at(NOW - 5 * DAY)
        },
        Placed {
            pinned: Some(1),
            ..at(NOW - 6 * DAY)
        },
        Placed {
            working: true,
            done_unseen: true,
            ..at(NOW - 7 * 3_600_000)
        },
    ];
    assert_eq!(
        laid(&families, Grouping::Status),
        vec![
            heading(Section::Yours, 1, true),
            Row::Family(2),
            heading(Section::Failed, 1, true),
            Row::Family(6),
            heading(Section::Review, 1, true),
            Row::Family(7),
            heading(Section::Working, 2, true),
            Row::Family(1),
            Row::Family(9),
            heading(Section::Done, 3, true),
            Row::Family(8),
            Row::Family(0),
            Row::Family(3),
            heading(Section::Snoozed, 1, false),
            heading(Section::Settled, 1, false),
        ]
    );
}

/// A project shows its latest conversations, then only those still to see and the one shown,
/// "Show more" saying how many it hides; open, it shows them all, then "Show less". Those
/// sharing a working copy come together under the copy's line.
#[test]
fn a_long_project_shows_more_on_demand_and_groups_a_shared_copy() {
    let (app, copy) = (Path::new("C:/work/app"), Path::new("C:/data/copies/calm"));
    let mut families: Vec<Placed> = (0..10)
        .map(|k| Placed {
            project: Some(app),
            ..at(NOW - (k + 1) * 60_000)
        })
        .collect();
    families[8].working = true;
    families[9].shown = true;
    let project = |count, urgent| Row::Project {
        key: app.into(),
        count,
        open: true,
        urgent,
    };
    let mut folded = vec![
        heading(Section::Projects, 1, true),
        project(10, Some(Urgent::Working)),
    ];
    folded.extend((0..7).map(Row::Family));
    folded.extend([
        Row::Family(8),
        Row::Family(9),
        Row::More {
            key: app.into(),
            hidden: 1,
            open: false,
        },
    ]);
    assert_eq!(laid(&families, Grouping::Projects), folded);
    let open_more = |_: &Path| true;
    let choices = Choices {
        section: &none,
        project: &all_open,
        pinned: &[],
        more: &open_more,
    };
    // Open: its button stays where it was, the row it showed comes after it.
    let rows_open = rows(&families, Grouping::Projects, 7, NOW, &choices);
    assert_eq!(rows_open.len(), 2 + 10 + 1);
    assert_eq!(
        rows_open[rows_open.len() - 2..],
        [
            Row::More {
                key: app.into(),
                hidden: 1,
                open: true,
            },
            Row::Family(7)
        ]
    );
    // Two of the first three share a copy: its line where the first comes, both under it.
    families[1].copy = Some(copy);
    families[2].copy = Some(copy);
    assert_eq!(
        laid(&families[..3], Grouping::Projects),
        vec![
            heading(Section::Projects, 1, true),
            project(3, None),
            Row::Family(0),
            Row::Copy {
                copy: copy.into(),
                count: 2,
            },
            Row::InCopy(1),
            Row::InCopy(2),
        ]
    );
}

/// When a row was last active, compact, then its date past a week; in a sentence for a card.
#[test]
fn a_rows_time_reads_compact_then_as_its_date() {
    crate::lang::set(crate::lang::Lang::En);
    let min = 60_000;
    assert_eq!(said::row_time(NOW - 20_000, NOW), "");
    assert_eq!(said::row_time(NOW - 5 * min, NOW), "5m");
    assert_eq!(said::row_time(NOW - 3 * 60 * min, NOW), "3h");
    assert_eq!(said::row_time(NOW - 2 * DAY, NOW), "2d");
    assert!(
        said::row_time(NOW - 9 * DAY, NOW)
            .chars()
            .any(|c| c.is_ascii_alphabetic())
    );
    assert_eq!(said::row_time_sentence(NOW - 5 * min, NOW), "5m ago");
    assert_eq!(said::row_time_sentence(NOW, NOW), "just now");
    // A date says itself, without "ago", in either language.
    crate::lang::set(crate::lang::Lang::Fr);
    let date = said::row_time(NOW - 9 * DAY, NOW);
    assert!(
        date.chars().next().is_some_and(|c| c.is_ascii_digit()),
        "{date}"
    );
    assert_eq!(said::row_time_sentence(NOW - 9 * DAY, NOW), date);
    assert_eq!(said::row_time_sentence(NOW - 5 * min, NOW), "il y a 5 min");
    crate::lang::set(crate::lang::Lang::En);
}

/// What waits for the user is never out of sight: not settled; what works is never settled for
/// its inactivity; one brought back from the settled ones counts its inactivity from then.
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
        laid(&families, Grouping::Status),
        vec![
            heading(Section::Yours, 2, true),
            Row::Family(0),
            Row::Family(2),
            heading(Section::Working, 1, true),
            Row::Family(1),
            heading(Section::Done, 1, true),
            Row::Family(3),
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
