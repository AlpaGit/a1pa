//! What the palettes offer on rooms, the same in the window and the terminal: for a conversation,
//! its room opened, a new room with it, put in another room, disconnected or connected again,
//! taken out of its own; for a room, merged into another.

use super::{room_of, said};
use crate::conversations::Meta;
use crate::projects::Projects;

/// A gesture on the rooms. Cloned with the palette entry or the menu item that holds it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Gesture {
    /// The room of the conversation shown, opened (made for its project when it has none).
    Open,
    /// A new room with the conversation shown in it, opened.
    New,
    /// Conversation `id` put in room `room` (out of any other).
    Add { room: String, id: String },
    /// Conversation `id` taken out of room `room`.
    Remove { room: String, id: String },
    /// Conversation `id` of room `room`, connected or disconnected.
    Connect { room: String, id: String, on: bool },
    /// Room `from` merged into room `into`.
    Merge { from: String, into: String },
}

/// The gestures offered for conversation `m`, each with its words in the interface's language.
pub fn offered(list: &[&Meta], projects: &Projects, m: &Meta) -> Vec<(Gesture, String)> {
    let rooms = || {
        list.iter()
            .copied()
            .filter(|r| r.room.is_some() && r.trashed.is_none() && r.id != m.id)
    };
    let name = |r: &Meta| crate::words::plain(r.title.trim());
    // Allocated: the gestures, a few, once per opening of a palette.
    let mut out = Vec::new();
    if m.room.is_some() {
        for other in rooms() {
            let words = said::room_merge_entry().replace("{room}", &name(other));
            // Owned: the gesture keeps the rooms it merges.
            let g = Gesture::Merge {
                from: m.id.clone(),
                into: other.id.clone(),
            };
            out.push((g, words));
        }
        return out;
    }
    let mine = room_of(list, m, projects);
    if mine.is_some() || !m.folders.is_empty() {
        out.push((Gesture::Open, said::room_open_entry().into()));
    }
    out.push((Gesture::New, said::room_new_entry().into()));
    for other in rooms().filter(|r| mine.is_none_or(|x| x.id != r.id)) {
        let words = said::room_add_entry().replace("{room}", &name(other));
        // Owned: the gesture keeps the room and the conversation.
        let g = Gesture::Add {
            room: other.id.clone(),
            id: m.id.clone(),
        };
        out.push((g, words));
    }
    if let Some(r) = mine {
        let on = r.room.as_ref().is_none_or(|x| !x.off.contains(&m.id));
        let words = match on {
            true => said::room_off_entry(),
            false => said::room_on_entry(),
        };
        // Owned: each gesture keeps the room and the conversation it acts on.
        let g = Gesture::Connect {
            room: r.id.clone(),
            id: m.id.clone(),
            on: !on,
        };
        out.push((g, words.into()));
        let g = Gesture::Remove {
            room: r.id.clone(),
            id: m.id.clone(),
        };
        out.push((g, said::room_leave_entry().into()));
    }
    out
}

/// The words a done gesture says (offered back by the interfaces' undo), titles made plain;
/// None: nothing to say (opening, making).
pub fn done_words(list: &[&Meta], g: &Gesture) -> Option<String> {
    let title = |id: &str| {
        let t = list
            .iter()
            .find(|m| m.id == id)
            .map_or("", |m| m.title.trim());
        crate::words::plain(match t {
            "" => crate::subchats::said::subchat_untitled(),
            t => t,
        })
    };
    Some(match g {
        Gesture::Open | Gesture::New => return None,
        Gesture::Add { room, id } => said::room_added()
            .replace("{title}", &title(id))
            .replace("{room}", &title(room)),
        Gesture::Remove { id, .. } => said::room_removed().replace("{title}", &title(id)),
        Gesture::Connect { id, on: true, .. } => {
            said::room_connected().replace("{title}", &title(id))
        }
        Gesture::Connect { id, on: false, .. } => {
            said::room_disconnected().replace("{title}", &title(id))
        }
        Gesture::Merge { into, .. } => said::room_merged().replace("{room}", &title(into)),
    })
}

/// The name of a room the user makes with conversation `id`: "Salon" and its title.
pub fn new_name(list: &[&Meta], id: &str) -> String {
    let title = list
        .iter()
        .find(|m| m.id == id)
        .map_or("", |m| m.title.trim());
    // Allocated: the name, once per room made.
    match title {
        "" => said::room_name().to_string(),
        t => format!("{} {}", said::room_name(), crate::words::plain(t)),
    }
}

/// Every room of `list` as it is now, to put back what a gesture changes (a few small records).
pub fn snapshot(list: &[&Meta]) -> Vec<(String, super::Room)> {
    // Copied: an undo keeps them.
    list.iter()
        .filter(|m| m.trashed.is_none())
        .filter_map(|m| Some((m.id.clone(), m.room.clone()?)))
        .collect()
}
