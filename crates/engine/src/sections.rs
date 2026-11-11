//! The conversation list's sections, the same in the window, the terminal and the phone.
//!
//! The rooms (`rooms`) come right after the pinned, in their own section, in either layout.
//! By project (the default): Pinned; Projects, one entry per project (a linked folder, or the
//! root of the git repository it is in) holding its active conversations, a working one staying
//! there with its mark, the projects the user pinned first (and kept, quieter, when nothing in
//! them is active); Conversations, those with no folder; then Snoozed and Settled, folded.
//! Without any project, the list is the one it always was: the pinned, then the others by
//! recency (the window puts its day headings in that stretch), then Snoozed and Settled.
//! Flat: Pinned, Active, Working (folded), Snoozed, Settled. An empty section does not show.
//!
//! A snoozed conversation stays hidden until its time, unless it waits for the user (an
//! approval, a failure): it comes back early. A settled one was settled by hand, or has been
//! inactive for the delay of the settings (`pins::put_away`); writing in it brings it back.

use std::path::{Path, PathBuf};

/// What the list knows of a conversation (a family, by its latest member) to place it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Placed<'a> {
    /// Its project: the root of the repository of its first folder, else that folder.
    pub project: Option<&'a Path>,
    /// When its root was pinned.
    pub pinned: Option<i64>,
    /// Its last activity (ms since the epoch).
    pub updated: i64,
    /// The agent works in it.
    pub working: bool,
    /// It waits for the user: an approval, a failure to act on.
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
}

/// How the list is laid out (`Config::list_grouping`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Grouping {
    #[default]
    Projects,
    Flat,
}

/// A section of the list.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Section {
    Pinned,
    Rooms,
    Projects,
    Conversations,
    Active,
    Working,
    Snoozed,
    Settled,
}

impl Section {
    /// Whether it starts folded: the ones out of the way.
    pub fn folded_at_first(self) -> bool {
        matches!(self, Section::Working | Section::Snoozed | Section::Settled)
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
    /// active), whether it is open, and how many of them wait for the user.
    Project {
        key: PathBuf,
        count: usize,
        open: bool,
        waiting: usize,
    },
    /// A conversation, by its place in the input.
    Family(usize),
}

/// What the user chose: what is open, a section (else as `Section::folded_at_first` says) and a
/// project (else open); and the projects pinned, since when (ms since the epoch).
pub struct Choices<'a> {
    pub section: &'a dyn Fn(Section) -> Option<bool>,
    pub project: &'a dyn Fn(&Path) -> bool,
    /// First among the projects, the latest pinned on top; shown even when none of their
    /// conversations is active, after the others (the user keeps them at hand).
    pub pinned: &'a [(&'a Path, i64)],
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

/// Whether project `key`'s row holds a conversation, by project: one of its active or working
/// ones (a pinned, snoozed or settled one shows in its own section). A folded project's mark
/// says theirs, and only theirs.
pub fn held_by(p: &Placed, key: &Path, days: u32, now: i64) -> bool {
    p.project == Some(key) && matches!(place(p, days, now), Place::Working | Place::Active)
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
    section(&mut out, Section::Pinned, &pinned, true);
    section(&mut out, Section::Rooms, &rooms, true);
    match grouping {
        Grouping::Flat => {
            let (mut active, mut working) = (active, working);
            recent(&mut active);
            recent(&mut working);
            section(&mut out, Section::Active, &active, true);
            section(&mut out, Section::Working, &working, true);
        }
        Grouping::Projects => {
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
                projects(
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

/// The Projects section: the pinned projects first, the latest pinned on top, then each project
/// by its latest activity, its conversations by recency (`ks` comes sorted so); last, quieter,
/// the pinned projects none of whose conversations is active (they hold none here).
fn projects(out: &mut Vec<Row>, families: &[Placed], ks: &[usize], open: bool, choices: &Choices) {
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
    // Stable: the unpinned keep their order by activity.
    groups.sort_by_key(|(key, _)| std::cmp::Reverse(pin(key)));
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
            waiting: members.iter().filter(|&&k| families[k].waiting).count(),
        });
        if shown {
            out.extend(members.into_iter().map(Row::Family));
        }
    }
    out.extend(idle.into_iter().map(|(key, _)| Row::Project {
        // Owned: the row outlives the choices it was read from.
        key: key.to_path_buf(),
        count: 0,
        open: (choices.project)(key),
        waiting: 0,
    }));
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
fn same_folder(a: &Path, b: &Path) -> bool {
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

pub mod said;
#[cfg(test)]
mod tests;
