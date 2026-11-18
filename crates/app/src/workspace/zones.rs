//! F6 and Shift+F6 go from zone to zone: the conversation list, the page shown (each pane's
//! thread and composer, or the settings and their index, the memory, the trash), the git panel
//! (the ones shown), each zone getting back the focus it had when it was left (AGENTS.md §3:
//! keyboard first). Reaching a pane makes it the active one.

use std::collections::HashMap;

use gpui::{Context, FocusHandle, Window};

use super::Workspace;

/// The zones of the window, in F6 order: the panes' (each its thread, then its composer) in the
/// panes' order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Zone {
    List,
    /// The index of the settings' sections, while they are shown.
    Index,
    /// A page other than the conversation (settings, memory, trash).
    Page,
    /// The thread and the composer of the pane of this key: its focus kept while the panes
    /// before it close.
    Thread(u64),
    Composer(u64),
    Git,
}

/// The zone after `from` (before it, `back`) among those `shown`, in their order; the first shown
/// when `from` is none of them.
pub(super) fn next_zone(from: Option<Zone>, back: bool, shown: &[Zone]) -> Option<Zone> {
    if shown.is_empty() {
        return None;
    }
    let Some(at) = from.and_then(|z| shown.iter().position(|o| *o == z)) else {
        return shown.first().copied();
    };
    let n = shown.len();
    Some(shown[if back { (at + n - 1) % n } else { (at + 1) % n }])
}

/// The zones' own focus handles (what holds each zone; a thread's is its pane's), and the focus
/// each had when left.
pub(super) struct Zones {
    pub list: FocusHandle,
    pub git: FocusHandle,
    last: HashMap<Zone, FocusHandle>,
}

impl Zones {
    pub(super) fn new(cx: &mut Context<Workspace>) -> Zones {
        Zones {
            list: cx.focus_handle(),
            git: cx.focus_handle(),
            last: HashMap::new(),
        }
    }
}

impl Workspace {
    /// The zones on screen now, in F6 order.
    fn zones_shown(&self, window: &Window, cx: &gpui::App) -> Vec<Zone> {
        // Allocated: a handful of zones, at each F6.
        let mut shown = Vec::with_capacity(4 + 2 * self.panes.len());
        // The settings take the list's place.
        if self.sidebar_shown(window) && self.page != super::Page::Settings {
            shown.push(Zone::List);
        }
        if self.page == super::Page::Thread {
            // As tabs, only the active pane shows.
            for p in &self.panes {
                if !self.tabs || p.key == self.composer_key {
                    shown.extend([Zone::Thread(p.key), Zone::Composer(p.key)]);
                }
            }
        } else {
            if self.page == super::Page::Settings && self.settings.read(cx).index_drawn(window) {
                shown.push(Zone::Index);
            }
            shown.push(Zone::Page);
        }
        // The git panel's place: the work lists' panel takes it while it is open.
        if self.git.read(cx).is_open()
            || self.worklist.read(cx).is_open()
            || self.browser.read(cx).open
            || self.bench.read(cx).open
            || self.progress.read(cx).open
        {
            shown.push(Zone::Git);
        }
        shown
    }

    /// The handle that holds a zone (none for a pane gone).
    fn zone_root(&self, zone: Zone, cx: &gpui::App) -> Option<FocusHandle> {
        Some(match zone {
            Zone::List => self.zones.list.clone(),
            Zone::Index => self.settings.read(cx).index_focus(),
            Zone::Page => self.page_focus.clone(),
            Zone::Thread(key) => self.panes.iter().find(|p| p.key == key)?.zone.clone(),
            Zone::Composer(key) => {
                let p = self.panes.iter().find(|p| p.key == key)?;
                gpui::Focusable::focus_handle(p.composer.read(cx), cx)
            }
            Zone::Git if self.progress.read(cx).open => self.progress.read(cx).focus_handle(),
            Zone::Git => self.zones.git.clone(),
        })
    }

    /// The zone the focus is in, among `shown`.
    fn zone_of_focus(&self, shown: &[Zone], window: &Window, cx: &gpui::App) -> Option<Zone> {
        shown.iter().copied().find(|z| {
            self.zone_root(*z, cx)
                .is_some_and(|r| r.contains_focused(window, cx))
        })
    }

    /// F6 (or Shift+F6, `back`): the next zone takes the focus it had; a pane's makes the pane
    /// the active one.
    pub(super) fn next_zone(&mut self, back: bool, window: &mut Window, cx: &mut Context<Self>) {
        let shown = self.zones_shown(window, cx);
        let from = self.zone_of_focus(&shown, window, cx);
        if let (Some(zone), Some(focused)) = (from, window.focused(cx)) {
            self.zones.last.insert(zone, focused);
        }
        let Some(to) = next_zone(from, back, &shown) else {
            return;
        };
        let Some(root) = self.zone_root(to, cx) else {
            return;
        };
        if let Zone::Thread(key) | Zone::Composer(key) = to {
            self.model.update(cx, |m, cx| m.activate_key(key, cx));
            self.follow_panes(window, cx);
        }
        match self.zones.last.get(&to) {
            // Back where it was, if that is still in the zone.
            Some(last) if root.contains(last, window) => window.focus(last),
            _ => match to {
                Zone::List => {
                    window.focus(&self.side_focus);
                    self.side_focus_in(cx);
                }
                Zone::Composer(_) => self.composer.read(cx).focus(window, cx),
                Zone::Index | Zone::Page | Zone::Thread(_) | Zone::Git => window.focus(&root),
            },
        }
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// F6 goes round the zones shown, Shift+F6 the other way; a zone not shown is skipped.
    #[test]
    fn f6_goes_round_the_zones_shown() {
        let all = [Zone::List, Zone::Thread(0), Zone::Composer(0), Zone::Git];
        assert_eq!(
            next_zone(Some(Zone::List), false, &all),
            Some(Zone::Thread(0))
        );
        assert_eq!(next_zone(Some(Zone::Git), false, &all), Some(Zone::List));
        assert_eq!(next_zone(Some(Zone::List), true, &all), Some(Zone::Git));
        let no_list = [Zone::Thread(0), Zone::Composer(0)];
        assert_eq!(
            next_zone(Some(Zone::Composer(0)), false, &no_list),
            Some(Zone::Thread(0))
        );
        assert_eq!(next_zone(None, false, &no_list), Some(Zone::Thread(0)));
        assert_eq!(
            next_zone(Some(Zone::Git), false, &no_list),
            Some(Zone::Thread(0))
        );
        assert_eq!(next_zone(None, false, &[]), None);
        // The settings shown: their index, then the page.
        let settings = [Zone::List, Zone::Index, Zone::Page];
        assert_eq!(
            next_zone(Some(Zone::List), false, &settings),
            Some(Zone::Index)
        );
        assert_eq!(
            next_zone(Some(Zone::Index), false, &settings),
            Some(Zone::Page)
        );
        assert_eq!(
            next_zone(Some(Zone::Page), true, &settings),
            Some(Zone::Index)
        );
    }
}
