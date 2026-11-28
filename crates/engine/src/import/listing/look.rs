//! One look at the list: the rows laid out at once (the folders listed again, or not), then what
//! is left of them read, a few at once, the newest first, and told as it comes.

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use super::super::detect::{self, Unit};
use super::super::glance::{self, Glance, Held, millis};
use super::super::job::known;
use super::super::write::Known;
use super::super::{Origin, antigravity};
use super::{Found, Seen, State, emit};
use crate::Inner;

/// Conversations read at once.
const AT_ONCE: usize = 4;
/// How often what was read is told.
const TICK: Duration = Duration::from_millis(100);
/// A look that reads waits this long before it first shows, so the rows found to hold nothing
/// meanwhile never show at all.
const FIRST: Duration = Duration::from_millis(250);

/// What is left to read of a row.
struct Work {
    unit: Unit,
    glance: bool,
    /// Count the messages after this byte.
    grown: Option<u64>,
    /// The name its source gave it (Codex's thread, Antigravity's title).
    name: Option<String>,
}

/// What a read gave.
struct Read {
    key: String,
    path: PathBuf,
    len: u64,
    modified: SystemTime,
    glance: Option<Glance>,
    grown: Option<(u64, u64)>,
}

pub(super) async fn look(inner: &Arc<Inner>, rescan: bool) {
    let me = Arc::clone(inner);
    let Ok(work) = tokio::task::spawn_blocking(move || lay_out(&me, rescan)).await else {
        return;
    };
    // A look at what each row is now, or one with nothing to read, shows at once.
    let mut shown = !rescan || work.is_empty();
    if shown {
        emit(inner);
    }
    let tools = inner.import.tools();
    let started = Instant::now();
    let mut work: VecDeque<Work> = work.into();
    let mut set = tokio::task::JoinSet::new();
    let mut tick = tokio::time::interval(TICK);
    loop {
        while set.len() < AT_ONCE {
            let Some(w) = work.pop_front() else { break };
            set.spawn_blocking(move || read(w, tools));
        }
        tokio::select! {
            r = set.join_next() => match r {
                None => break,
                Some(Ok(r)) => apply(inner, r, shown),
                Some(Err(e)) => tracing::warn!("import list: {e}"),
            },
            _ = tick.tick() => {
                if !shown && started.elapsed() >= FIRST {
                    reorder(inner);
                    shown = true;
                }
                if shown {
                    emit(inner);
                }
            }
        }
    }
    if !shown {
        reorder(inner);
    }
    {
        let mut st = inner.import.listing.st.lock();
        // Another look asked meanwhile reads again: the list is not done until it has.
        st.listing.done = st.again.is_none();
        st.dirty = true;
    }
    emit(inner);
}

/// Before the list first shows: each row read by then placed by its last message (the rest stay
/// by their log's last change). Never once shown: nothing moves under the pointer.
fn reorder(inner: &Inner) {
    let mut st = inner.import.listing.st.lock();
    for row in &mut st.listing.rows {
        if let Some(last) = row.last {
            row.when = last;
        }
    }
    st.listing
        .rows
        .sort_by(|a, b| b.when.cmp(&a.when).then_with(|| a.key.cmp(&b.key)));
    st.dirty = true;
}

/// A row's state, from what the import knows of its source (`len`: how far it goes).
fn state_of(key: &str, len: u64, known: &HashMap<String, Known>) -> State {
    match known.get(key) {
        None => State::New,
        Some(k) if k.trashed => State::Trashed,
        // Copied: the row names its conversation.
        Some(k) if k.src.at >= len => State::Imported(k.id.clone()),
        Some(k) => State::Grown(k.id.clone(), None),
    }
}

/// The rows as they stand, the folders looked at again if asked; answers what is left to read.
fn lay_out(inner: &Arc<Inner>, rescan: bool) -> Vec<Work> {
    let home = inner.import.home.read().clone();
    let known = known(inner);
    let empty = inner.import.empty();
    // The conversations' own titles, for those imported (one lock, copies of short titles).
    let titles: HashMap<String, String> = inner
        .convs
        .lock()
        .list()
        .into_iter()
        .filter(|m| m.src.is_some() && !m.title.is_empty())
        .map(|m| (m.id, m.title))
        .collect();
    let knows = |k: &str| known.contains_key(k) || empty.contains_key(k);
    let units = (rescan || inner.import.listing.st.lock().units.is_empty()).then(|| {
        inner.import.measuring(|m| {
            Origin::LOCAL
                .iter()
                .flat_map(|&o| detect::units(&home, o, m, &knows))
                .collect::<Vec<Unit>>()
        })
    });
    // Kept from the last look: the Antigravity conversations the import knows are looked at again
    // (their files' stamps; a database opens only if it changed). One it got to know since
    // (imported, maybe in part) was not measured then, and one goes on in place: the list would
    // take them for imported whatever they hold.
    let known_agy: Vec<(usize, PathBuf)> = match units {
        Some(_) => Vec::new(),
        // Allocated: their places and paths, outside the list's lock (looks run one at a time:
        // the units stay as they are until the next lock).
        None => inner
            .import
            .listing
            .st
            .lock()
            .units
            .iter()
            .enumerate()
            .filter(|(_, u)| u.origin == Origin::Antigravity && knows(&u.key))
            .map(|(k, u)| (k, u.path.clone()))
            .collect(),
    };
    let measures: Vec<(usize, PathBuf, u64, SystemTime)> = if known_agy.is_empty() {
        Vec::new()
    } else {
        inner.import.measuring(|m| {
            // Allocated: their lengths and dates, as many.
            known_agy
                .into_iter()
                .map(|(k, p)| {
                    let (stamp, modified) = antigravity::stamp(&p);
                    let len = detect::agy_len(&p, stamp, m);
                    (k, p, len, modified)
                })
                .collect()
        })
    };
    let names = detect::names(&home, Origin::LOCAL);
    let mut st = inner.import.listing.st.lock();
    if let Some(units) = units {
        // What is no longer there is forgotten (the paths borrowed, a set for one look).
        let there: HashSet<&Path> = units.iter().map(|u| u.path.as_path()).collect();
        st.seen.retain(|path, _| there.contains(path.as_path()));
        st.units = units;
    }
    for (k, path, len, modified) in measures {
        if let Some(u) = st.units.get_mut(k)
            && u.path == path
        {
            (u.len, u.modified) = (len, modified);
        }
    }
    // Allocated: the rows and what is left to read, made once per look.
    let mut rows: Vec<Found> = Vec::new();
    let mut work: Vec<(i64, Work)> = Vec::new();
    for u in &st.units {
        let k = known.get(&u.key);
        // Known by the import itself to hold nothing to import, at this length.
        if k.is_none() && empty.get(&u.key).is_some_and(|&l| l >= u.len) {
            continue;
        }
        let seen = st
            .seen
            .get(&u.path)
            .filter(|s| s.len == u.len && s.modified == u.modified);
        let mut state = state_of(&u.key, u.len, &known);
        if k.is_none() && seen.is_some_and(|s| s.glance.nothing) {
            // Left out when the folders are looked at again (the dialog opens); kept as it was
            // while the list shows, so nothing under it moves.
            if rescan {
                continue;
            }
            state = State::Empty;
        }
        let mut count = None;
        if let (State::Grown(id, _), Some(k)) = (&state, k) {
            let from = k.src.at;
            let counted = match u.origin {
                // A JSONL memory's records are counted by its index.
                Origin::Jsonl => Some(u.len - from),
                _ => seen
                    .and_then(|s| s.grown)
                    .filter(|g| g.0 == from)
                    .map(|g| g.1),
            };
            match counted {
                Some(0) => state = State::Imported(id.clone()),
                Some(n) => state = State::Grown(id.clone(), Some(n)),
                None => count = Some(from),
            }
        }
        let glance = seen.map(|s| &s.glance);
        // Read before: by its last message, as its date says; else by its log's last change.
        let when = glance
            .and_then(|g| g.last)
            .unwrap_or_else(|| millis(u.modified));
        let title = match &state {
            State::Imported(id) | State::Grown(id, _) => titles.get(id).cloned(),
            _ => None,
        };
        rows.push(Found {
            origin: u.origin,
            // Copied: the row outlives the look (a key, a path, a title and a folder).
            key: u.key.clone(),
            path: u.path.clone(),
            title: title.or_else(|| glance.map(|g| g.title.clone())),
            folder: glance.and_then(|g| g.folder.clone()),
            last: glance.and_then(|g| g.last),
            when,
            messages: glance.and_then(|g| g.messages),
            state,
            read: glance.is_some(),
        });
        if seen.is_none() || count.is_some() {
            let id = u.key.split_once(':').map_or("", |(_, id)| id);
            work.push((
                when,
                Work {
                    // Copied: the read runs on another thread.
                    unit: u.clone(),
                    glance: seen.is_none(),
                    grown: count,
                    // Copied: the read owns the thread's name (a few words).
                    name: names.get(id).cloned(),
                },
            ));
        }
    }
    // One the folders hold, or another file added before, is listed once (the keys copied into
    // a set for this look: an export may hold thousands of chats).
    let mut listed: HashSet<String> = rows.iter().map(|r| r.key.clone()).collect();
    for (path, held) in &st.files {
        for h in held {
            if !h.glance.nothing && listed.insert(h.key.clone()) {
                rows.push(held_row(h, path, &known, &titles));
            }
        }
    }
    rows.sort_by(|a, b| b.when.cmp(&a.when).then_with(|| a.key.cmp(&b.key)));
    st.listing.rows = rows;
    st.listing.scanned = true;
    st.listing.done = work.is_empty() && st.again.is_none();
    st.dirty = true;
    // The newest first, as the rows.
    work.sort_by_key(|w| std::cmp::Reverse(w.0));
    work.into_iter().map(|(_, w)| w).collect()
}

/// A row of a file the user added.
fn held_row(
    held: &Held,
    path: &Path,
    known: &HashMap<String, Known>,
    titles: &HashMap<String, String>,
) -> Found {
    let mut state = state_of(&held.key, held.len, known);
    if let (State::Grown(id, _), Some(k)) = (&state, known.get(&held.key)) {
        let n = if held.dates.is_empty() {
            None
        } else {
            let at = i64::try_from(k.src.at).unwrap_or(i64::MAX);
            Some(held.dates.iter().filter(|&&d| d > at).count() as u64)
        };
        state = match n {
            Some(0) => State::Imported(id.clone()),
            n => State::Grown(id.clone(), n),
        };
    }
    // Copied: the row outlives the look (its title, key, path and folder).
    let own = match &state {
        State::Imported(id) | State::Grown(id, _) => titles.get(id).cloned(),
        _ => None,
    };
    Found {
        origin: held.origin,
        key: held.key.clone(),
        path: path.to_path_buf(),
        title: own.or_else(|| Some(held.glance.title.clone())),
        folder: held.glance.folder.clone(),
        last: held.glance.last,
        when: held.when,
        messages: held.glance.messages,
        state,
        read: true,
    }
}

/// Reads what is left of a row (a blocking thread).
fn read(w: Work, tools: bool) -> Read {
    let u = w.unit;
    let glance = w.glance.then(|| match u.origin {
        Origin::Jsonl => glance::memory(&u.path),
        Origin::Antigravity => {
            glance::steps(&u.path, tools, w.name.as_deref()).unwrap_or_else(|e| {
                // A conversation that can't be read now shows untitled: importing it says why.
                tracing::debug!("import list {}: {e:?}", u.key);
                Glance::default()
            })
        }
        o => glance::log(&u.path, o, tools, w.name.as_deref()).unwrap_or_else(|e| {
            // A log that can't be read now shows untitled: importing it says why.
            tracing::debug!("import list {}: {e}", u.key);
            Glance::default()
        }),
    });
    let grown = w.grown.map(|from| {
        let n = glance::grown(&u.path, u.origin, from, tools, w.name.as_deref()).unwrap_or(0);
        (from, n)
    });
    Read {
        key: u.key,
        path: u.path,
        len: u.len,
        modified: u.modified,
        glance,
        grown,
    }
}

/// What a read gave, kept and shown on its row. One found to hold nothing goes, unless the list
/// already showed it (it then says so, and the next look at the folders leaves it out).
fn apply(inner: &Inner, r: Read, shown: bool) {
    let mut st = inner.import.listing.st.lock();
    st.dirty = true;
    if let Some(g) = &r.glance {
        st.seen.insert(
            // Copied: kept for the next look, the row keeps its own.
            r.path.clone(),
            Seen {
                len: r.len,
                modified: r.modified,
                glance: g.clone(),
                grown: None,
            },
        );
    }
    if let (Some(g), Some(s)) = (r.grown, st.seen.get_mut(&r.path)) {
        s.grown = Some(g);
    }
    let Some(k) = st.listing.rows.iter().position(|f| f.key == r.key) else {
        return;
    };
    if let Some(g) = r.glance {
        if g.nothing && st.listing.rows[k].state == State::New {
            if !shown {
                st.listing.rows.remove(k);
                return;
            }
            st.listing.rows[k].state = State::Empty;
        }
        let row = &mut st.listing.rows[k];
        if row.title.is_none() {
            row.title = Some(g.title);
        }
        row.folder = g.folder;
        row.last = g.last;
        row.messages = g.messages;
        row.read = true;
    }
    let row = &mut st.listing.rows[k];
    if let (Some((_, n)), State::Grown(id, _)) = (r.grown, &row.state) {
        // Copied: the row names its conversation in its new state.
        let id = id.clone();
        row.state = match n {
            0 => State::Imported(id),
            n => State::Grown(id, Some(n)),
        };
    }
}
