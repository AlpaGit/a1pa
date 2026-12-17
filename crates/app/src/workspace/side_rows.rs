//! The list's rows, laid out by the engine's sections (`alpaa_engine::sections`, the same in the
//! terminal and on the phone): by project (Pinned, the projects with their conversations, those
//! sharing a working copy under its line, "Show more" past the latest; the conversations with no
//! folder, then Snoozed and Settled, folded), or by status (Needs you, Failed, To review,
//! Working, Done, Snoozed, Settled). Without any project, the list is the one it always was: the
//! pinned, then the others under their day headings, which the window puts in that stretch.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

use alpaa_engine::projects::Projects;
use alpaa_engine::sections::{self, Choices, Grouping, Placed, Row, Section, Urgent};
use alpaa_engine::subchats::track::Tracks;
use alpaa_engine::unseen::Unseen;

use crate::family::{Family, FamilyRef};
use crate::model::Model;
use crate::strings as s;

/// A row of the list.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum SideRow {
    /// A day heading, in the stretch of conversations by recency with no section above it.
    Heading(&'static str),
    /// A section's heading: how many it holds, and whether it is open.
    Section {
        section: Section,
        count: usize,
        open: bool,
    },
    /// A project: its key and the name shown, how many conversations it holds, whether it is
    /// open, and the most pressing of what it holds (its corner says it, folded).
    Project {
        key: PathBuf,
        name: String,
        count: usize,
        open: bool,
        urgent: Option<Urgent>,
    },
    /// A working copy several conversations of a project share: its folder and branch, and how
    /// many conversation rows follow under it.
    Copy {
        copy: PathBuf,
        branch: String,
        count: usize,
    },
    /// A project's "Show more": how many it hides, whether they show.
    More {
        key: PathBuf,
        hidden: usize,
        open: bool,
    },
    /// A conversation (its family of branches).
    Conversation(Box<Family>),
}

impl SideRow {
    /// The key the keyboard's cursor stops at it by: a family's root, a section's or a
    /// project's own (never taken for a root: a root has no colon).
    pub fn stop(&self) -> Option<String> {
        match self {
            // Owned: the cursor keeps it across lists.
            SideRow::Conversation(f) => Some(f.root.clone()),
            SideRow::Section { section, .. } => Some(format!("section:{section:?}")),
            SideRow::Project { key, .. } => Some(format!("project:{}", key.display())),
            SideRow::More { key, .. } => Some(format!("more:{}", key.display())),
            SideRow::Heading(_) | SideRow::Copy { .. } => None,
        }
    }
}

/// What lays the list out: its grouping, the days after which an inactive conversation is
/// settled, the time now, the sections opened or closed by the user, the projects whose "Show
/// more" is open.
pub(super) struct Layout<'a> {
    pub grouping: Grouping,
    pub days: u32,
    pub now: i64,
    pub open: &'a HashMap<Section, bool>,
    pub more: &'a HashSet<PathBuf>,
}

/// Each family's project: the one of its active branch's first folder; in a working copy, the
/// repository it was made from.
pub(super) fn projects_of(families: &[FamilyRef<'_>], model: &Model) -> Vec<Option<PathBuf>> {
    families
        .iter()
        // Owned: the placings borrow them while the families move on (a short path each).
        .map(|f| {
            let meta = model.family_meta_ref(f);
            let folder = match meta.in_copy() {
                Some(copy) => &copy.repo,
                None => meta.folders.first()?,
            };
            Some(model.projects.of(folder).to_path_buf())
        })
        .collect()
}

/// What the sections know of each family: its project (`projects`, in the same order), pin,
/// activity, work, wait, snooze. Reuses the caller's `tracks`.
pub(super) fn placed<'a>(
    families: &'a [FamilyRef<'a>],
    projects: &'a [Option<PathBuf>],
    model: &'a Model,
    tracks: &Tracks<'a>,
) -> Vec<Placed<'a>> {
    let risen = tracks.risen(&model.list, |m| crate::composer::state_of(model, m).calls());
    // Borrowed visible launchers (at most a handful of open panes): a selected child keeps its
    // parent above "Show more" too.
    let shown: HashSet<&str> = model
        .current
        .as_deref()
        .into_iter()
        .chain(model.panes.convs())
        .filter(|id| model.meta(id).is_some())
        .map(|id| tracks.top(id))
        .collect();
    // Allocated: one compact `Placed` descriptor per live family, required by `sections::rows`.
    families
        .iter()
        .zip(projects)
        .map(|(f, project)| Placed {
            project: project.as_deref(),
            shown: f.members.iter().any(|&m| shown.contains(m)),
            ..place_of(f, model, &risen)
        })
        .collect()
}

/// The conversations of the list under which something calls the user in a track, at any depth:
/// used by one-off lookups such as opening a row's context menu (`row_menu`).
pub(super) fn risen(model: &Model) -> HashSet<&str> {
    Tracks::new(&model.list).risen(&model.list, |m| crate::composer::state_of(model, m).calls())
}

/// What the sections know of one family, its project aside: pin, activity, work, wait, snooze,
/// a turn ended unseen, its working copy, whether it shows.
/// `risen`: what calls the user in the tracks.
pub(super) fn place_of<'a>(
    f: &FamilyRef<'a>,
    model: &'a Model,
    risen: &HashSet<&str>,
) -> Placed<'a> {
    let members = f.members.as_slice();
    let threads = || members.iter().filter_map(|&m| model.threads.get(m));
    let target = model.family_member_ref(f);
    let meta = model.family_meta_ref(f);
    let unseen = model.seen.of(target);
    // A question or a goal waiting on any branch calls the user from the row, whichever branch
    // it opens.
    let asks = |m: &alpaa_engine::conversations::Meta| {
        alpaa_engine::goal::waits_for_user(m.goal.as_ref())
            || alpaa_engine::questions::waits_for_user(m)
    };
    let metas_ask = match members.len() {
        1 => asks(meta),
        _ => members.iter().filter_map(|&m| model.meta(m)).any(asks),
    };
    Placed {
        project: None,
        pinned: f.pinned,
        created: f.created,
        updated: meta.updated,
        working: threads().any(|t| t.running()),
        waiting: threads().any(|t| t.asks.waits() || t.failure.is_some())
            || metas_ask
            // What waits for the user in a track, not in the list, rises here.
            || members.iter().any(|&m| risen.contains(m)),
        snoozed: meta.snoozed,
        settled: meta.settled,
        back: meta.back,
        room: meta.room.is_some(),
        failed_unseen: unseen == Some(Unseen::Failed),
        done_unseen: unseen == Some(Unseen::Finished),
        copy: meta.in_copy().map(|c| c.path.as_path()),
        shown: members
            .iter()
            .any(|&m| model.current.as_deref() == Some(m) || model.shown(m)),
    }
}

/// The projects pinned, since when: a few, gathered once per list made.
fn pinned_projects(projects: &Projects) -> Vec<(&std::path::Path, i64)> {
    projects
        .states
        .iter()
        .filter_map(|(key, s)| Some((key.as_path(), s.pinned?)))
        .collect()
}

/// Every family in the order the list lays them out with every section and project open, each
/// with the section it is under: where a key that goes through the list looks (the next turn
/// ended unseen), and where a conversation opened from elsewhere is hidden.
pub(super) fn unfolded(
    placed: &[Placed],
    projects: &Projects,
    layout: &Layout,
) -> Vec<(usize, Option<Section>)> {
    let pinned = pinned_projects(projects);
    let choices = Choices {
        section: &|_| Some(true),
        project: &|_| true,
        pinned: &pinned,
        more: &|_| true,
    };
    let rows = sections::rows(placed, layout.grouping, layout.days, layout.now, &choices);
    // The section above, and how many of its rows are still to come (inside the projects, every
    // one is; past them, the stretch by recency has no section).
    let (mut under, mut left, mut in_projects) = (None, 0usize, false);
    // One entry per family, made when asked (a key pressed, a conversation opened).
    rows.into_iter()
        .filter_map(|row| match row {
            Row::Section { section, count, .. } => {
                in_projects = section == Section::Projects;
                left = if in_projects { 0 } else { count };
                under = Some(section);
                None
            }
            Row::Family(k) | Row::InCopy(k) if in_projects || left > 0 => {
                left = left.saturating_sub(1);
                Some((k, under))
            }
            Row::Family(k) | Row::InCopy(k) => Some((k, None)),
            Row::Project { .. } | Row::Copy { .. } | Row::More { .. } => None,
        })
        .collect()
}

/// The rows of `families` (with what the sections know of them, `placed`), as `layout` and
/// the projects say. Only rows that actually appear are materialized into owned `Family` values.
pub(super) fn grouped(
    families: &[FamilyRef<'_>],
    placed: &[Placed],
    projects: &Projects,
    layout: &Layout,
) -> Vec<SideRow> {
    let section = |s: Section| layout.open.get(&s).copied();
    let project = |key: &std::path::Path| !projects.states.get(key).is_some_and(|s| s.closed);
    let pinned = pinned_projects(projects);
    let more = |key: &std::path::Path| layout.more.contains(key);
    let choices = Choices {
        section: &section,
        project: &project,
        pinned: &pinned,
        more: &more,
    };
    let rows = sections::rows(placed, layout.grouping, layout.days, layout.now, &choices);
    // The day of the layout's own moment: the headings and the sections read the same clock.
    let today = chrono::DateTime::from_timestamp_millis(layout.now)
        .map_or_else(chrono::Local::now, |t| t.with_timezone(&chrono::Local))
        .date_naive();
    let mut out = Vec::with_capacity(rows.len() + 4);
    // Rows still to come under the last heading; inside the projects, every one is.
    let (mut left, mut in_projects) = (0usize, false);
    let mut day: Option<&'static str> = None;
    for row in rows {
        match row {
            Row::Section {
                section,
                count,
                open,
            } => {
                in_projects = section == Section::Projects;
                left = if open && !in_projects { count } else { 0 };
                out.push(SideRow::Section {
                    section,
                    count,
                    open,
                });
            }
            Row::Project {
                key,
                count,
                open,
                urgent,
                ..
            } => {
                left = if open { count } else { 0 };
                out.push(SideRow::Project {
                    name: projects.name(&key),
                    key,
                    count,
                    open,
                    urgent,
                });
            }
            Row::Copy { copy, count } => {
                // Its branch, as the first of its conversations' records says it (always found:
                // the row comes from these records).
                let branch = families
                    .iter()
                    .filter_map(|f| f.latest.in_copy())
                    .find(|c| c.path == copy)
                    // Owned: the row keeps it (a branch name, once per list made).
                    .map(|c| c.branch.clone())
                    .unwrap_or_default();
                out.push(SideRow::Copy {
                    copy,
                    branch,
                    count,
                });
            }
            Row::More { key, hidden, open } => out.push(SideRow::More { key, hidden, open }),
            Row::Family(k) | Row::InCopy(k) => {
                let Some(f) = families.get(k) else {
                    continue;
                };
                if left > 0 || in_projects {
                    left = left.saturating_sub(1);
                } else {
                    // The stretch by recency: under its day headings, matching `placed`'s order.
                    let updated = placed.get(k).map_or(f.latest.updated, |p| p.updated);
                    let label = day_of(updated, today);
                    if day != Some(label) {
                        day = Some(label);
                        out.push(SideRow::Heading(label));
                    }
                }
                // Materialized: only rows actually shown clone their `Meta`, never folded ones.
                out.push(SideRow::Conversation(Box::new(f.to_owned_family())));
            }
        }
    }
    out
}

/// The day heading of a conversation last active at `updated`: today, yesterday, this week,
/// this month, older.
fn day_of(updated: i64, today: chrono::NaiveDate) -> &'static str {
    let day = chrono::DateTime::from_timestamp_millis(updated)
        .map(|d| d.with_timezone(&chrono::Local).date_naive())
        .unwrap_or(today);
    match (today - day).num_days() {
        ..=0 => s::today_group(),
        1 => s::yesterday_group(),
        2..=7 => s::week_group(),
        8..=30 => s::month_group(),
        _ => s::older_group(),
    }
}
