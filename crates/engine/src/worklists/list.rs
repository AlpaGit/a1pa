//! A work list as its events make it (`journal`): its items in their rank, each with its state,
//! the conversation that holds it, its notes and questions. Replayed at each start, changed by one
//! event at a time; never written whole.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use super::journal::Event;

/// How many items a1pa's own chats work on at once, by default (`List::parallel`).
pub const PARALLEL: u8 = 2;

/// How many at once the interfaces offer at most (from 1).
pub const PARALLEL_MOST: u8 = 4;

/// An item's state.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum State {
    Todo,
    Doing,
    Done,
    Verified,
    Dropped,
}

impl State {
    /// As the tools say it and take it.
    pub fn word(self) -> &'static str {
        match self {
            State::Todo => "todo",
            State::Doing => "doing",
            State::Done => "done",
            State::Verified => "verified",
            State::Dropped => "dropped",
        }
    }

    pub fn from_word(word: &str) -> Option<State> {
        Some(match word.trim().to_ascii_lowercase().as_str() {
            "todo" | "to do" => State::Todo,
            "doing" | "in progress" => State::Doing,
            "done" => State::Done,
            "verified" => State::Verified,
            "dropped" => State::Dropped,
            _ => return None,
        })
    }

    /// Whether what waits after an item in this state may begin.
    pub fn finished(self) -> bool {
        matches!(self, State::Done | State::Verified | State::Dropped)
    }
}

/// Where an item's review by a1pa stands. Cloned with the item it is part of.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Phase {
    #[default]
    None,
    /// Its reviewer, a conversation of its own, reads the work.
    Running(String),
    /// The reviewer found points: the holder's next turn fixes or contests them.
    Answering,
    /// Its review stopped before it ended (the user's Stop, the item changed under it, a
    /// failure only the user repairs): done, unreviewed, not reviewed again on its own; the user
    /// asks again (`Edit::Review`), marks it verified or gives it back to work.
    Stopped,
}

/// A short note in an item's journal. Cloned with the item it is part of.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Note {
    /// The conversation that wrote it; None: the user.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub by: Option<String>,
    pub text: String,
    pub at: i64,
}

/// A question an item's holder asked the user (`ask_user`), and its answer. Cloned with the item.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Asked {
    pub n: u32,
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub answer: Option<String>,
}

/// An item of a list. Cloned with the list it is part of, which every interface keeps.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Item {
    /// Its number in the list: stable, never given again.
    pub id: u32,
    pub title: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub what: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub done_when: String,
    pub state: State,
    /// The items it waits for.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub after: Vec<u32>,
    /// The conversation that holds it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub holder: Option<String>,
    /// Where its holder's journal stood when it took it: its review reads from there.
    #[serde(default)]
    pub from: u64,
    /// The conversation that added it; None: the user.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub by: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<Note>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub asked: Vec<Asked>,
    #[serde(default)]
    pub review: Phase,
    /// When something last happened to it.
    pub changed: i64,
    /// Its holder's turns that ended with nothing new on it since (in memory: a restart starts
    /// again from none). The panel says it gently from `QUIET`, never a nudge to the agent.
    #[serde(default)]
    pub quiet: u32,
    /// When it last changed as its holder's last turn ended saw it (`quiet`).
    #[serde(skip)]
    pub seen: i64,
}

/// From this many of its holder's turns without news, an item held says so in the panel.
pub const QUIET: u32 = 3;

impl Item {
    /// Its questions the user has not answered yet.
    pub fn open_questions(&self) -> usize {
        self.asked.iter().filter(|q| q.answer.is_none()).count()
    }
}

/// The last handoff of a list's work: only the latest is read.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Handoff {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub by: Option<String>,
    pub text: String,
    pub at: i64,
}

/// A work list. Cloned for the interfaces, which keep the lists they show.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct List {
    pub id: String,
    pub title: String,
    /// The project it belongs to (a folder); None: no folder.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project: Option<PathBuf>,
    /// Its rules, a short text; empty: the project's instructions file.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub rules: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub handoff: Option<Handoff>,
    /// Its items in their rank, those removed left out.
    pub items: Vec<Item>,
    /// The conversation that coordinates it: its items' chats are its children.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub coordinator: Option<String>,
    /// a1pa starts the next items' chats.
    #[serde(default)]
    pub running: bool,
    /// How many items a1pa's chats work on at once.
    pub parallel: u8,
    /// The user's presets its chats run on (`presets`); None: the coordinator's choice, and the
    /// reviewer's model of the settings.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub executor: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reviewer: Option<String>,
    pub made: i64,
    pub changed: i64,
    #[serde(default)]
    pub trashed: bool,
    /// The number the next item takes.
    #[serde(default)]
    pub next: u32,
}

impl List {
    /// A list made by its first event.
    pub(super) fn new(id: String, at: i64) -> List {
        List {
            id,
            title: String::new(),
            project: None,
            rules: String::new(),
            handoff: None,
            items: Vec::new(),
            coordinator: None,
            running: false,
            parallel: PARALLEL,
            executor: None,
            reviewer: None,
            made: at,
            changed: at,
            trashed: false,
            next: 1,
        }
    }

    pub fn item(&self, id: u32) -> Option<&Item> {
        self.items.iter().find(|i| i.id == id)
    }

    fn item_mut(&mut self, id: u32) -> Option<&mut Item> {
        self.items.iter_mut().find(|i| i.id == id)
    }

    /// Whether item `i` waits for nothing: every item it is after finished (or gone).
    pub fn ready(&self, i: &Item) -> bool {
        i.after
            .iter()
            .all(|a| self.item(*a).is_none_or(|x| x.state.finished()))
    }

    /// The first item that is free to take, in rank: to do, held by no conversation alive
    /// (`alive`), waiting for nothing.
    pub fn next_free(&self, alive: impl Fn(&str) -> bool) -> Option<&Item> {
        self.items
            .iter()
            .find(|i| self.free(i, &alive) && self.ready(i))
    }

    /// Whether item `i` may be taken: to do, or held by a conversation no longer alive.
    pub fn free(&self, i: &Item, alive: &impl Fn(&str) -> bool) -> bool {
        match i.state {
            State::Todo => i.holder.as_deref().is_none_or(|h| !alive(h)),
            State::Doing => i.holder.as_deref().is_none_or(|h| !alive(h)),
            _ => false,
        }
    }

    /// The items conversation `id` holds and works on (not finished).
    pub fn held_by<'a>(&'a self, id: &'a str) -> impl Iterator<Item = &'a Item> + 'a {
        self.items
            .iter()
            .filter(move |i| i.holder.as_deref() == Some(id) && !i.state.finished())
    }

    /// Whether a1pa led the list once (a coordinator, or an item that went to a chat): paused,
    /// it resumes rather than starts, in every interface.
    pub fn led(&self) -> bool {
        self.coordinator.is_some() || self.items.iter().any(|i| i.holder.is_some())
    }

    /// The items in each state, as the lines and the tools count them.
    pub fn counts(&self) -> [usize; 5] {
        let mut out = [0; 5];
        for i in &self.items {
            out[i.state as usize] += 1;
        }
        out
    }

    /// Event `ev` at `at` applied, moved in (the list keeps its texts: nothing is copied).
    /// Whether it changed anything (one this list can't take, an item gone, is left as it is).
    pub(super) fn apply(&mut self, ev: Event, at: i64) -> bool {
        let changed = self.apply_to(ev, at);
        if changed {
            self.changed = self.changed.max(at);
        }
        changed
    }

    fn apply_to(&mut self, ev: Event, at: i64) -> bool {
        match ev {
            Event::Made { title, project } => {
                self.title = title;
                self.project = project;
                self.made = at;
            }
            Event::Titled(t) => return replace(&mut self.title, t),
            Event::Rules(t) => return replace(&mut self.rules, t),
            Event::Parallel(n) => return replace(&mut self.parallel, n.max(1)),
            Event::Profiles { executor, reviewer } => {
                let a = replace(&mut self.executor, executor);
                return replace(&mut self.reviewer, reviewer) || a;
            }
            Event::Coordinator(c) => return replace(&mut self.coordinator, c),
            Event::Running(on) => return replace(&mut self.running, on),
            Event::Handoff { by, text } => self.handoff = Some(Handoff { by, text, at }),
            Event::Trashed(on) => return replace(&mut self.trashed, on),
            Event::Added {
                item,
                title,
                what,
                done_when,
                after,
                by,
            } => {
                if self.item(item).is_some() {
                    return false;
                }
                self.next = self.next.max(item + 1);
                self.items.push(Item {
                    id: item,
                    title,
                    what,
                    done_when,
                    state: State::Todo,
                    after,
                    holder: None,
                    from: 0,
                    by,
                    // Empty: no allocation until a note or a question comes.
                    notes: Vec::new(),
                    asked: Vec::new(),
                    review: Phase::None,
                    changed: at,
                    quiet: 0,
                    seen: at,
                });
                return true;
            }
            Event::Moved { item, before } => {
                // Before itself: nowhere to go.
                if before == Some(item) {
                    return false;
                }
                let Some(k) = self.items.iter().position(|i| i.id == item) else {
                    return false;
                };
                let moved = self.items.remove(k);
                let to = before
                    .and_then(|b| self.items.iter().position(|i| i.id == b))
                    .unwrap_or(self.items.len());
                self.items.insert(to, moved);
                return true;
            }
            Event::Removed { item } => {
                let before = self.items.len();
                self.items.retain(|i| i.id != item);
                return self.items.len() != before;
            }
            Event::Texts { item, .. }
            | Event::After { item, .. }
            | Event::Claimed { item, .. }
            | Event::Released { item }
            | Event::State { item, .. }
            | Event::Note { item, .. }
            | Event::Asked { item, .. }
            | Event::Answered { item, .. }
            | Event::Review { item, .. } => {
                let Some(i) = self.item_mut(item) else {
                    return false;
                };
                if !apply_item(i, ev, at) {
                    return false;
                }
                i.changed = at;
                i.quiet = 0;
            }
        }
        true
    }
}

/// `to` in `place`; whether it changed it.
fn replace<T: PartialEq>(place: &mut T, to: T) -> bool {
    let changed = *place != to;
    *place = to;
    changed
}

/// An event of item `i`'s applied to it, moved in; whether it changed it.
fn apply_item(i: &mut Item, ev: Event, at: i64) -> bool {
    match ev {
        Event::Texts {
            title,
            what,
            done_when,
            ..
        } => {
            i.title = title;
            i.what = what;
            i.done_when = done_when;
        }
        Event::After { after, .. } => i.after = after,
        Event::Claimed { by, from, .. } => {
            i.holder = Some(by);
            i.from = from;
            // Its quiet turns count from the claim.
            i.seen = at;
            if matches!(i.state, State::Todo) {
                i.state = State::Doing;
            }
            i.review = Phase::None;
        }
        Event::Released { .. } => {
            i.holder = None;
            if i.state == State::Doing {
                i.state = State::Todo;
            }
            i.review = Phase::None;
        }
        Event::State { state, .. } => {
            if i.state == state {
                return false;
            }
            i.state = state;
            if !matches!(state, State::Done) {
                i.review = Phase::None;
            }
            // To do again: no chat holds it any more, the next one takes it on.
            if state == State::Todo {
                i.holder = None;
            }
        }
        Event::Note { by, text, .. } => i.notes.push(Note { by, text, at }),
        Event::Asked { n, text, .. } => i.asked.push(Asked {
            n,
            text,
            answer: None,
        }),
        Event::Answered { n, text, .. } => {
            // A set of several questions: each answer fills the next one still open.
            let Some(q) = i.asked.iter_mut().find(|q| q.n == n && q.answer.is_none()) else {
                return false;
            };
            q.answer = Some(text);
        }
        Event::Review { phase, .. } => return replace(&mut i.review, phase),
        _ => {}
    }
    true
}
