//! What the screen shows of the engine's data: a conversation's messages as items (pages
//! joined, tool steps folded), and the list as families of branches, laid out by the engine's
//! sections: pinned, projects, snoozed and settled (`listed`).

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

use alpaa_core::Kind;
use alpaa_engine::Root;
use alpaa_engine::activity::Activity;
use alpaa_engine::conversations::Meta;
use alpaa_engine::projects::Projects;
use alpaa_engine::sections::{self, Choices, Grouping, Placed, Row, Section, Urgent};
use chrono::NaiveDate;

use crate::texts;

/// One thing the thread shows.
#[derive(Clone, Debug, PartialEq)]
pub enum Item {
    /// A message of the user (its pages joined).
    User { first: u64, text: String },
    /// A reply.
    Agent { first: u64, text: String },
    /// Tool calls and their results, folded into one quiet line that says what they did
    /// (AGENTS.md §3: zooms are never noise). `seen`: the calls and results logged, which the
    /// line is drawn again for; `live`: they are the turn at work (a call without its result
    /// runs, else it was cut short); `last`: their last message, for their calls unfolded.
    Steps {
        first: u64,
        last: u64,
        seen: usize,
        // Boxed: far larger than the other items' fields (its files, its images), and one per
        // steps' line only.
        activity: Box<Activity>,
        live: bool,
    },
    /// Another author: a subagent's report, an imported AI, a note.
    Other {
        first: u64,
        kind: Kind,
        text: String,
    },
}

impl Item {
    pub fn first(&self) -> u64 {
        match self {
            Item::User { first, .. }
            | Item::Agent { first, .. }
            | Item::Steps { first, .. }
            | Item::Other { first, .. } => *first,
        }
    }
}

/// Messages as the thread shows them: pages joined, tool steps folded.
pub fn items(roots: &BTreeMap<u64, Root>) -> Vec<Item> {
    let mut out: Vec<Item> = Vec::new();
    // The message being joined: its first message, kind, text, and how many images it has.
    let mut open: Option<(u64, Kind, String, usize)> = None;
    let flush = |open: &mut Option<(u64, Kind, String, usize)>, out: &mut Vec<Item>| {
        if let Some((first, kind, text, images)) = open.take() {
            let text = marked(text, images, kind);
            match kind {
                Kind::User => out.push(Item::User { first, text }),
                Kind::Agent => out.push(Item::Agent { first, text }),
                Kind::Tool | Kind::Echo => {}
                k => out.push(Item::Other {
                    first,
                    kind: k,
                    text,
                }),
            }
        }
    };
    for r in roots.values() {
        if matches!(r.kind, Kind::Tool | Kind::Echo) {
            flush(&mut open, &mut out);
            let next_page = r.i > 0
                && roots
                    .get(&(r.i - 1))
                    .is_some_and(|p| p.more && p.kind == r.kind);
            // The result of a call made before a message the user sent during it (a message that
            // answered its card, docs/CONNECTORS.md §6.3), or before words the agent wrote while
            // it ran in the background, stays with that call: its steps say how it ended, and no
            // line of results alone follows the message.
            if r.kind == Kind::Echo
                && let Some(k) = answered_steps(&out)
                && let Some(Item::Steps {
                    last,
                    seen,
                    activity,
                    ..
                }) = out.get_mut(k)
            {
                *last = r.i;
                if !next_page {
                    *seen += 1;
                    activity.result(&r.text);
                }
                continue;
            }
            if !matches!(out.last(), Some(Item::Steps { .. })) {
                out.push(Item::Steps {
                    first: r.i,
                    last: r.i,
                    seen: 0,
                    activity: Box::default(),
                    live: false,
                });
            }
            // The pages of one call (or result) are one: only its first page counts, and a
            // call's name and target come first in it.
            if let Some(Item::Steps { last, .. }) = out.last_mut() {
                *last = r.i;
            }
            if let Some(Item::Steps { seen, activity, .. }) = out.last_mut()
                && !next_page
            {
                *seen += 1;
                if r.kind == Kind::Tool {
                    activity.call(&r.text);
                } else {
                    activity.result(&r.text);
                }
            }
            continue;
        }
        match &mut open {
            // The pages of one message: joined.
            Some((_, kind, text, images))
                if *kind == r.kind && r.i > 0 && roots.get(&(r.i - 1)).is_some_and(|p| p.more) =>
            {
                text.push_str(&r.text);
                *images += r.images.len();
            }
            _ => {
                flush(&mut open, &mut out);
                // Copied: the item owns its text; the roots stay the thread's.
                open = Some((r.i, r.kind, r.text.clone(), r.images.len()));
            }
        }
    }
    flush(&mut open, &mut out);
    out
}

/// The steps a result goes back to: the last items are messages of the user's, or words the
/// agent wrote while a command ran in the background, logged while the steps just before them
/// still waited on results. None: the result starts or joins the last steps.
fn answered_steps(out: &[Item]) -> Option<usize> {
    let k = out
        .iter()
        .rposition(|it| !matches!(it, Item::User { .. } | Item::Agent { .. }))?;
    (k + 1 < out.len())
        .then_some(k)
        .filter(|&k| matches!(&out[k], Item::Steps { activity, .. } if activity.running() > 0))
}

/// The branches that grew from one conversation: the list shows one row per family, its most
/// recently updated member (docs/MEMORY.md §8).
#[derive(Clone, Debug, PartialEq)]
pub struct Family {
    /// The conversation they all come from.
    pub root: String,
    /// Members not in the trash, most recently updated first.
    pub members: Vec<String>,
    pub latest: Meta,
    /// When its root was pinned (None: not pinned).
    pub pinned: Option<i64>,
    /// When its root was made (ms since the epoch); its oldest member's, if the root is gone.
    pub created: i64,
}

/// The conversations by family, most recently updated first; the trash left out.
pub fn families(list: &[Meta]) -> Vec<Family> {
    let by_id: HashMap<&str, &Meta> = list.iter().map(|m| (m.id.as_str(), m)).collect();
    let root_of = |m: &Meta| -> String {
        let mut at = m;
        // A parent that no longer exists ends the walk; the bound guards against a cycle.
        for _ in 0..list.len() {
            match at.parent.as_ref().and_then(|p| by_id.get(p.id.as_str())) {
                Some(p) => at = p,
                None => break,
            }
        }
        at.id.clone()
    };
    let mut out: Vec<Family> = Vec::new();
    let mut index: HashMap<String, usize> = HashMap::new();
    // A conversation another one started lives in its track until the user detaches it.
    let tracks = alpaa_engine::subchats::track::Tracks::new(list);
    let mut sorted: Vec<&Meta> = list
        .iter()
        .filter(|m| m.trashed.is_none() && !tracks.attached(&m.id))
        .collect();
    sorted.sort_by(|a, b| b.updated.cmp(&a.updated).then_with(|| b.id.cmp(&a.id)));
    for m in sorted {
        let root = root_of(m);
        match index.get(&root) {
            Some(&k) => {
                out[k].members.push(m.id.clone());
                // A root gone: the family dates from its oldest member.
                out[k].created = out[k].created.min(m.created);
            }
            None => {
                index.insert(root.clone(), out.len());
                let root_meta = by_id.get(root.as_str());
                let pinned = root_meta.and_then(|r| r.pinned);
                let created = root_meta.map_or(m.created, |r| r.created);
                out.push(Family {
                    root,
                    members: vec![m.id.clone()],
                    latest: m.clone(),
                    pinned,
                    created,
                });
            }
        }
    }
    out
}

/// The topmost existing ancestor of `id` in `list` through its branch chain (bounded against a
/// cycle in a damaged index). Returns `None` when `id` is not in `list`.
pub fn root_of<'a>(list: &'a [Meta], id: &str) -> Option<&'a str> {
    let mut at = list.iter().find(|m| m.id == id)?;
    for _ in 0..list.len() {
        match at
            .parent
            .as_ref()
            .and_then(|p| list.iter().find(|m| m.id == p.id))
        {
            Some(p) => at = p,
            None => break,
        }
    }
    Some(at.id.as_str())
}

/// Which branch of `family` a list row represents and opens:
/// 1. The branch currently shown (`current`), if any.
/// 2. The branch the user last chose in this family (`chosen`), if still live.
/// 3. When none was chosen yet in this run: a branch currently at work, else the most telling
///    unseen mark (`unseen`), else the most recently updated branch (`family.latest`).
pub fn pick_member<'a>(
    family: &'a Family,
    current: Option<&str>,
    chosen: Option<&str>,
    at_work: impl Fn(&str) -> bool,
    unseen: Option<&'a String>,
) -> &'a String {
    if let Some(cur) = current
        && let Some(m) = family.members.iter().find(|m| m.as_str() == cur)
    {
        return m;
    }
    if let Some(c) = chosen
        && let Some(m) = family.members.iter().find(|m| m.as_str() == c)
    {
        return m;
    }
    if let Some(m) = family.members.iter().find(|m| at_work(m)) {
        return m;
    }
    if let Some(m) = unseen
        && let Some(found) = family.members.iter().find(|x| *x == m)
    {
        return found;
    }
    &family.latest.id
}

/// A row of the list the keys move on: a family, a section's heading or a project (made fresh at
/// each reading of the list; compared in tests).
#[derive(Debug, PartialEq)]
pub enum Listed {
    /// Boxed: a family holds a whole meta, the other rows a few numbers.
    Family(Box<Family>),
    /// A section's heading (`alpaa_engine::sections`): how many it holds, whether it is open.
    Section {
        section: Section,
        count: usize,
        open: bool,
    },
    /// A project: its key and the name shown, how many conversations it holds (none: pinned,
    /// with nothing active), whether it is open, and the most pressing of what it holds.
    Project {
        key: PathBuf,
        name: String,
        count: usize,
        open: bool,
        urgent: Option<Urgent>,
    },
    /// A project's "Show more": how many it hides, whether they show.
    More {
        key: PathBuf,
        hidden: usize,
        open: bool,
    },
}

impl Listed {
    /// The family of this row, if it is one.
    pub fn family(&self) -> Option<&Family> {
        match self {
            Listed::Family(f) => Some(f),
            _ => None,
        }
    }
}

/// What lays the list out besides the families: what is said of the projects, the grouping,
/// the days after which an inactive conversation is settled (0: never), the time now, and the
/// sections opened or closed here.
pub struct Layout<'a> {
    pub projects: &'a Projects,
    pub grouping: Grouping,
    pub days: u32,
    pub now: i64,
    pub open: &'a HashMap<Section, bool>,
    /// The projects whose "Show more" is open.
    pub more: &'a std::collections::HashSet<PathBuf>,
}

/// Each family's project: the one of its latest member's first folder; in a working copy, the
/// repository it was made from.
pub fn projects_of(families: &[Family], projects: &Projects) -> Vec<Option<PathBuf>> {
    families
        .iter()
        // Owned: the placings borrow them while the families move on (a short path each).
        .map(|f| {
            let folder = match f.latest.in_copy() {
                Some(copy) => &copy.repo,
                None => f.latest.folders.first()?,
            };
            Some(projects.of(folder).to_path_buf())
        })
        .collect()
}

/// The list's rows, laid out by the engine's sections (the same as the window's and the
/// phone's): `placed` says what the sections know of each family, in the same order.
pub fn listed(families: Vec<Family>, placed: &[Placed], layout: &Layout) -> Vec<Listed> {
    let section = |s: Section| layout.open.get(&s).copied();
    let project = |key: &Path| !layout.projects.states.get(key).is_some_and(|s| s.closed);
    // The projects pinned: a few, gathered once per reading of the list.
    let pinned: Vec<(&Path, i64)> = layout
        .projects
        .states
        .iter()
        .filter_map(|(key, s)| Some((key.as_path(), s.pinned?)))
        .collect();
    let more = |key: &Path| layout.more.contains(key);
    let choices = Choices {
        section: &section,
        project: &project,
        pinned: &pinned,
        more: &more,
    };
    let rows = sections::rows(placed, layout.grouping, layout.days, layout.now, &choices);
    // The families move into their rows: no copy (each row takes its family once).
    let mut slots: Vec<Option<Family>> = families.into_iter().map(Some).collect();
    rows.into_iter()
        .filter_map(|row| match row {
            Row::Section {
                section,
                count,
                open,
            } => Some(Listed::Section {
                section,
                count,
                open,
            }),
            Row::Project {
                key,
                count,
                open,
                urgent,
                ..
            } => Some(Listed::Project {
                name: layout.projects.name(&key),
                key,
                count,
                open,
                urgent,
            }),
            Row::More { key, hidden, open } => Some(Listed::More { key, hidden, open }),
            // A shared copy's line: the terminal keeps its rows together, its branch on the
            // highlighted row's line.
            Row::Copy { .. } => None,
            Row::Family(k) | Row::InCopy(k) => {
                Some(Listed::Family(Box::new(slots.get_mut(k)?.take()?)))
            }
        })
        .collect()
}

/// The date group a conversation updated at `updated` (ms since the epoch) falls in.
pub fn group(updated: i64, today: NaiveDate) -> &'static str {
    let day = chrono::DateTime::from_timestamp_millis(updated)
        .map(|d| d.with_timezone(&chrono::Local).date_naive())
        .unwrap_or(today);
    match (today - day).num_days() {
        ..=0 => texts::today_group(),
        1 => texts::yesterday_group(),
        2..=7 => texts::week_group(),
        8..=30 => texts::month_group(),
        _ => texts::older_group(),
    }
}

/// A message's text as the terminal draws it: its images, and the files that end a message of
/// the user's (`alpaa_engine::sent_files`), said on a line before its own words, never the
/// fences a model reads (a terminal draws no picture). Allocated: the line that says them, once
/// per message read; the text is moved through when there is nothing to say.
fn marked(text: String, images: usize, kind: Kind) -> String {
    let files = if kind == Kind::User {
        alpaa_engine::sent_files::split(&text)
    } else {
        None
    };
    if images == 0 && files.is_none() {
        return text;
    }
    let mut marks: Vec<String> = Vec::new();
    match images {
        0 => {}
        1 => marks.push(format!("[{}]", texts::image())),
        n => marks.push(format!(
            "[{}]",
            texts::images().replace("{n}", &n.to_string())
        )),
    }
    let words = match &files {
        Some(f) => {
            marks.extend(f.files.iter().map(|f| {
                let name = &text[f.name.clone()];
                match f.kind {
                    // A file the store had lost says so: no color tells it here.
                    alpaa_engine::sent_files::SentKind::Lost => {
                        format!("[{}]", texts::file_lost().replace("{name}", name))
                    }
                    _ => format!("[{name}]"),
                }
            }));
            text[..f.words].trim_end()
        }
        None => text.as_str(),
    };
    let mark = marks.join(" ");
    if words.trim().is_empty() {
        mark
    } else {
        format!("{mark}\n{words}")
    }
}

/// A conversation's title as the list shows it: its own words, the user may have typed them, so
/// only the middle dot goes, as before; `texts::clean` is for a provider's words.
pub fn title(meta: &Meta) -> String {
    let t = meta.title.trim();
    if t.is_empty() {
        return texts::untitled().to_string();
    }
    let dot = char::from(0xB7_u8);
    t.replace(&format!(" {dot} "), ". ").replace(dot, " ")
}

#[cfg(test)]
mod tests;
