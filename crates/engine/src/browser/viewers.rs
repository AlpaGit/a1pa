//! Short renewable display leases cover dead windows and phone connections without retaining
//! a front end. Explicit hide is immediate; missing heartbeats release display and control.

use super::{Cdp, answer::Tab};
use serde_json::json;
use std::{sync::Arc, time::Duration};

pub(super) const LEASE: Duration = Duration::from_secs(15);

pub(super) fn watch(tab: &Arc<Tab>, cdp: Arc<Cdp>) -> tokio::task::JoinHandle<()> {
    // The task cannot own its tab, which owns the abort handle. It borrows a strong reference
    // for just one check; closed tabs release their frame and terminate this task.
    let tab = Arc::downgrade(tab);
    tokio::spawn(async move {
        let mut ticks = tokio::time::interval(Duration::from_secs(1));
        loop {
            ticks.tick().await;
            let Some(tab) = tab.upgrade() else { return };
            // Closed by its browser: an agent waiting for the user's control wakes now.
            if !cdp.is_alive() || tab.presentation.lock().closed {
                tab.controlled
                    .store(false, std::sync::atomic::Ordering::Release);
                tab.released.notify_waiters();
                tab.presentation.lock().picture = super::interface::Picture::default();
                return;
            }
            let _action = tab.elements.lock().await;
            let (expired, recording) = {
                let mut shown = tab.presentation.lock();
                let was = !shown.viewers.is_empty();
                let now = tokio::time::Instant::now();
                shown.viewers.retain(|_, deadline| *deadline > now);
                (
                    was && shown.viewers.is_empty(),
                    shown
                        .recording
                        .as_ref()
                        .is_some_and(super::recording::Capture::running),
                )
            };
            if expired {
                tab.controlled
                    .store(false, std::sync::atomic::Ordering::Release);
                tab.released.notify_waiters();
                if !recording {
                    let _ = cdp
                        .call(Some(&tab.page.session), "Page.stopScreencast", json!({}))
                        .await;
                }
            }
        }
    })
}
