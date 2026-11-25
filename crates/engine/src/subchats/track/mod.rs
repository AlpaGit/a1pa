//! The track of a conversation's children, near its composer, the same in every interface: who
//! they are, what each one does, said in words ("2 au travail, 1 en échec, 1 attend"), and what
//! the user does with them (open one, tidy the finished ones, detach one, stop all). The children
//! live in their parent's track, not in the list, until the user detaches them; what waits for the
//! user in one, or in one it started, or in one of their branches, rises to the conversation of
//! the list they all come from, never hidden.

use std::collections::{HashMap, HashSet};

use crate::Engine;
use crate::conversations::Meta;

pub mod agents;
#[cfg(test)]
mod tests;

words! {
    track_working { fr: "{n} au travail", en: "{n} working" }
    track_failed { fr: "{n} en échec", en: "{n} failed" }
    track_waiting_one { fr: "1 attend", en: "1 waits" }
    track_waiting_many { fr: "{n} attendent", en: "{n} wait" }
    track_rest_one { fr: "1 sous-conversation", en: "1 sub-conversation" }
    track_rest_many { fr: "{n} sous-conversations", en: "{n} sub-conversations" }
    track_state_working { fr: "au travail", en: "working" }
    track_state_waiting { fr: "attend ton accord", en: "waits for your approval" }
    track_state_blocked { fr: "attend", en: "waits" }
    track_row_waits { fr: "Une sous-conversation attend", en: "A sub-conversation waits" }
    track_state_below { fr: "une de ses sous-conversations attend", en: "one of its sub-conversations waits" }
    track_state_failed { fr: "en échec", en: "failed" }
    track_state_rest { fr: "au repos", en: "at rest" }
    track_tidy { fr: "Ranger les finies", en: "Tidy the finished ones" }
    track_stop_all { fr: "Tout arrêter", en: "Stop all" }
    track_detach { fr: "Détacher", en: "Detach" }
    track_title { fr: "Sous-conversations", en: "Sub-conversations" }
    track_current { fr: "En cours ou à traiter", en: "In progress or needing attention" }
    track_state_pending { fr: "travail en attente ou en arrière-plan", en: "work pending or in the background" }
    track_state_descendants { fr: "un de ses sous-agents est actif", en: "one of its subagents is active" }
    track_tidied_one { fr: "1 sous-conversation rangée", en: "1 sub-conversation tidied" }
    track_tidied_many { fr: "{n} sous-conversations rangées", en: "{n} sub-conversations tidied" }
    track_detached { fr: "Sous-conversation détachée", en: "Sub-conversation detached" }
    track_tidied_actions { fr: "{n} rangements", en: "{n} tidyings" }
    track_detached_many { fr: "{n} sous-conversations détachées", en: "{n} sub-conversations detached" }
}

/// What a child does now. Copied: a tag.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Working,
    /// Its coding agent waits for the user's approval.
    Waiting,
    /// Its goal is blocked: it waits for the user's word.
    Blocked,
    /// Something it started (or one of those) calls the user: a row that leads to it.
    Below,
    /// Its last turn failed in a way only someone can repair.
    Failed,
    AtRest,
}

impl State {
    pub fn words(self) -> &'static str {
        match self {
            State::Working => track_state_working(),
            State::Waiting => track_state_waiting(),
            State::Blocked => track_state_blocked(),
            State::Below => track_state_below(),
            State::Failed => track_state_failed(),
            State::AtRest => track_state_rest(),
        }
    }

    /// Whether it calls the user (an approval, a blocked goal, a failure): it rises to the
    /// conversation of the list it comes from, never hidden.
    pub fn calls(self) -> bool {
        matches!(
            self,
            State::Waiting | State::Blocked | State::Below | State::Failed
        )
    }

    /// How much it asks the user's eyes: a family of branches shows its most pressing one.
    fn rank(self) -> u8 {
        match self {
            State::Waiting => 5,
            State::Blocked => 4,
            State::Below => 3,
            State::Working => 2,
            State::Failed => 1,
            State::AtRest => 0,
        }
    }
}

/// What makes a conversation's state, as an interface knows it from the engine's events (and the
/// engine of its own). Copied: four flags.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Facts {
    /// An approval of its coding agent waits for the user.
    pub asks: bool,
    /// Its goal is blocked.
    pub blocked: bool,
    /// A turn of it works now.
    pub working: bool,
    /// Its last turn failed in a way only someone can repair.
    pub failed: bool,
}

impl Facts {
    /// The facts its meta holds (its goal), the others as the caller knows them.
    pub fn of(meta: &Meta, asks: bool, working: bool, failed: bool) -> Facts {
        Facts {
            asks,
            blocked: crate::goal::waits_for_user(meta.goal.as_ref()),
            working,
            failed,
        }
    }
}

/// What a conversation does now, by its facts: the one rule of every interface and of the
/// engine's tidying. An approval comes first, then a blocked goal, then work, then a failure.
pub fn state(facts: Facts) -> State {
    if facts.asks {
        State::Waiting
    } else if facts.blocked {
        State::Blocked
    } else if facts.working {
        State::Working
    } else if facts.failed {
        State::Failed
    } else {
        State::AtRest
    }
}

/// The state a family of branches shows: its most pressing member's.
pub fn most(states: impl IntoIterator<Item = State>) -> State {
    states
        .into_iter()
        .max_by_key(|s| s.rank())
        .unwrap_or(State::AtRest)
}

/// A child in a track: the family of branches that grew from the conversation another one
/// started. Borrowed from the list it was read from.
#[derive(Debug)]
pub struct Child<'a> {
    /// The conversation that was started (its family's root): the one that reports.
    pub root: &'a Meta,
    /// Its most recently updated member, not in the trash: what its row shows and opens.
    pub latest: &'a Meta,
    /// Its members not in the trash, the root first.
    pub members: Vec<&'a Meta>,
}

/// The children in the track of conversation `id`: the conversations started by it, or by one it
/// branched from before the branch was cut (the branch shares their start), not detached, not in
/// the trash, not tidied, one per family of branches; the most recently updated first.
pub fn children<'a>(list: impl IntoIterator<Item = &'a Meta>, id: &str) -> Vec<Child<'a>> {
    // Borrowed: an index of the list's own metas, made once per call.
    let by_id: HashMap<&str, &Meta> = list.into_iter().map(|m| (m.id.as_str(), m)).collect();
    let mut out = kids(
        &by_id,
        id,
        |m| m.trashed.is_none() && !m.settled,
        |m| m.trashed.is_none(),
    );
    out.sort_by(|a, b| {
        b.latest
            .updated
            .cmp(&a.latest.updated)
            .then_with(|| b.root.id.cmp(&a.root.id))
    });
    out
}

/// Every conversation below `id` in the tracks that `take` keeps, at any depth: its children's
/// families (their branches included), then theirs. What stops, goes to the trash and comes back
/// with it. A bounded walk.
pub(crate) fn tree<'a>(
    list: impl IntoIterator<Item = &'a Meta>,
    id: &str,
    take: impl Fn(&Meta) -> bool,
) -> Vec<&'a Meta> {
    // Borrowed: an index of the list's own metas, made once per call.
    let by_id: HashMap<&str, &Meta> = list.into_iter().map(|m| (m.id.as_str(), m)).collect();
    // Borrowed: the conversations found, and those still to look under.
    let mut out: Vec<&Meta> = Vec::new();
    let mut next: Vec<&str> = vec![id];
    while let Some(at) = next.pop() {
        for c in kids(&by_id, at, &take, &take) {
            for m in c.members {
                if m.id != id && !out.iter().any(|o| o.id == m.id) {
                    out.push(m);
                    next.push(m.id.as_str());
                }
            }
        }
        if out.len() > 10_000 {
            break;
        }
    }
    out
}

/// The conversation that started `id`'s family of branches, while it is not in the trash, with
/// that family's root (the one it started, which reports to it): what a child's line names and
/// opens, what detaching it changes.
pub fn launcher<'a>(
    list: impl IntoIterator<Item = &'a Meta>,
    id: &str,
) -> Option<(&'a Meta, &'a Meta)> {
    // Borrowed: an index of the list's own metas, made once per call.
    let by_id: HashMap<&str, &Meta> = list.into_iter().map(|m| (m.id.as_str(), m)).collect();
    let root = branch_root(&by_id, by_id.get(id)?);
    let by = by_id.get(root.launched_by.as_deref()?)?;
    (by.trashed.is_none() && by.id != root.id).then_some((root, *by))
}

/// Conversation `id` and those it branched from, each with the moment before which a child it
/// started is shared by `id` (none for `id` itself: a branch shares only the children started
/// before it was cut). A bounded walk.
fn branch_line<'a>(by_id: &HashMap<&'a str, &'a Meta>, id: &str) -> Vec<(&'a str, Option<i64>)> {
    // Borrowed: a few ids of the list's own metas.
    let mut out: Vec<(&str, Option<i64>)> = Vec::new();
    let mut at = by_id.get(id).copied();
    let mut before: Option<i64> = None;
    while let Some(m) = at {
        if out.len() >= 64 || out.iter().any(|(i, _)| *i == m.id) {
            break;
        }
        out.push((m.id.as_str(), before));
        before = Some(before.map_or(m.created, |b| b.min(m.created)));
        at = m
            .parent
            .as_ref()
            .and_then(|p| by_id.get(p.id.as_str()).copied());
    }
    out
}

/// Whether `m` was started by a conversation of `line` (`branch_line`), before its cut.
fn started_in(line: &[(&str, Option<i64>)], m: &Meta) -> bool {
    m.launched_by.as_deref().is_some_and(|by| {
        line.iter()
            .any(|(i, before)| *i == by && before.is_none_or(|b| m.created < b))
    })
}

/// The children of `id`'s line, one per family: their roots kept by `roots`, their members (the
/// root first) by `members`.
fn kids<'a>(
    by_id: &HashMap<&'a str, &'a Meta>,
    id: &str,
    roots: impl Fn(&Meta) -> bool,
    members: impl Fn(&Meta) -> bool,
) -> Vec<Child<'a>> {
    let line = branch_line(by_id, id);
    // Each child's index in `out`, by its root. Borrowed: the list's own ids, a few.
    let mut index: HashMap<&str, usize> = HashMap::new();
    // Allocated: the children, a few.
    let mut out: Vec<Child> = Vec::new();
    for m in by_id.values().copied() {
        if roots(m) && started_in(&line, m) {
            index.insert(m.id.as_str(), out.len());
            out.push(Child {
                root: m,
                latest: m,
                // Allocated: the family's members, a few.
                members: vec![m],
            });
        }
    }
    if out.is_empty() {
        return out;
    }
    // The branches of each child join it.
    for m in by_id.values().copied() {
        if m.parent.is_none() || !members(m) {
            continue;
        }
        let Some(&k) = index.get(branch_root(by_id, m).id.as_str()) else {
            continue;
        };
        let child = &mut out[k];
        child.members.push(m);
        if m.updated > child.latest.updated {
            child.latest = m;
        }
    }
    out
}

/// The conversation a branch grew from, up through its forks; itself when it is no branch. A
/// bounded walk: a damaged chain never loops.
fn branch_root<'a>(by_id: &HashMap<&str, &'a Meta>, m: &'a Meta) -> &'a Meta {
    let mut at = m;
    for _ in 0..64 {
        match at.parent.as_ref().and_then(|p| by_id.get(p.id.as_str())) {
            Some(p) => at = p,
            None => break,
        }
    }
    at
}

/// Where the conversations of the tracks show in the list, made once per list laid out: for each
/// one that lives in a track, the conversation of the list it rises to, up through its branches
/// and those that started them, whatever the depth.
pub struct Tracks<'a> {
    /// Each conversation that lives in a track, and the one whose track it is in.
    up: HashMap<&'a str, &'a str>,
    /// Each conversation that lives in a track, and the conversation of the list it rises to.
    top: HashMap<&'a str, &'a str>,
}

impl<'a> Tracks<'a> {
    pub fn new(list: impl IntoIterator<Item = &'a Meta>) -> Tracks<'a> {
        // Borrowed: an index of the list's own metas, made once per list laid out.
        let by_id: HashMap<&str, &Meta> = list.into_iter().map(|m| (m.id.as_str(), m)).collect();
        // The conversation that started each one's family, when it lives in its track.
        // Borrowed: the list's own ids, the tracks' children only.
        let up: HashMap<&str, &str> = by_id
            .values()
            .filter_map(|m| {
                let root = branch_root(&by_id, m);
                let by = by_id.get(root.launched_by.as_deref()?)?;
                (by.trashed.is_none()
                    && root.trashed.is_none()
                    && !root.settled
                    && by.id != root.id)
                    .then_some((m.id.as_str(), by.id.as_str()))
            })
            .collect();
        // Borrowed: the list's own ids, the tracks' children only.
        let mut top: HashMap<&str, &str> = HashMap::new();
        for (&m, &by) in &up {
            let mut at = by;
            // Up through those that started them; what is known already ends the walk, and a
            // bound guards against a damaged chain.
            for _ in 0..64 {
                if let Some(&known) = top.get(at) {
                    at = known;
                    break;
                }
                match up.get(at) {
                    Some(&next) => at = next,
                    None => break,
                }
            }
            top.insert(m, at);
        }
        Tracks { up, top }
    }

    /// The conversations, at any level, with something that calls the user under them in their
    /// track (a child, a grandchild, a branch of one): `calls` says which conversations call.
    /// A child row in a track says so, and leads to it.
    pub fn below(
        &self,
        list: impl IntoIterator<Item = &'a Meta>,
        calls: impl Fn(&Meta) -> bool,
    ) -> HashSet<&'a str> {
        // Borrowed: the list's own ids, those above a call only.
        let mut out = HashSet::new();
        for m in list {
            if m.trashed.is_some() || !calls(m) {
                continue;
            }
            let mut at = m.id.as_str();
            // A bounded walk: a damaged chain never loops.
            for _ in 0..64 {
                match self.up.get(at) {
                    Some(&by) if out.insert(by) => at = by,
                    _ => break,
                }
            }
        }
        out
    }

    /// Whether conversation `id` lives in a track rather than in the list.
    pub fn attached(&self, id: &str) -> bool {
        self.top.contains_key(id)
    }

    /// The immediate launcher of an attached family, including a branch of that family.
    pub fn parent(&self, id: &str) -> Option<&'a str> {
        self.up.get(id).copied()
    }

    /// Each conversation that lives in a track, and the conversation of the list it shows under.
    pub fn tops(&self) -> impl Iterator<Item = (&'a str, &'a str)> + '_ {
        self.top.iter().map(|(m, top)| (*m, *top))
    }

    /// The conversation of the list `id` shows under: itself when it is in the list.
    pub fn top<'s>(&'s self, id: &'s str) -> &'s str {
        self.top.get(id).copied().unwrap_or(id)
    }

    /// The conversations of the list under which something calls the user in a track, at any
    /// depth: `calls` says which conversations call (an approval, a blocked goal, a failure).
    pub fn risen(
        &self,
        list: impl IntoIterator<Item = &'a Meta>,
        calls: impl Fn(&Meta) -> bool,
    ) -> HashSet<&'a str> {
        // Borrowed: the list's own ids, those under a call only.
        list.into_iter()
            .filter(|m| m.trashed.is_none() && calls(m))
            .filter_map(|m| self.top.get(m.id.as_str()).copied())
            .collect()
    }
}

/// The track's line for its children's `states`; None: no child.
pub fn line(states: &[State]) -> Option<String> {
    if states.is_empty() {
        return None;
    }
    let count = |f: fn(&State) -> bool| states.iter().filter(|x| f(x)).count();
    let working = count(|s| *s == State::Working);
    let failed = count(|s| *s == State::Failed);
    let waiting = count(|s| matches!(s, State::Waiting | State::Blocked | State::Below));
    let n = |words: &str, k: usize| words.replace("{n}", &k.to_string());
    // Allocated: the line's parts, once per drawing.
    let mut parts = Vec::new();
    if working > 0 {
        parts.push(n(track_working(), working));
    }
    if failed > 0 {
        parts.push(n(track_failed(), failed));
    }
    match waiting {
        0 => {}
        1 => parts.push(track_waiting_one().to_string()),
        k => parts.push(n(track_waiting_many(), k)),
    }
    if parts.is_empty() {
        return Some(match states.len() {
            1 => track_rest_one().to_string(),
            k => n(track_rest_many(), k),
        });
    }
    Some(parts.join(", "))
}

/// How many children an undo notice says were tidied.
pub fn tidied(n: usize) -> String {
    match n {
        1 => track_tidied_one().to_string(),
        // Allocated: the notice's words.
        k => track_tidied_many().replace("{n}", &k.to_string()),
    }
}

/// What a grouped undo notice says of `n` actions of one kind: tidyings, or detachings.
pub fn grouped(detached: bool, n: usize) -> String {
    let words = if detached {
        track_detached_many()
    } else {
        track_tidied_actions()
    };
    // Allocated: the notice's words.
    words.replace("{n}", &n.to_string())
}

impl Engine {
    /// The children of `id` at rest leave its track for the list's settled ones (tidied): still
    /// its children, reporting to it should they work again. Those it tidied, for Undo.
    pub fn tidy(&self, id: &str) -> Vec<String> {
        self.tidy_only(id, None)
    }

    /// Redo of `tidy`: of the children `ids`, those still at rest leave `id`'s track again, the
    /// same way (nothing else of them changes); a child come to rest since was not in the group
    /// and stays, as one at work again. Those it tidied, for the next Undo.
    pub fn retidy(&self, id: &str, ids: &[String]) -> Vec<String> {
        self.tidy_only(id, Some(ids))
    }

    /// `tidy`, among the children `only` names when it does.
    fn tidy_only(&self, id: &str, only: Option<&[String]>) -> Vec<String> {
        let inner = &self.inner;
        // Owned: each child's root and members outlive the list's lock (a few children), each
        // member with what its meta says (mail on its way, a blocked goal); the rest of their
        // facts is read after it.
        type Member = (String, bool, bool);
        let kids: Vec<(String, Vec<Member>)> = {
            let convs = inner.convs.lock();
            children(convs.iter(), id)
                .into_iter()
                .filter(|c| only.is_none_or(|o| o.contains(&c.root.id)))
                .map(|c| {
                    let members = c
                        .members
                        .iter()
                        .map(|m| {
                            let blocked = crate::goal::waits_for_user(m.goal.as_ref());
                            (m.id.clone(), !m.mail.is_empty(), blocked)
                        })
                        .collect();
                    (c.root.id.clone(), members)
                })
                .collect()
        };
        let at_rest = |(m, mail, blocked): &Member| {
            let facts = Facts {
                asks: inner.approvals.waits(m),
                blocked: *blocked,
                working: inner.at_work(m),
                failed: inner.subchats.failing.lock().contains(m),
            };
            !mail && state(facts) == State::AtRest
        };
        // What it started, at any depth: one that works or calls the user keeps it in the
        // track.
        let calls_below = |root: &str| {
            inner.descendants(root).iter().any(|d| {
                let blocked = inner
                    .convs
                    .lock()
                    .get(d)
                    .is_some_and(|m| crate::goal::waits_for_user(m.goal.as_ref()));
                blocked
                    || inner.approvals.waits(d)
                    || inner.at_work(d)
                    || inner.subchats.failing.lock().contains(d)
            })
        };
        // Owned: the roots tidied, returned for the Undo.
        let done: Vec<String> = kids
            .into_iter()
            .filter(|(root, members)| members.iter().all(at_rest) && !calls_below(root))
            .map(|(root, _)| root)
            .collect();
        if done.is_empty() {
            return done;
        }
        {
            let mut convs = inner.convs.lock();
            for c in &done {
                convs.update(c, |m| m.settled = true);
            }
        }
        inner.emit_conversations();
        done
    }

    /// Undo of `tidy`: `ids` back in `id`'s track.
    pub fn untidy(&self, id: &str, ids: Vec<String>) {
        {
            let mut convs = self.inner.convs.lock();
            // Started in `id`'s line (a branch's track shows its parent's children): those alone
            // come back, whoever asks. Owned: the ids outlive the index's borrow of the list.
            let back: Vec<String> = {
                // Borrowed: an index of the list's own metas.
                let by_id: HashMap<&str, &Meta> =
                    convs.iter().map(|m| (m.id.as_str(), m)).collect();
                let line = branch_line(&by_id, id);
                ids.iter()
                    .filter(|c| by_id.get(c.as_str()).is_some_and(|m| started_in(&line, m)))
                    .cloned()
                    .collect()
            };
            for c in &back {
                convs.update(c, |m| m.settled = false);
            }
        }
        self.inner.emit_conversations();
    }

    /// Undo of `detach`: child `id` back in the track of `to`, which started it, reporting to it
    /// again; nothing when it has a parent again already, or `to` is gone.
    pub fn reattach(&self, id: &str, to: &str) {
        {
            let mut convs = self.inner.convs.lock();
            // Never under one it started itself: a chain that loops would hide both.
            let below = tree(convs.iter(), id, |_| true).iter().any(|m| m.id == to);
            if id == to
                || below
                || convs.get(to).is_none()
                || convs.get(id).is_none_or(|m| m.launched_by.is_some())
            {
                return;
            }
            // Owned: the meta keeps the id it reports to.
            convs.update(id, |m| m.launched_by = Some(to.to_string()));
        }
        self.inner.emit_conversations();
    }
}
