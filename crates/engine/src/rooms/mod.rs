//! Rooms: conversations that talk as a group (docs/MEMORY.md §7.8). A room is a conversation of
//! its own whose meta holds `room`: its thread is a journal like any other (the posts, its
//! members' and the user's), Smart-Compact off (nobody reads its view), and no turn ever starts
//! in it. By default the conversations of a project are in that project's room, made at the
//! first post; the user puts any conversation in a room (it leaves its project's then: one room
//! at most), takes one out, disconnects one (it neither reads nor writes there, nor gets
//! anything), and merges two rooms.
//!
//! An agent posts with `room_post`, naming the members it speaks to with `@name`; a mention goes
//! to that member's conversation by its mail (`subchats::mail`): between two tool calls while it
//! works, else it opens a turn. Nothing runs for a room where nobody writes.

pub mod gesture;
pub mod prompt;
pub mod said;
#[cfg(test)]
mod tests;
mod tools;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use alpaa_core::Kind;
use alpaa_memory::NewMsg;
use serde::{Deserialize, Serialize};

use crate::conversations::{Meta, now_ms};
use crate::projects::Projects;
use crate::{Engine, EngineEvent, Inner};

/// What a room holds besides its thread. Cloned with the meta it is part of.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Room {
    /// The projects whose conversations are its members by default: one for a project's room,
    /// more after a merge, none for a room the user made.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub projects: Vec<PathBuf>,
    /// Conversations the user put in it, from anywhere.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub with: Vec<String>,
    /// Conversations of its projects the user took out of it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub without: Vec<String>,
    /// Members disconnected: they neither read nor write in it, nor get anything from it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub off: Vec<String>,
    /// Where each member last read (`room_read`): the room's message count then.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub read: BTreeMap<String, u64>,
}

/// A member of a room, as the tools and the interfaces name it. Cloned by the interfaces that
/// keep one past the list's borrow.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Member<'a> {
    pub meta: &'a Meta,
    /// Its short name in the room, for `@`: from its title, unique there.
    pub handle: String,
    /// Connected: it reads, writes and gets mentions.
    pub on: bool,
}

/// The project of conversation `m`: its first folder's (`Projects::of`).
fn project_of<'a>(m: &'a Meta, projects: &'a Projects) -> Option<&'a Path> {
    m.folders.first().map(|f| projects.of(f))
}

/// Whether `m` is a live room.
fn live_room(m: &Meta) -> bool {
    m.trashed.is_none() && m.room.is_some()
}

/// The room conversation `m` is in (None: none, or none made yet for its project). A room the
/// user put it in wins over its project's; a room is in none.
pub fn room_of<'a>(list: &[&'a Meta], m: &Meta, projects: &Projects) -> Option<&'a Meta> {
    // Borrowed: the few live rooms, found once.
    let rooms: Vec<&'a Meta> = list.iter().copied().filter(|r| live_room(r)).collect();
    room_among(&rooms, m, projects)
}

/// `room_of` among `rooms`, the live rooms of the list.
fn room_among<'a>(rooms: &[&'a Meta], m: &Meta, projects: &Projects) -> Option<&'a Meta> {
    if m.room.is_some() || m.trashed.is_some() {
        return None;
    }
    let held = |r: &&&'a Meta| r.room.as_ref().is_some_and(|x| x.with.contains(&m.id));
    if let Some(r) = rooms.iter().find(held) {
        return Some(r);
    }
    let project = project_of(m, projects)?;
    rooms.iter().copied().find(|r| {
        r.room
            .as_ref()
            .is_some_and(|x| x.projects.iter().any(|p| p == project) && !x.without.contains(&m.id))
    })
}

/// The members of room `room`, the oldest first, each with its short name. A conversation a
/// live branch was forked from is not one: its branch, where the user goes on, takes its place
/// (and its short name).
pub fn members<'a>(list: &[&'a Meta], room: &Meta, projects: &Projects) -> Vec<Member<'a>> {
    let Some(r) = &room.room else {
        return Vec::new();
    };
    // Borrowed: the few live rooms, found once per call (not once per conversation).
    let rooms: Vec<&'a Meta> = list.iter().copied().filter(|r| live_room(r)).collect();
    let forked = |m: &Meta| {
        list.iter()
            .any(|b| b.trashed.is_none() && b.parent.as_ref().is_some_and(|p| p.id == m.id))
    };
    // Borrowed: the list's own metas, sorted once per call.
    let mut found: Vec<&'a Meta> = list
        .iter()
        .copied()
        .filter(|m| room_among(&rooms, m, projects).is_some_and(|x| x.id == room.id))
        .filter(|m| !forked(m))
        .collect();
    found.sort_by_key(|m| (m.created, m.id.as_str()));
    // Allocated: the members, with their names, once per call.
    let mut out: Vec<Member<'a>> = Vec::with_capacity(found.len());
    for m in found {
        let base = handle_of(&m.title);
        let mut handle = base.clone();
        let mut n = 2;
        while out.iter().any(|o| o.handle == handle) {
            // Allocated: a name taken already gets a number.
            handle = format!("{base}-{n}");
            n += 1;
        }
        out.push(Member {
            meta: m,
            handle,
            on: !r.off.contains(&m.id),
        });
    }
    out
}

/// A short name from a title: its first words, in lower case, joined by "-"; "chat" for none.
pub fn handle_of(title: &str) -> String {
    // Allocated: the name, once per member named.
    let mut out = String::new();
    for word in title
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .take(3)
    {
        if !out.is_empty() {
            out.push('-');
        }
        out.extend(word.chars().flat_map(char::to_lowercase));
    }
    if out.is_empty() {
        out.push_str("chat");
    }
    out
}

/// The members `text` names with `@`: by their short name or their id, each once, in order.
pub fn mentioned<'a, 'm>(text: &str, members: &'a [Member<'m>]) -> Vec<&'a Member<'m>> {
    // Borrowed: the members named, a few, once per post.
    let mut out: Vec<&'a Member<'m>> = Vec::new();
    for (at, _) in text.match_indices('@') {
        // Not in code (a span or a block): an odd count of backticks before it opens one.
        if text[..at].matches('`').count() % 2 == 1 {
            continue;
        }
        // Not the middle of a word (an address).
        if text[..at]
            .chars()
            .next_back()
            .is_some_and(|c| c.is_alphanumeric())
        {
            continue;
        }
        let name: &str = {
            let rest = &text[at + 1..];
            let end = rest
                .find(|c: char| !(c.is_alphanumeric() || c == '-' || c == '_'))
                .unwrap_or(rest.len());
            rest[..end].trim_end_matches('-')
        };
        if name.is_empty() {
            continue;
        }
        let found = members
            .iter()
            .find(|m| m.handle.eq_ignore_ascii_case(name) || m.meta.id == name);
        if let Some(m) = found
            && !out.iter().any(|o| o.meta.id == m.meta.id)
        {
            out.push(m);
        }
    }
    out
}

impl Inner {
    /// Whether conversation `id` is a room: no turn ever starts in it.
    pub(crate) fn is_room(&self, id: &str) -> bool {
        self.convs.lock().get(id).is_some_and(|m| m.room.is_some())
    }

    /// The room of conversation `id`, made for its project when it has none yet (`make`).
    /// None: it is in none (no folder, taken out, a room itself).
    pub(crate) fn room_for(self: &Arc<Self>, id: &str, make: bool) -> Option<String> {
        let projects = self.projects.get();
        let mut convs = self.convs.lock();
        let m = convs.get(id)?;
        if m.room.is_some() || m.trashed.is_some() {
            return None;
        }
        {
            // Borrowed: the list's own metas, read under its lock.
            let list: Vec<&Meta> = convs.iter().collect();
            if let Some(r) = room_of(&list, m, &projects) {
                // Owned: the id outlives the list's lock.
                return Some(r.id.clone());
            }
        }
        if !make {
            return None;
        }
        // Its project's room, made now: named by its project; none when that room left it out.
        // Owned: the room keeps its project.
        let project = project_of(m, &projects)?.to_path_buf();
        let has = convs.iter().any(|r| {
            live_room(r)
                && r.room
                    .as_ref()
                    .is_some_and(|x| x.projects.contains(&project))
        });
        if has {
            return None;
        }
        // Allocated: the room's name, once when it is made.
        let name = format!("{} {}", said::room_name(), projects.name(&project));
        let made = convs.create(None, None, name, Vec::new());
        convs.update(&made.id, |r| {
            r.room = Some(Room {
                projects: vec![project],
                ..Room::default()
            });
            r.smart.on = Some(false);
        });
        drop(convs);
        self.emit_conversations();
        Some(made.id)
    }

    /// Logs `text` of kind `kind` in room `room`'s thread, then says it to the interfaces.
    /// Whether it was logged.
    pub(crate) async fn room_log(self: &Arc<Self>, room: &str, kind: Kind, text: String) -> bool {
        let Some(chat) = self.chat(room).await else {
            return false;
        };
        match chat.logged(|mem| mem.push(vec![NewMsg::new(kind, text)])) {
            Ok(roots) => {
                self.convs.lock().update(room, |m| m.updated = now_ms());
                self.emit(EngineEvent::Logged {
                    // Owned: the event outlives this borrow.
                    id: room.to_string(),
                    roots,
                });
                self.emit_conversations();
                true
            }
            Err(e) => {
                tracing::warn!("room {room}: a post was not logged: {e}");
                false
            }
        }
    }

    /// The user's messages logged in room `room` (`texts`): no turn, but each member they name
    /// gets them, from the room.
    pub(crate) fn room_user_posted(self: &Arc<Self>, room: &str, texts: Vec<String>) {
        let projects = self.projects.get();
        // Owned: the room's title, and each member named with the texts that name it, out of
        // the list's lock.
        let (title, to): (String, Vec<(String, Vec<&str>)>) = {
            let convs = self.convs.lock();
            let Some(r) = convs.get(room) else {
                return;
            };
            // Borrowed: the list's own metas, read under its lock.
            let list: Vec<&Meta> = convs.iter().collect();
            let members = members(&list, r, &projects);
            // Allocated: a few members, each with a few texts, once per message.
            let mut to: Vec<(String, Vec<&str>)> = Vec::new();
            for text in &texts {
                for m in mentioned(text, &members).into_iter().filter(|m| m.on) {
                    match to.iter_mut().find(|(id, _)| *id == m.meta.id) {
                        Some((_, words)) => words.push(text),
                        None => to.push((m.meta.id.clone(), vec![text.as_str()])),
                    }
                }
            }
            (r.title.clone(), to)
        };
        for (member, words) in to {
            // The words that named it, together.
            self.post_mail(
                &member,
                prompt::user_wrote(&title, room, &words.join("\n\n")),
            );
        }
    }
}

/// The user's words logged in room `chat` and waiting for a turn: none starts in a room, they
/// go to the members they name.
pub(crate) fn kicked(inner: &Arc<Inner>, chat: &Arc<crate::chat::Chat>) {
    let ranges = {
        let mut st = chat.st.lock();
        // What a turn would give back on a Stop: none runs here, so nothing is kept for it.
        st.outs.clear();
        std::mem::take(&mut st.wait)
    };
    if ranges.is_empty() {
        return;
    }
    // Allocated: the words, read once from the journal.
    let texts: Vec<String> = ranges
        .iter()
        .filter(|&&(a, _)| chat.mem.message(a).is_some_and(|r| r.kind == Kind::User))
        .map(|&(a, b)| chat.mem.say(a, b).0)
        .collect();
    inner.room_user_posted(&chat.id, texts);
}

/// What the user changes of a room. Cloned: a gesture's menu item may run more than once.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Change {
    /// Conversation `id` put in the room (out of any other).
    Add { id: String },
    /// Conversation `id` taken out of the room.
    Remove { id: String },
    /// Conversation `id` connected or disconnected.
    Connect { id: String, on: bool },
}

impl Engine {
    /// The room of conversation `id`, to show it: its own when it is a room, else the one it is
    /// in, made for its project when it has none yet. None: it is in none.
    pub fn room_open(&self, id: &str) -> Option<String> {
        if self.inner.is_room(id) {
            // Owned: the caller shows it.
            return Some(id.to_string());
        }
        self.inner.room_for(id, true)
    }

    /// A new room the user makes, named `name`, with conversations `with` in it (out of their
    /// rooms). Its id.
    pub fn room_new(&self, name: String, with: Vec<String>) -> String {
        let made = {
            let mut convs = self.inner.convs.lock();
            let made = convs.create(None, None, name, Vec::new());
            for id in &with {
                take_out_everywhere(&mut convs, id);
            }
            convs.update(&made.id, |r| {
                r.room = Some(Room {
                    with,
                    ..Room::default()
                });
                r.smart.on = Some(false);
            });
            made.id
        };
        self.inner.emit_conversations();
        made
    }

    /// A change the user makes to room `room`.
    pub fn room_change(&self, room: &str, change: Change) {
        let projects = self.inner.projects.get();
        {
            let mut convs = self.inner.convs.lock();
            match &change {
                Change::Add { id } => {
                    take_out_everywhere(&mut convs, id);
                    convs.update(room, |r| {
                        if let Some(x) = r.room.as_mut() {
                            x.without.retain(|w| w != id);
                            if !x.with.contains(id) {
                                // Owned: the room keeps who is in it.
                                x.with.push(id.clone());
                            }
                        }
                    });
                }
                Change::Remove { id } => {
                    // By its project: kept out from now on; put in by the user: out.
                    let of_project = convs.get(id).and_then(|m| project_of(m, &projects));
                    // Owned: compared under the room's update.
                    let of_project = of_project.map(Path::to_path_buf);
                    convs.update(room, |r| {
                        if let Some(x) = r.room.as_mut() {
                            x.with.retain(|w| w != id);
                            x.off.retain(|w| w != id);
                            let by_project = of_project.is_some_and(|p| x.projects.contains(&p));
                            if by_project && !x.without.contains(id) {
                                // Owned: the room keeps who it leaves out.
                                x.without.push(id.clone());
                            }
                        }
                    });
                }
                Change::Connect { id, on } => {
                    convs.update(room, |r| {
                        if let Some(x) = r.room.as_mut() {
                            x.off.retain(|w| w != id);
                            if !on {
                                // Owned: the room keeps who is disconnected.
                                x.off.push(id.clone());
                            }
                        }
                    });
                }
            }
        }
        self.inner.emit_conversations();
    }

    /// Room `from` merged into room `into`: its members and projects join `into`, and `from`
    /// goes to the trash (its thread stays readable there; Undo puts both back). What `into`
    /// held before, for the undo (None: no such rooms).
    pub fn room_merge(&self, from: &str, into: &str) -> Option<Room> {
        if from == into {
            return None;
        }
        let before = {
            let mut convs = self.inner.convs.lock();
            // Copied: what the merge joins, out of the list's borrow.
            let src = convs.get(from)?.room.clone()?;
            let before = convs.get(into)?.room.clone()?;
            convs.update(into, |r| {
                if let Some(x) = r.room.as_mut() {
                    for p in src.projects {
                        if !x.projects.contains(&p) {
                            x.projects.push(p);
                        }
                    }
                    for w in src.with {
                        if !x.with.contains(&w) {
                            x.with.push(w);
                        }
                    }
                    for w in src.without {
                        if !x.without.contains(&w) {
                            x.without.push(w);
                        }
                    }
                    for w in src.off {
                        if !x.off.contains(&w) {
                            x.off.push(w);
                        }
                    }
                }
            });
            before
        };
        self.trash(from);
        self.inner.emit_conversations();
        Some(before)
    }

    /// Room `room` as it was (the undo of a merge): what it held put back.
    pub fn room_put(&self, room: &str, held: Room) {
        self.inner.convs.lock().update(room, |r| {
            if r.room.is_some() {
                r.room = Some(held);
            }
        });
        self.inner.emit_conversations();
    }
}

/// Conversation `id` out of every room the user put it in (it goes into another).
fn take_out_everywhere(convs: &mut crate::conversations::Conversations, id: &str) {
    // Owned: the rooms that hold it, changed one by one.
    let holding: Vec<String> = convs
        .iter()
        .filter(|r| {
            r.room
                .as_ref()
                .is_some_and(|x| x.with.iter().any(|w| w == id))
        })
        .map(|r| r.id.clone())
        .collect();
    for r in holding {
        convs.update(&r, |r| {
            if let Some(x) = r.room.as_mut() {
                x.with.retain(|w| w != id);
                x.off.retain(|w| w != id);
            }
        });
    }
}
