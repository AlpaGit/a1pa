//! The badge on a1pa's button in the taskbar (`crate::badge`) follows the list: what waits for the
//! user among the conversations of the list (never the sub-agents attached to a track; what waits
//! in one rises to its parent, as on its row).

use std::time::Duration;

use gpui::{Context, Window};

use super::Workspace;
use crate::badge::Tally;

/// How long the badge waits before it reads the list: a burst of changes is read once, and a
/// turn that ends as the queue's next one starts leaves the button as it was.
const SETTLE: Duration = Duration::from_millis(300);

impl Workspace {
    /// Something the badge says may have changed: it reads the list again, a moment later.
    pub(super) fn follow_badge(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.badge_planned {
            return;
        }
        self.badge_planned = true;
        // Detached: it ends with the window, and the flag stops a second one meanwhile.
        cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(SETTLE).await;
            this.update_in(cx, |this, window, cx| {
                this.badge_planned = false;
                let tally = this.tally(cx);
                if tally != this.badge {
                    this.badge = tally;
                    crate::badge::show(window, tally);
                }
            })
            .ok();
        })
        .detach();
    }

    /// What the badge says now: the conversations of the list that call the user
    /// (`attention`), each a row with the list's warning disc.
    fn tally(&self, cx: &Context<Self>) -> Tally {
        let model = self.model.read(cx);
        let tracks = alpaa_engine::subchats::track::Tracks::new(&model.list);
        let risen = super::attention::risen_with_tracks(model, &tracks);
        // Borrowed top-level families: the badge counts every family (including folded ones)
        // without cloning `Meta` records.
        let (families, _) =
            crate::family::split_with_tracks(&model.list, &tracks, |id| model.meta(id));
        Tally::of(
            families
                .iter()
                .map(|f| super::attention::of_family_ref(model, f, |m| risen.contains(m)) > 0),
        )
    }
}
