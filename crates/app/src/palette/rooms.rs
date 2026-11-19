//! The palette's entries for rooms (`alpaa_engine::rooms::gesture`, the same as the terminal's):
//! in a conversation, its room opened, a new room with it, put in another room, disconnected or
//! connected again, taken out of its own; in a room, merged into another.

use alpaa_engine::conversations::Meta;
use alpaa_engine::rooms::gesture::Gesture;
use alpaa_ui::IconName;

use super::entries::{Does, Entry, entry};
use crate::model::Model;

/// Adds them to `entries`, for the conversation shown.
pub(super) fn add(entries: &mut Vec<Entry>, model: &Model) {
    let Some(m) = model.current.as_deref().and_then(|id| model.meta(id)) else {
        return;
    };
    // Borrowed: the list's metas, read once per opening of the palette.
    let list: Vec<&Meta> = model.list.iter().collect();
    for (g, words) in alpaa_engine::rooms::gesture::offered(&list, &model.projects, m) {
        // One entry per other room (put in it, merged into it): found by their words, or the
        // palette opened empty would grow with the rooms.
        let found_only = matches!(g, Gesture::Add { .. } | Gesture::Merge { .. });
        entries.push(Entry {
            found_only,
            ..entry(IconName::Users, words, None, Does::Room(g))
        });
    }
}
