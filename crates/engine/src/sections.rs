//! The conversation list's sections, the same in the window, the terminal and the phone.
//!
//! The rooms (`rooms`) come in their own section: after the pinned by project, after the
//! statuses by status.
//! By project (the default): Pinned; Projects, one entry per project (a linked folder, or the
//! root of the git repository it is in; a conversation in a working copy goes with its
//! repository) holding its active conversations, a working one staying there with its mark, the
//! projects the user pinned first (and kept, quieter, when nothing in them is active);
//! Conversations, those with no folder; then Snoozed and Settled, folded. A project shows its
//! `SHOWN` latest conversations, and past them only those still to see (at work, waiting for the
//! user, a turn not seen yet) and the one open; "Show more" shows the others. Conversations that
//! share one working copy (a conversation carried on in it, for one) come together under the
//! copy's own line. Without any project, the list is the one it always was: the pinned, then the
//! others by recency (the window puts its day headings in that stretch), then Snoozed and Settled.
//! By status: Needs you (waiting for the user), Failed (a turn failed, not seen yet), To review (a
//! turn ended, not seen yet), Working, Done, each with the pinned ones first, then the rooms, then
//! Snoozed and Settled, folded; a conversation goes where its row's mark says (waiting, a failure
//! not seen, at work, a finish not seen), so one at work with an earlier finish unseen is at work.
//! An empty section does not show.
//!
//! A snoozed conversation stays hidden until its time, unless it waits for the user (an
//! approval, a failure): it comes back early. A settled one was settled by hand, or has been
//! inactive for the delay of the settings (`pins::put_away`); writing in it brings it back.

use std::path::{Path, PathBuf};

/// The conversations a project shows before "Show more": the latest, and past them only those
/// still to see.
pub const SHOWN: usize = 7;

/// What the list knows of a conversation (a family, by its latest member) to place it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Placed<'a> {
    /// Its project: the root of the repository of its first folder (its working copy's
    /// repository), else that folder.
    pub project: Option<&'a Path>,
    /// When its root was pinned.
    pub pinned: Option<i64>,
    /// When its root was made (ms since the epoch): a project dates from its oldest one.
    pub created: i64,
    /// Its last activity (ms since the epoch).
    pub updated: i64,
    /// The agent works in it.
    pub working: bool,
    /// It waits for the user: an approval, a question, a failure to act on.
    pub waiting: bool,
    /// Snoozed until then (ms since the epoch).
    pub snoozed: Option<i64>,
    /// Settled by hand.
    pub settled: bool,
    /// Brought back from the settled ones then (ms since the epoch): the inactive delay counts
    /// from there, not from its last activity.
    pub back: Option<i64>,
    /// It is a room (`rooms`): at hand, it goes to the Rooms section.
    pub room: bool,
    /// A turn of it ended while the user looked elsewhere (`unseen`): failed, or finished.
    pub failed_unseen: bool,
    pub done_unseen: bool,
    /// The working copy it works in (the copy's own folder): conversations sharing one come
    /// together under it.
    pub copy: Option<&'a Path>,
    /// It is the conversation the interface shows: never hidden behind "Show more".
    pub shown: bool,
}

impl Placed<'_> {
    /// Whether it is still to see: at work, waiting for the user, a turn not seen yet. Past a
    /// project's `SHOWN`, these stay in sight.
    fn pending(&self) -> bool {
        self.working || self.waiting || self.failed_unseen || self.done_unseen
    }
}

/// How the list is laid out (`Config::list_grouping`). The flat layout of earlier versions reads
/// as the one by status, which took its place.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Grouping {
    #[default]
    Projects,
    #[serde(alias = "flat")]
    Status,
}

/// A section of the list.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Section {
    Pinned,
    Rooms,
    Projects,
    Conversations,
    /// By status: waiting for the user.
    Yours,
    /// By status: a turn failed, not seen yet.
    Failed,
    /// By status: a turn ended, not seen yet.
    Review,
    /// By status: at work.
    Working,
    /// By status: the others.
    Done,
    Snoozed,
    Settled,
}

impl Section {
    /// Whether it starts folded: the ones out of the way.
    pub fn folded_at_first(self) -> bool {
        matches!(self, Section::Snoozed | Section::Settled)
    }
}

/// The most pressing of what a folded project holds, shown on its corner.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Urgent {
    /// A conversation waits for the user.
    Waiting,
    /// A turn failed, not seen yet.
    Failed,
    /// A conversation at work.
    Working,
    /// A turn ended, not seen yet.
    Unseen,
}

impl Urgent {
    /// What one conversation brings, the most pressing first.
    pub fn of(p: &Placed) -> Option<Urgent> {
        if p.waiting {
            Some(Urgent::Waiting)
        } else if p.failed_unseen {
            Some(Urgent::Failed)
        } else if p.working {
            Some(Urgent::Working)
        } else if p.done_unseen {
            Some(Urgent::Unseen)
        } else {
            None
        }
    }
}

/// A row of the list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Row {
    /// A section's heading: how many it holds, and whether it is open.
    Section {
        section: Section,
        count: usize,
        open: bool,
    },
    /// A project: its key, how many conversations it holds (none: a pinned project with nothing
    /// active), whether it is open, and the most pressing of what it holds.
    Project {
        key: PathBuf,
        count: usize,
        open: bool,
        urgent: Option<Urgent>,
    },
    /// A working copy several conversations of a project share (its folder), how many follow
    /// under it (`Row::InCopy`).
    Copy { copy: PathBuf, count: usize },
    /// A conversation, by its place in the input.
    Family(usize),
    /// A conversation under its working copy's line.
    InCopy(usize),
    /// A project's "Show more": how many of its conversations it hides, and whether they show
    /// ("Show less").
    More {
        key: PathBuf,
        hidden: usize,
        open: bool,
    },
}

/// What the user chose: what is open, a section (else as `Section::folded_at_first` says) and a
/// project (else open); the projects pinned, since when (ms since the epoch); the projects whose
/// "Show more" is open.
pub struct Choices<'a> {
    pub section: &'a dyn Fn(Section) -> Option<bool>,
    pub project: &'a dyn Fn(&Path) -> bool,
    /// First among the projects, the latest pinned on top; shown even when none of their
    /// conversations is active, after the others (the user keeps them at hand).
    pub pinned: &'a [(&'a Path, i64)],
    pub more: &'a dyn Fn(&Path) -> bool,
}

/// Where a conversation goes, before the layout.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Place {
    Snoozed,
    Settled,
    Pinned,
    Working,
    Active,
}

/// Where a conversation goes: one that waits for the user is never out of sight (snoozed,
/// settled, or among the working ones folded); one at work is never settled for its inactivity.
fn place(p: &Placed, days: u32, now: i64) -> Place {
    let idle = !p.working && !p.waiting;
    let since = p.back.map_or(p.updated, |back| back.max(p.updated));
    if p.snoozed.is_some_and(|until| until > now) && !p.waiting {
        Place::Snoozed
    } else if !p.waiting && (p.settled || idle && crate::pins::put_away(since, p.pinned, days, now))
    {
        Place::Settled
    } else if p.pinned.is_some() {
        Place::Pinned
    } else if p.working && !p.waiting {
        Place::Working
    } else {
        Place::Active
    }
}

/// Whether a conversation shows among the settled ones (settled by hand, or inactive for the
/// settings' `days`): its menus then offer to bring it back.
pub fn settled(p: &Placed, days: u32, now: i64) -> bool {
    place(p, days, now) == Place::Settled
}

/// Whether a conversation shows among the snoozed ones: its menus then offer to wake it.
pub fn snoozed(p: &Placed, now: i64) -> bool {
    place(p, 0, now) == Place::Snoozed
}

/// The rows of the list for `families`, laid out by `grouping`, at `now`, the inactive settled
/// after `days` (0: never).
pub fn rows(
    families: &[Placed],
    grouping: Grouping,
    days: u32,
    now: i64,
    choices: &Choices,
) -> Vec<Row> {
    // The families' places, by where they go: one list each, made once per list laid out. A
    // room at hand goes to its own section; pinned, snoozed or settled, it goes as the others.
    let mut by: [Vec<usize>; 6] = Default::default();
    for (k, p) in families.iter().enumerate() {
        let slot = match place(p, days, now) {
            Place::Snoozed => 0,
            Place::Settled => 1,
            Place::Pinned => 2,
            Place::Working | Place::Active if p.room => 5,
            Place::Working => 3,
            Place::Active => 4,
        };
        by[slot].push(k);
    }
    let [
        mut snoozed,
        mut settled,
        mut pinned,
        working,
        active,
        mut rooms,
    ] = by;
    let recent = |v: &mut Vec<usize>| v.sort_by_key(|&k| std::cmp::Reverse(families[k].updated));
    pinned.sort_by_key(|&k| std::cmp::Reverse(families[k].pinned));
    // Snoozed: the soonest back first.
    snoozed.sort_by_key(|&k| families[k].snoozed);
    recent(&mut settled);
    recent(&mut rooms);
    let open = |s: Section| (choices.section)(s).unwrap_or(!s.folded_at_first());
    // The rows, the list's own (one per row shown).
    let mut out = Vec::new();
    let section = |out: &mut Vec<Row>, s: Section, ks: &[usize], heading: bool| {
        if ks.is_empty() {
            return;
        }
        let o = open(s);
        if heading {
            out.push(Row::Section {
                section: s,
                count: ks.len(),
                open: o,
            });
        }
        if o || !heading {
            out.extend(ks.iter().map(|&k| Row::Family(k)));
        }
    };
    match grouping {
        Grouping::Status => {
            // Each conversation at hand by its status, the pinned first in each (moved into one
            // list, sorted once).
            let mut all: Vec<usize> = pinned.into_iter().chain(working).chain(active).collect();
            recent(&mut all);
            all.sort_by_key(|&k| std::cmp::Reverse(families[k].pinned.is_some()));
            // Five lists, one per status, made once per list laid out.
            let mut status: [Vec<usize>; 5] = Default::default();
            for k in all {
                let p = &families[k];
                // The row's own mark decides (`Urgent::of`): at work before a finish unseen.
                let at = match Urgent::of(p) {
                    Some(Urgent::Waiting) => 0,
                    Some(Urgent::Failed) => 1,
                    Some(Urgent::Unseen) => 2,
                    Some(Urgent::Working) => 3,
                    None => 4,
                };
                status[at].push(k);
            }
            let [yours, failed, review, at_work, done] = status;
            section(&mut out, Section::Yours, &yours, true);
            section(&mut out, Section::Failed, &failed, true);
            section(&mut out, Section::Review, &review, true);
            section(&mut out, Section::Working, &at_work, true);
            section(&mut out, Section::Done, &done, true);
            section(&mut out, Section::Rooms, &rooms, true);
        }
        Grouping::Projects => {
            section(&mut out, Section::Pinned, &pinned, true);
            section(&mut out, Section::Rooms, &rooms, true);
            // A working conversation stays among the others, with its mark (the two lists moved
            // into one, sorted together).
            let mut rest: Vec<usize> = active.into_iter().chain(working).collect();
            recent(&mut rest);
            // Split once: those with a project, those without (indices, moved).
            let (in_projects, loose): (Vec<usize>, Vec<usize>) = rest
                .into_iter()
                .partition(|&k| families[k].project.is_some());
            if in_projects.is_empty() && choices.pinned.is_empty() {
                // No project: the list it always was, its stretch with no heading.
                out.extend(loose.into_iter().map(Row::Family));
            } else {
                projects::projects(
                    &mut out,
                    families,
                    &in_projects,
                    open(Section::Projects),
                    choices,
                );
                section(&mut out, Section::Conversations, &loose, true);
            }
        }
    }
    section(&mut out, Section::Snoozed, &snoozed, true);
    section(&mut out, Section::Settled, &settled, true);
    out
}

/// The project of a linked folder: the root of the git repository it is in, so a subfolder goes
/// with its repository, and a worktree with the repository it was made from; else the folder.
/// It reads a few small files on the way up (call it off the UI thread, once per folder). The
/// home folder is never one: a home kept in git does not swallow every folder under it.
pub fn project_key(folder: &Path) -> PathBuf {
    // A home kept in git (its dotfiles) is no project: what lies under it stays on its own.
    // Owned: the lookup it comes from is dropped at once (once per folder).
    let home = directories::BaseDirs::new().map(|b| b.home_dir().to_path_buf());
    for dir in folder.ancestors() {
        if home.as_deref().is_some_and(|home| same_folder(home, dir)) {
            break;
        }
        let git = dir.join(".git");
        if git.is_dir() {
            // Owned: the key outlives the walk.
            return dir.to_path_buf();
        }
        if git.is_file() {
            // A worktree's `.git` says where its repository keeps it: `gitdir:
            // <repository>/.git/worktrees/<name>`.
            let main = std::fs::read_to_string(&git).ok().and_then(|s| {
                // Relative (git's relative worktrees): from the worktree's own folder.
                let gitdir = dir.join(s.strip_prefix("gitdir:")?.trim());
                let worktrees = gitdir.parent()?;
                (worktrees.file_name()? == "worktrees")
                    .then(|| worktrees.parent()?.parent().map(Path::to_path_buf))?
            });
            return main.unwrap_or_else(|| dir.to_path_buf());
        }
    }
    folder.to_path_buf()
}

/// Whether two paths name the same folder: on Windows, whatever their letters' case.
pub(crate) fn same_folder(a: &Path, b: &Path) -> bool {
    match cfg!(windows) {
        true => a.as_os_str().eq_ignore_ascii_case(b.as_os_str()),
        false => a == b,
    }
}

/// A snooze's end, as offered: in an hour, this evening, tomorrow morning, on Monday.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Snooze {
    Hour,
    Evening,
    Morning,
    Monday,
}

impl Snooze {
    pub const ALL: [Snooze; 4] = [
        Snooze::Hour,
        Snooze::Evening,
        Snooze::Morning,
        Snooze::Monday,
    ];
}

/// When a snooze of `snooze` taken at `now` ends (ms since the epoch): an hour later; the next
/// 18:00, the next 9:00, the next Monday at 9:00, in the time zone `now` is in.
pub fn snooze_until<Tz: chrono::TimeZone>(snooze: Snooze, now: &chrono::DateTime<Tz>) -> i64 {
    use chrono::{Datelike, Duration, Weekday};
    let at = |days: i64, hour: u32| {
        let date = now.date_naive() + Duration::days(days);
        date.and_hms_opt(hour, 0, 0)
            .and_then(|t| t.and_local_timezone(now.timezone()).earliest())
            .map(|t| t.timestamp_millis())
    };
    // The first of `hour` on day 0, 1, 2... after now.
    let next = |hour: u32, monday: bool| {
        (0..8)
            .filter(|&d| {
                !monday || (now.date_naive() + Duration::days(d)).weekday() == Weekday::Mon
            })
            .filter_map(|d| at(d, hour))
            .find(|&t| t > now.timestamp_millis())
    };
    let hour = now.timestamp_millis() + 3_600_000;
    match snooze {
        Snooze::Hour => Some(hour),
        Snooze::Evening => next(18, false),
        Snooze::Morning => next(9, false),
        Snooze::Monday => next(9, true),
    }
    // A time the zone skips on every day tried (none does): an hour, rather than nothing.
    .unwrap_or(hour)
}

mod projects;
pub mod said;
#[cfg(test)]
mod tests;
