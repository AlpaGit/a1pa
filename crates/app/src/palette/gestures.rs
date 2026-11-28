//! The window's gestures in the palette (AGENTS.md §3.8: every action from the palette too): Redo
//! while something taken back can be done again, the pane closed last while one would open
//! again, the find bar's steps while it is open, the conversation's start, full screen, and the
//! text size a step either way or back to its default, each listed only when it leads somewhere.

use alpaa_ui::IconName;
use gpui::SharedString;

use super::entries::{Does, Entry, entry};
use crate::actions::{
    FIND_AGAIN_KEYS, FIND_BACK_KEYS, FULL_SCREEN_KEYS, FindNewer, FindOlder, REDO_KEYS,
    REOPEN_PANE_KEYS, RedoLast, ReopenPane, ScrollToStart, ShowBranches, TEXT_LARGER_KEYS,
    TEXT_RESET_KEYS, TextLarger, TextReset, TextSmaller, ToggleFullScreen,
};
use crate::strings as s;

/// What the window offers now that the palette lists only then.
#[derive(Default)]
pub struct Offers {
    /// An undo (the notice's).
    pub undo: bool,
    /// What Redo would do again, by its notice's line.
    pub redo: Option<SharedString>,
    /// A pane closed would open again.
    pub reopen: bool,
    /// The window is over the whole screen.
    pub full_screen: bool,
    /// The find bar is open over the thread.
    pub finding: bool,
    /// The conversation shown has messages to go to the start of.
    pub thread: bool,
    /// The conversation has more than one live branch.
    pub branches: bool,
}

fn run(
    icon: IconName,
    label: String,
    keys: Option<&'static str>,
    action: impl gpui::Action,
) -> Entry {
    // Boxed: the palette's entries keep actions of every type side by side (as all its other
    // entries do), one each, once per opening.
    entry(icon, label, keys, Does::Run(Box::new(action)))
}

/// Each entry owns its words (`entry`): allocated once per opening of the palette.
pub(super) fn gestures(entries: &mut Vec<Entry>, offers: &Offers) {
    if offers.branches {
        // Owned by the palette's searchable entry past this call.
        let label = s::show_branches().to_string();
        entries.push(run(IconName::MessageSquare, label, None, ShowBranches));
    }
    if let Some(line) = &offers.redo {
        let label = s::redo_line().replace("{line}", line);
        entries.push(run(IconName::Redo, label, Some(REDO_KEYS), RedoLast));
    }
    if offers.reopen {
        let label = s::does_reopen_pane().to_string();
        entries.push(run(
            IconName::Columns,
            label,
            Some(REOPEN_PANE_KEYS),
            ReopenPane,
        ));
    }
    if offers.finding {
        let older = s::does_find_older().to_string();
        entries.push(run(
            IconName::ChevronUp,
            older,
            Some(FIND_AGAIN_KEYS),
            FindOlder,
        ));
        let newer = s::does_find_newer().to_string();
        entries.push(run(
            IconName::ChevronDown,
            newer,
            Some(FIND_BACK_KEYS),
            FindNewer,
        ));
    }
    if offers.thread {
        let label = s::thread_start().to_string();
        entries.push(run(IconName::ArrowUp, label, None, ScrollToStart));
    }
    let full = match offers.full_screen {
        true => s::full_screen_leave(),
        false => s::does_full_screen(),
    };
    entries.push(run(
        IconName::Maximize,
        full.to_string(),
        Some(FULL_SCREEN_KEYS),
        ToggleFullScreen,
    ));
    let scale = alpaa_ui::theme::text_scale();
    if alpaa_ui::theme::step_text_scale(scale, true) != scale {
        let label = s::does_text_larger().to_string();
        entries.push(run(
            IconName::Plus,
            label,
            Some(TEXT_LARGER_KEYS),
            TextLarger,
        ));
    }
    if alpaa_ui::theme::step_text_scale(scale, false) != scale {
        let label = s::does_text_smaller().to_string();
        entries.push(run(IconName::Minus, label, None, TextSmaller));
    }
    if scale != alpaa_engine::config::DEFAULT_TEXT_SCALE {
        let label = s::does_text_reset().to_string();
        entries.push(run(
            IconName::RefreshCw,
            label,
            Some(TEXT_RESET_KEYS),
            TextReset,
        ));
    }
}
