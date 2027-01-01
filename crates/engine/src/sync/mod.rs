//! The files two a1pa processes may both write when they meet on one data folder (one engine runs
//! per folder, `host`, but a crash, a handover or a run that could not claim the folder leave two
//! for a moment): a conversation's meta, the settings, the usage. A write merges what another
//! process wrote since this one last knew the file (`saver::Merge`), and a read back takes it in
//! the same way: what another process wrote is never overwritten, and nothing typed is lost
//! (AGENTS.md §3).
//!
//! Three-way merges, field by field: a field this process did not change since its base takes the
//! disk's; one it changed keeps its own. Lists merge by item: a queue keeps ours and adds what the
//! other process queued; connectors by id. A draft both changed keeps both texts: the other's new
//! lines go before ours, as when a message comes back to the composer (`EngineEvent::Draft`).

use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Weak};

use alpaa_core::Usage;

use crate::Inner;
use crate::config::{Config, ConnectorConfig};
use crate::conversations::{Meta, Queued};
use crate::saver::Merge;
use crate::usage::ConnectorUsage;
use crate::wake::Wake;
use lines::added_lines;

mod lines;

/// The usage file's content: per connector.
pub(crate) type UsageMap = BTreeMap<String, ConnectorUsage>;

/// A field merged: the disk's if ours did not change it since `base`, else ours.
fn pick<T: PartialEq + Clone>(base: Option<&T>, ours: &T, disk: &T) -> T {
    match base {
        Some(b) if ours != b => ours.clone(),
        _ => disk.clone(),
    }
}

/// `a`, then `b` after a blank line (either may be empty).
fn join(a: &str, b: &str) -> String {
    match (a.trim().is_empty(), b.trim().is_empty()) {
        (true, _) => b.to_string(),
        (_, true) => a.to_string(),
        _ => format!("{a}\n\n{b}"),
    }
}

/// A draft merged, and the lines of the other process's draft it added before ours.
pub(crate) fn merge_draft(base: &str, ours: &str, disk: &str) -> (String, String) {
    if disk == base || disk == ours {
        return (ours.to_string(), String::new());
    }
    let extra = added_lines(base, disk);
    // Not changed here: the disk's, as it is (the composer gets its new lines).
    if ours == base {
        return (disk.to_string(), extra);
    }
    if extra.trim().is_empty() {
        return (ours.to_string(), String::new());
    }
    (join(&extra, ours), extra)
}

/// Whether two metas say the same (a queued message's id lives in RAM only: two reads of one
/// file give other ids, the same texts).
pub(crate) fn same_meta(a: &Meta, b: &Meta) -> bool {
    serde_json::to_vec(a).ok() == serde_json::to_vec(b).ok()
}

/// The agent's questions merged by set (`questions`, each set by its number): a set both have
/// is picked as a field is; one only one side has stays when that side asked it since `base`,
/// and goes when the other side let it go since.
fn merge_sets(
    base: Option<&[crate::questions::Set]>,
    ours: &[crate::questions::Set],
    disk: &[crate::questions::Set],
) -> Vec<crate::questions::Set> {
    fn find(sets: &[crate::questions::Set], n: u32) -> Option<&crate::questions::Set> {
        sets.iter().find(|s| s.n == n)
    }
    let had = |n: u32| base.is_some_and(|b| find(b, n).is_some());
    // Allocated: the merged sets, a few, once per merge.
    let mut out: Vec<crate::questions::Set> = Vec::new();
    for s in ours {
        match find(disk, s.n) {
            Some(d) => out.push(pick(base.and_then(|b| find(b, s.n)), s, d)),
            // Cloned: the merged meta owns its sets.
            None if !had(s.n) => out.push(s.clone()),
            None => {}
        }
    }
    for d in disk {
        if find(ours, d.n).is_none() && !had(d.n) {
            // Cloned: the merged meta owns its sets.
            out.push(d.clone());
        }
    }
    out.sort_by_key(|s| s.n);
    out
}

/// A queue merged by message (each text counted): ours, but for a message the other process sent
/// or took back since `base`; then what the other process queued since. A message this process
/// sent is not queued again, nor one both queued twice.
fn merge_queue(base: &[Queued], ours: &[Queued], disk: &[Queued]) -> Vec<Queued> {
    fn count(list: &[Queued]) -> HashMap<&str, usize> {
        let mut c = HashMap::new();
        for q in list {
            *c.entry(q.text.as_str()).or_default() += 1;
        }
        c
    }
    fn take(c: &mut HashMap<&str, usize>, text: &str) -> bool {
        match c.get_mut(text) {
            Some(n) if *n > 0 => {
                *n -= 1;
                true
            }
            _ => false,
        }
    }
    let (mut base_left, mut disk_left) = (count(base), count(disk));
    let mut out = Vec::new();
    for q in ours {
        let was = take(&mut base_left, &q.text);
        let still = take(&mut disk_left, &q.text);
        // Known before and gone from the disk: the other process sent it, or took it back.
        if !was || still {
            out.push(q.clone());
        }
    }
    // What is left on the disk: queued by the other process, unless this one sent it.
    for q in disk {
        if take(&mut disk_left, &q.text) && !take(&mut base_left, &q.text) {
            // Copied with its files and the call that sent it, under an id of this process's.
            out.push(Queued::sent_by(q.clone().out(), q.from));
        }
    }
    out
}

/// The wake-ups merged by name: one stopped on either side stays stopped (a run another process
/// moved on never brings it back), one set on either side comes, and each one kept on both takes
/// the side that changed it.
fn merge_wakes(base: &[Wake], ours: &[Wake], disk: &[Wake]) -> Vec<Wake> {
    let find = |list: &'_ [Wake], name: &str| list.iter().position(|w| w.name == name);
    let theirs = disk.iter().filter(|d| find(ours, &d.name).is_none());
    ours.iter()
        .chain(theirs)
        .filter_map(|w| {
            let b = find(base, &w.name).map(|i| &base[i]);
            let o = find(ours, &w.name).map(|i| &ours[i]);
            let d = find(disk, &w.name).map(|i| &disk[i]);
            let kept = match (o, d) {
                // Stopped on one side since `base`.
                (Some(_), None) | (None, Some(_)) if b.is_some() => return None,
                (Some(o), Some(d)) if b == Some(o) => d,
                (Some(o), _) => o,
                (None, d) => d?,
            };
            // Cloned: the merged meta keeps its own.
            Some(kept.clone())
        })
        .collect()
}

/// A meta merged, and the lines of another process's draft it put before ours.
pub(crate) struct Merged {
    pub meta: Meta,
    pub extra: String,
}

pub(crate) fn merge_meta(base: Option<&Meta>, ours: &Meta, disk: &Meta) -> Merged {
    // No base known: a conversation this process made, the disk holding one of its own earlier
    // writes (another process only ever finds it on disk, base and all). What it holds now stands.
    let base = Some(base.unwrap_or(disk));
    let empty = Vec::new();
    let (draft, extra) = merge_draft(base.map_or("", |b| &b.draft), &ours.draft, &disk.draft);
    let mut m = ours.clone();
    // A title and who gave it go together. Cloned: the merged meta owns its own.
    let named = |m: &Meta| (m.title.clone(), m.titled, m.known_as.clone());
    (m.title, m.titled, m.known_as) = pick(base.map(named).as_ref(), &named(ours), &named(disk));
    m.created = pick(base.map(|b| &b.created), &ours.created, &disk.created);
    m.updated = ours.updated.max(disk.updated);
    m.pick = pick(base.map(|b| &b.pick), &ours.pick, &disk.pick);
    m.parent = pick(base.map(|b| &b.parent), &ours.parent, &disk.parent);
    m.launched_by = pick(
        base.map(|b| &b.launched_by),
        &ours.launched_by,
        &disk.launched_by,
    );
    // Mail another process posted, and who waits for a report, are never dropped by a copy of
    // ours that did not change them.
    m.answer_to = pick(base.map(|b| &b.answer_to), &ours.answer_to, &disk.answer_to);
    m.mail = pick(base.map(|b| &b.mail), &ours.mail, &disk.mail);
    m.wakes = merge_wakes(
        base.map_or(&[], |b| b.wakes.as_slice()),
        &ours.wakes,
        &disk.wakes,
    );
    m.trashed = pick(base.map(|b| &b.trashed), &ours.trashed, &disk.trashed);
    // The folders and the working copy go together (a conversation in a copy has its first
    // folder in it): both from the side that changed either since `base`.
    let moved_here = base.is_some_and(|b| b.folders != ours.folders || b.copy != ours.copy);
    if !moved_here {
        // Cloned: the merged meta owns its own.
        m.folders = disk.folders.clone();
        m.copy = disk.copy.clone();
    }
    m.src = pick(base.map(|b| &b.src), &ours.src, &disk.src);
    m.marks = pick(base.map(|b| &b.marks), &ours.marks, &disk.marks);
    m.pinned = pick(base.map(|b| &b.pinned), &ours.pinned, &disk.pinned);
    m.snoozed = pick(base.map(|b| &b.snoozed), &ours.snoozed, &disk.snoozed);
    m.settled = pick(base.map(|b| &b.settled), &ours.settled, &disk.settled);
    m.back = pick(base.map(|b| &b.back), &ours.back, &disk.back);
    // The mode and Plan's record go together: one never comes from another side than the other.
    // Both are `Copy` (a mode, two small values): the pair costs no allocation.
    let modes = |m: &Meta| (m.mode, m.plan);
    (m.mode, m.plan) = pick(base.map(modes).as_ref(), &modes(ours), &modes(disk));
    m.sessions = pick(base.map(|b| &b.sessions), &ours.sessions, &disk.sessions);
    m.review = pick(base.map(|b| &b.review), &ours.review, &disk.review);
    m.prompt = pick(base.map(|b| &b.prompt), &ours.prompt, &disk.prompt);
    m.background = pick(
        base.map(|b| &b.background),
        &ours.background,
        &disk.background,
    );
    m.background_tools |= disk.background_tools;
    m.late_tools = ours.late_tools.max(disk.late_tools);
    m.run = pick(base.map(|b| &b.run), &ours.run, &disk.run);
    m.questions = merge_sets(
        base.map(|b| b.questions.as_slice()),
        &ours.questions,
        &disk.questions,
    );
    m.auto_answers = pick(
        base.map(|b| &b.auto_answers),
        &ours.auto_answers,
        &disk.auto_answers,
    );
    m.subagents = pick(base.map(|b| &b.subagents), &ours.subagents, &disk.subagents);
    m.python_only = pick(
        base.map(|b| &b.python_only),
        &ours.python_only,
        &disk.python_only,
    );
    m.ended = pick(base.map(|b| &b.ended), &ours.ended, &disk.ended);
    m.to_project = pick(
        base.map(|b| &b.to_project),
        &ours.to_project,
        &disk.to_project,
    );
    m.by_hand = pick(base.map(|b| &b.by_hand), &ours.by_hand, &disk.by_hand);
    m.room = pick(base.map(|b| &b.room), &ours.room, &disk.room);
    m.files = pick(base.map(|b| &b.files), &ours.files, &disk.files);
    m.edit = pick(base.map(|b| &b.edit), &ours.edit, &disk.edit);
    // The user's choices: the web search, the feature not yet in production.
    m.web = pick(base.map(|b| &b.web), &ours.web, &disk.web);
    m.unreleased = pick(
        base.map(|b| &b.unreleased),
        &ours.unreleased,
        &disk.unreleased,
    );
    m.ran = pick(base.map(|b| &b.ran), &ours.ran, &disk.ran);
    // The agent's profile, the goal, the reviewer, the conversation this one carries on: each
    // from the side that changed it since `base` (a meta known only as a fresh one at the start,
    // `Conversations::load`, takes the disk's). The receipts of messages on their way stay this
    // process's, the one that holds the conversation (`Conversations::adopt` for a meta read at
    // last): two sides changing them at once would bring a logged message back.
    m.profile = pick(base.map(|b| &b.profile), &ours.profile, &disk.profile);
    m.goal = pick(base.map(|b| &b.goal), &ours.goal, &disk.goal);
    m.reviewer = pick(base.map(|b| &b.reviewer), &ours.reviewer, &disk.reviewer);
    m.carries_on = pick(
        base.map(|b| &b.carries_on),
        &ours.carries_on,
        &disk.carries_on,
    );
    m.draft = draft;
    m.queue = merge_queue(base.map_or(&empty, |b| &b.queue), &ours.queue, &disk.queue);
    Merged { meta: m, extra }
}

/// Writes a conversation's meta, merged with what another process wrote meanwhile.
pub(crate) struct MetaWrite {
    pub inner: Weak<Inner>,
}

impl Merge for MetaWrite {
    fn merge(&self, base: &[u8], ours: &[u8], disk: &[u8]) -> Option<Vec<u8>> {
        let ours: Meta = serde_json::from_slice(ours).ok()?;
        // A torn or foreign file is never merged in.
        let disk: Meta = serde_json::from_slice(disk).ok()?;
        let base: Option<Meta> = serde_json::from_slice(base).ok();
        serde_json::to_vec(&merge_meta(base.as_ref(), &ours, &disk).meta).ok()
    }

    fn written(&self, ours: &[u8], written: &[u8]) {
        let (Some(inner), Ok(ours), Ok(written)) = (
            self.inner.upgrade(),
            serde_json::from_slice::<Meta>(ours),
            serde_json::from_slice::<Meta>(written),
        ) else {
            return;
        };
        inner.meta_written(ours, written);
    }
}

/// The settings merged: each setting on its own (every key of the file, those added later
/// too), connectors by id.
pub(crate) fn merge_config(base: Option<&Config>, ours: &Config, disk: &Config) -> Config {
    let table = |c: &Config| {
        toml::Value::try_from(c)
            .ok()
            .and_then(|v| v.as_table().cloned())
            .unwrap_or_default()
    };
    // No file known yet: what this process changed is what differs from the defaults.
    let b = Some(base.map_or_else(|| table(&Config::default()), table));
    let (o, d) = (table(ours), table(disk));
    let mut out = o.clone();
    let keys: std::collections::BTreeSet<&String> = o.keys().chain(d.keys()).collect();
    for k in keys {
        if k == "connector" {
            continue;
        }
        // A key this process did not change since its base takes the disk's (or goes with it).
        let changed_here = b.as_ref().is_some_and(|b| b.get(k) != o.get(k));
        if !changed_here {
            match d.get(k) {
                Some(v) => out.insert(k.clone(), v.clone()),
                None => out.remove(k),
            };
        }
    }
    let mut merged: Config = toml::Value::Table(out)
        .try_into()
        .unwrap_or_else(|_| ours.clone());
    merged.connectors = merge_connectors(
        base.map(|b| b.connectors.as_slice()),
        &ours.connectors,
        &disk.connectors,
    );
    // The MCP servers one by one (`user_mcp`): one turned off here and one the user wrote in
    // the file by hand meanwhile both stay.
    merged.mcp = merge_table(base.map(|b| &b.mcp), &ours.mcp, &disk.mcp);
    // What this version does not know: the disk's, the newest, else what this process read.
    merged.unknown = if disk.unknown == crate::config::Unknown::default() {
        ours.unknown.clone()
    } else {
        disk.unknown.clone()
    };
    merged
}

/// A table merged key by key: a key this process did not change since `base` takes the disk's
/// (or goes with it); one it changed keeps its own.
fn merge_table(base: Option<&toml::Table>, ours: &toml::Table, disk: &toml::Table) -> toml::Table {
    // Cloned: the merged settings own their table (a few servers).
    let mut out = ours.clone();
    let keys: std::collections::BTreeSet<&String> = ours.keys().chain(disk.keys()).collect();
    for k in keys {
        let changed_here = base.is_some_and(|b| b.get(k) != ours.get(k));
        if !changed_here {
            match disk.get(k) {
                // Cloned: as above.
                Some(v) => out.insert(k.clone(), v.clone()),
                None => out.remove(k),
            };
        }
    }
    out
}

/// Connectors merged by id: one added on either side stays, one removed on one side goes unless
/// the other changed it, one changed takes the change. A connector (and its key) another process
/// added is never erased.
fn merge_connectors(
    base: Option<&[ConnectorConfig]>,
    ours: &[ConnectorConfig],
    disk: &[ConnectorConfig],
) -> Vec<ConnectorConfig> {
    let find = |list: &[ConnectorConfig], id: &str| list.iter().find(|c| c.id == id).cloned();
    let base = base.unwrap_or(&[]);
    let mut out = Vec::new();
    for d in disk {
        let b = find(base, &d.id);
        match (find(ours, &d.id), b) {
            (Some(o), b) => out.push(pick(b.as_ref(), &o, d)),
            // Removed here: gone, unless the other process changed it since.
            (None, Some(b)) if b == *d => {}
            (None, _) => out.push(d.clone()),
        }
    }
    for o in ours {
        if out.iter().any(|c| c.id == o.id) {
            continue;
        }
        match find(base, &o.id) {
            // Removed by the other process: gone, unless changed here since.
            Some(b) if b == *o => {}
            _ => out.push(o.clone()),
        }
    }
    out
}

/// Writes the settings, merged with what another process wrote meanwhile.
pub(crate) struct ConfigWrite {
    pub inner: Weak<Inner>,
}

fn read_config(bytes: &[u8]) -> Option<Config> {
    // What a newer version wrote is kept too (`Config::unknown`).
    Config::parse(std::str::from_utf8(bytes).ok()?).ok()
}

impl Merge for ConfigWrite {
    fn merge(&self, base: &[u8], ours: &[u8], disk: &[u8]) -> Option<Vec<u8>> {
        let (ours, disk) = (read_config(ours)?, read_config(disk)?);
        merge_config(read_config(base).as_ref(), &ours, &disk).to_bytes()
    }

    fn written(&self, ours: &[u8], written: &[u8]) {
        // Nothing another process wrote came in: nothing to read.
        if ours == written {
            return;
        }
        let (Some(inner), Some(ours), Some(written)) = (
            self.inner.upgrade(),
            read_config(ours),
            read_config(written),
        ) else {
            return;
        };
        if ours != written {
            // Merged under the lock, and written again from there (`Merge::written`): a change
            // made between a read and the take would be lost, in RAM and on disk.
            inner.take_config_from(|now| merge_config(Some(&ours), now, &written));
        }
    }
}

fn usage_sub(a: Usage, b: Usage) -> Usage {
    Usage {
        input: a.input.saturating_sub(b.input),
        cache_read: a.cache_read.saturating_sub(b.cache_read),
        cache_write: a.cache_write.saturating_sub(b.cache_write),
        output: a.output.saturating_sub(b.output),
        web_searches: a.web_searches.saturating_sub(b.web_searches),
        cache_write_long: a.cache_write_long.saturating_sub(b.cache_write_long),
    }
}

fn plus(mut a: Usage, b: Usage) -> Usage {
    a.add(b);
    a
}

/// A connector's usage merged: what this process counted since `base` is added to the disk's
/// (each process's calls count once), plan windows by the latest report. A window this process
/// deleted since `base` goes, unless another process reported it again since (newer on disk).
fn merge_connector_usage(
    base: Option<&ConnectorUsage>,
    ours: &ConnectorUsage,
    disk: &ConnectorUsage,
) -> ConnectorUsage {
    let zero = ConnectorUsage::default();
    let b = base.unwrap_or(&zero);
    let mut m = disk.clone();
    m.total = plus(disk.total, usage_sub(ours.total, b.total));
    m.total_micros = disk.total_micros + ours.total_micros.saturating_sub(b.total_micros);
    // Today: the latest day; what each side counted that day.
    let day = ours.day.clone().max(disk.day.clone());
    let same = |u: &ConnectorUsage| u.day == day;
    let (b_today, b_micros) = if b.day == ours.day {
        (b.today, b.today_micros)
    } else {
        (Usage::default(), 0)
    };
    let (o_today, o_micros) = if same(ours) {
        (
            usage_sub(ours.today, b_today),
            ours.today_micros.saturating_sub(b_micros),
        )
    } else {
        (Usage::default(), 0)
    };
    let (d_today, d_micros) = if same(disk) {
        (disk.today, disk.today_micros)
    } else {
        (Usage::default(), 0)
    };
    // Each speed's share as the cost: what the disk has that day, plus what ours added since base.
    // Copied: the merge builds a new book from the three (two speeds at most each, and an empty
    // map allocates nothing).
    let speeds = |u: &ConnectorUsage, counts: bool| {
        if counts {
            u.today_speed_micros.clone()
        } else {
            std::collections::BTreeMap::new()
        }
    };
    let b_speeds = speeds(b, b.day == ours.day);
    let mut m_speeds = speeds(disk, same(disk));
    if same(ours) {
        for (speed, &micros) in &ours.today_speed_micros {
            let before = b_speeds.get(speed).copied().unwrap_or(0);
            // Owned: the merged book keeps its keys.
            *m_speeds.entry(speed.clone()).or_default() += micros.saturating_sub(before);
        }
    }
    // The day's moves: the disk's, with those of ours it does not have, in their order.
    m.today_moves = if same(disk) {
        disk.today_moves.clone()
    } else {
        Vec::new()
    };
    if same(ours) {
        for mv in &ours.today_moves {
            if !m.today_moves.contains(mv) {
                // Cloned: the merged book keeps its own (a few words each).
                m.today_moves.push(mv.clone());
            }
        }
        m.today_moves.sort_by_key(|mv| mv.0);
        let over = m.today_moves.len().saturating_sub(crate::usage::MOVES_KEPT);
        m.today_moves.drain(..over);
    }
    m.day = day;
    m.today = plus(d_today, o_today);
    m.today_micros = d_micros + o_micros;
    m.today_speed_micros = m_speeds;
    for (name, w) in &ours.windows {
        let newer = m.windows.get(name).is_none_or(|d| w.seen_at > d.seen_at);
        if newer {
            m.windows.insert(name.clone(), w.clone());
        }
    }
    if let Some(b) = base {
        for (name, known) in &b.windows {
            let deleted_here = !ours.windows.contains_key(name);
            if deleted_here
                && m.windows
                    .get(name)
                    .is_some_and(|d| d.seen_at <= known.seen_at)
            {
                m.windows.remove(name);
            }
        }
    }
    m.plan = pick(base.map(|b| &b.plan), &ours.plan, &disk.plan);
    m.identity = pick(base.map(|b| &b.identity), &ours.identity, &disk.identity);
    m.was = pick(base.map(|b| &b.was), &ours.was, &disk.was);
    m.resets = pick(base.map(|b| &b.resets), &ours.resets, &disk.resets);
    m
}

pub(crate) fn merge_usage(base: Option<&UsageMap>, ours: &UsageMap, disk: &UsageMap) -> UsageMap {
    let mut out = disk.clone();
    for (k, o) in ours {
        let merged = match disk.get(k) {
            Some(d) => merge_connector_usage(base.and_then(|b| b.get(k)), o, d),
            None => o.clone(),
        };
        out.insert(k.clone(), merged);
    }
    out
}

/// Writes the usage, merged with what another process counted meanwhile.
pub(crate) struct UsageWrite {
    pub inner: Weak<Inner>,
}

impl Merge for UsageWrite {
    fn merge(&self, base: &[u8], ours: &[u8], disk: &[u8]) -> Option<Vec<u8>> {
        let ours: UsageMap = serde_json::from_slice(ours).ok()?;
        let disk: UsageMap = serde_json::from_slice(disk).ok()?;
        let base: Option<UsageMap> = serde_json::from_slice(base).ok();
        serde_json::to_vec(&merge_usage(base.as_ref(), &ours, &disk)).ok()
    }

    fn written(&self, ours: &[u8], written: &[u8]) {
        // Nothing another process counted came in (after nearly every call): nothing to read.
        if ours == written {
            return;
        }
        let (Some(inner), Ok(ours), Ok(written)) = (
            self.inner.upgrade(),
            serde_json::from_slice::<UsageMap>(ours),
            serde_json::from_slice::<UsageMap>(written),
        ) else {
            return;
        };
        if ours != written {
            {
                let mut usage = inner.usage.lock();
                usage.by = merge_usage(Some(&ours), &usage.by, &written);
            }
            // Written again from RAM, which holds what came in now (`Merge::written`).
            inner.save_usage();
            inner.emit_connectors();
        }
    }
}

impl Inner {
    /// A meta written: what another process had written there came in; it is taken in RAM, the
    /// other's draft lines go to the composer, and what it queued in a conversation this
    /// process holds and does not work on goes.
    pub(crate) fn meta_written(self: &Arc<Self>, ours: Meta, written: Meta) {
        let id = written.id.clone();
        let (extra, grew) = {
            let mut convs = self.convs.lock();
            convs.set_base(written.clone());
            if same_meta(&ours, &written) {
                return;
            }
            let Some(now) = convs.get(&id).cloned() else {
                return;
            };
            let m = merge_meta(Some(&ours), &now, &written);
            let grew = m.meta.queue.len() > now.queue.len();
            // Written again from RAM, which holds what came in now (`Merge::written`).
            convs.took_in(m.meta);
            (m.extra, grew)
        };
        self.took_meta(&id, extra, grew);
    }

    /// After a meta came in from another process: its draft lines to the composer, its queue
    /// sent if this process holds the conversation and nothing runs there.
    pub(crate) fn took_meta(self: &Arc<Self>, id: &str, extra: String, grew: bool) {
        if !extra.is_empty() {
            self.draft_back(id, extra);
        }
        if grew && self.chats.lock().contains_key(id) && !self.at_work(id) {
            self.release_queue(id);
        }
        self.emit_conversations();
    }

    /// The settings as they are now (merged with another process's), made from the current ones
    /// under the lock and queued to their file under it too (another process's change taken
    /// in: bytes queued before it came in must not stay, `Merge::written`): connectors that
    /// changed start afresh, and what waited on them goes.
    pub(crate) fn take_config_from(self: &Arc<Self>, f: impl FnOnce(&Config) -> Config) {
        let (before, new) = {
            let mut c = self.config.write();
            let mut new = f(&c);
            // Merged in the other file's order: each connector back among its provider's.
            crate::providers::group(&mut new.connectors);
            self.save_config(&new);
            if *c == new {
                return;
            }
            // Copied: the connectors before, to start afresh those that changed; the settings, one
            // copy in RAM and one to compare after the lock.
            let before = c.connectors.clone();
            *c = new.clone();
            (before, new)
        };
        self.took_config(before, &new);
    }

    /// After the settings changed: connectors that changed start afresh.
    fn took_config(self: &Arc<Self>, before: Vec<ConnectorConfig>, new: &Config) {
        if before == new.connectors {
            self.emit_connectors();
            return;
        }
        {
            let (mut links, mut limits) = (self.links.lock(), self.limits.lock());
            for c in &new.connectors {
                if !before.contains(c) {
                    links.remove(&c.id);
                    limits.remove(&c.id);
                }
            }
        }
        self.rebuild_providers();
        self.emit_connectors();
        self.resume_all();
    }
}

#[cfg(test)]
mod tests;
