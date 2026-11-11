//! The tools a conversation's agent uses in its room (`prompt::specs`): the same handlers for the
//! local MCP server (a CLI's agent) and for our loop (an API's turns). A misuse answers how to
//! call the tool, never an error the model can't act on.

use std::fmt::Write as _;
use std::sync::Arc;

use alpaa_core::Kind;
use serde_json::Value;

use super::prompt::{self, MEMBERS, POST, READ};
use super::{Member, members};
use crate::Inner;
use crate::conversations::Meta;

/// How much of the room `room_read` gives at once, at most: the latest posts that fit.
const MOST: usize = 30_000;

/// A room, its members, and the caller among them, as one call reads them.
struct Seen {
    room: String,
    title: String,
    /// Each member: its id, short name, title, and whether it is connected.
    members: Vec<(String, String, String, bool)>,
    /// The caller's short name; None: disconnected (it is a member all the same).
    me: Option<String>,
    /// Where the caller last read.
    read: u64,
}

impl Inner {
    /// Tool `name`, called by conversation `caller`'s agent with `input`: what it answers.
    pub(crate) async fn room_tool(
        self: &Arc<Self>,
        caller: &str,
        name: &str,
        input: &Value,
    ) -> String {
        let make = name == POST;
        let Some(seen) = self.room_seen(caller, make) else {
            // Its project's room, not made before its first post: nothing said there yet.
            let in_project = self
                .convs
                .lock()
                .get(caller)
                .is_some_and(|m| m.room.is_none() && !m.folders.is_empty());
            return match in_project && !make {
                true => prompt::NO_POST_YET.into(),
                false => prompt::NO_ROOM.into(),
            };
        };
        if seen.me.is_none() {
            return prompt::OFF.into();
        }
        match name {
            POST => self.room_post(caller, seen, input).await,
            READ => self.room_read(caller, seen).await,
            MEMBERS => self.members_words(caller, &seen),
            _ => prompt::NO_ROOM.into(),
        }
    }

    /// Conversation `caller`'s room as the tools read it (`make`: its project's made when it
    /// has none yet). None: in no room.
    fn room_seen(self: &Arc<Self>, caller: &str, make: bool) -> Option<Seen> {
        let room = self.room_for(caller, make)?;
        let projects = self.projects.get();
        let convs = self.convs.lock();
        let r = convs.get(&room)?;
        // Borrowed: the list's own metas, read under its lock.
        let list: Vec<&Meta> = convs.iter().collect();
        let found = members(&list, r, &projects);
        let me = found.iter().find(|m| m.meta.id == caller);
        // Owned: what the call reads, out of the list's lock.
        Some(Seen {
            me: me.filter(|m| m.on).map(|m| m.handle.clone()),
            read: r
                .room
                .as_ref()
                .and_then(|x| x.read.get(caller).copied())
                .unwrap_or(0),
            members: found
                .iter()
                .map(|m: &Member<'_>| {
                    (
                        m.meta.id.clone(),
                        m.handle.clone(),
                        m.meta.title.clone(),
                        m.on,
                    )
                })
                .collect(),
            title: r.title.clone(),
            room,
        })
    }

    async fn room_post(self: &Arc<Self>, caller: &str, seen: Seen, input: &Value) -> String {
        let Some(text) = input
            .get("text")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|t| !t.is_empty())
        else {
            return prompt::NEEDS_TEXT.into();
        };
        let title = seen
            .members
            .iter()
            .find(|m| m.0 == caller)
            .map_or("", |m| m.2.as_str());
        if !self
            .room_log(&seen.room, Kind::Work, prompt::says(title, caller, text))
            .await
        {
            return prompt::NOT_LOGGED.into();
        }
        // Its read mark stays: what others posted since its last read is still to read
        // (`room_read` leaves its own posts out).
        // The members it names, by their short name or their id, each once.
        let projects = self.projects.get();
        // Owned: the members named, out of the list's lock.
        let named: Vec<(String, String, bool)> = {
            let convs = self.convs.lock();
            let Some(r) = convs.get(&seen.room) else {
                return prompt::NOT_LOGGED.into();
            };
            // Borrowed: the list's own metas, read under its lock.
            let list: Vec<&Meta> = convs.iter().collect();
            let found = members(&list, r, &projects);
            super::mentioned(text, &found)
                .into_iter()
                .filter(|m| m.meta.id != caller)
                .map(|m| (m.meta.id.clone(), m.handle.clone(), m.on))
                .collect()
        };
        // Borrowed: the names reached and the names not, a few, once per post.
        let mut to = Vec::new();
        let mut off = Vec::new();
        for (id, handle, on) in &named {
            if *on && self.post_mail(id, prompt::mentions(title, caller, text)) {
                to.push(handle.as_str());
            } else if !on {
                off.push(handle.as_str());
            }
        }
        prompt::posted(&seen.title, &to, &off)
    }

    async fn room_read(self: &Arc<Self>, caller: &str, seen: Seen) -> String {
        let Some(chat) = self.chat(&seen.room).await else {
            return prompt::nothing_new(&seen.title);
        };
        let mem = &chat.mem;
        let count = mem.count();
        // The posts since its last read, the latest that fit, each "@name: words"; the older
        // ones left out are said (its mark passes them: they stay in the room's thread).
        // Allocated: the lines, once per call, the latest first then put back in order.
        let mut lines: Vec<String> = Vec::new();
        let mut size = 0;
        let mut left = 0;
        let mut end = count;
        while end > seen.read {
            let mut start = end - 1;
            while start > seen.read && mem.message(start - 1).is_some_and(|p| p.more) {
                start -= 1;
            }
            let Some(r) = mem.message(start) else {
                break;
            };
            let words = mem.say(start, end).0;
            let line = match r.kind {
                Kind::User => format!("user: {}", words.trim()),
                _ => match crate::subchats::said::read(r.kind, &words) {
                    Some(said) if said.id == caller => String::new(),
                    Some(said) => {
                        let who = seen
                            .members
                            .iter()
                            .find(|m| m.0 == said.id)
                            .map_or(said.title, |m| m.1.as_str());
                        format!("@{who}: {}", said.body.trim())
                    }
                    None => String::new(),
                },
            };
            if !line.is_empty() {
                size += line.len();
                if size > MOST && !lines.is_empty() {
                    left += 1;
                } else if left == 0 {
                    lines.push(line);
                } else {
                    left += 1;
                }
            }
            end = start;
        }
        // Up to what it was given, never past a post that came meanwhile.
        self.room_mark_read(&seen.room, caller, count);
        if lines.is_empty() {
            return prompt::nothing_new(&seen.title);
        }
        lines.reverse();
        let read = lines.join("\n\n");
        match left {
            0 => read,
            n => format!("{}\n\n{read}", prompt::older_left(n)),
        }
    }

    /// Conversation `caller` read room `room` up to message `count`.
    fn room_mark_read(&self, room: &str, caller: &str, count: u64) {
        self.convs.lock().update(room, |r| {
            if let Some(x) = r.room.as_mut() {
                // Owned: the room keeps where each member read.
                x.read.insert(caller.to_string(), count);
            }
        });
    }
}

impl Inner {
    /// The members of a room, as `room_members` says them.
    fn members_words(&self, caller: &str, seen: &Seen) -> String {
        // Allocated: the answer, once per call.
        let mut out = format!("Room \"{}\":\n", seen.title);
        for (id, handle, title, on) in &seen.members {
            let _ = write!(
                out,
                "@{handle} (\"{}\", chat {id})",
                crate::subchats::prompt::name(title)
            );
            if id == caller {
                out.push_str(", you");
            } else if self.at_work(id) {
                out.push_str(", working");
            }
            if !on {
                out.push_str(", disconnected");
            }
            out.push('\n');
        }
        out.trim_end().to_string()
    }
}
