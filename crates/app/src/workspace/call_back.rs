//! The system's notifications (`alpaa_engine::notify`, `crate::notify`): only what waits on the
//! user (a question or an approval, a failure only the user repairs, a reply cut at its length
//! limit, a goal blocked on the user's answer, a turn out of usage), while the window is not in
//! front and the
//! settings let it (`Config::notifications`), for the conversations this window sent to in this
//! run (`Model::sent_here`: a turn driven from the terminal or the phone is theirs, nor does a
//! turn the engine resumes at start call anyone back). A click on one brings the window forward
//! on its conversation; the window back in front withdraws it.

use std::collections::HashMap;
use std::time::Duration;

use alpaa_engine::notify::{self, Moment, Now};
use gpui::{Context, Global, Window};

use super::Workspace;
use crate::strings as s;

/// How long a moment waits before it is told: what follows it at once (the queue's next turn,
/// an answer given in another interface, a second question) is read first, and a burst of
/// questions is told once.
const SETTLE: Duration = Duration::from_millis(300);

/// The conversations whose moments wait out `SETTLE`, with each moment that came meanwhile:
/// one call back each at a time, the first worth one told.
#[derive(Default)]
struct Waiting(HashMap<String, Vec<Moment>>);

impl Global for Waiting {}

impl Workspace {
    /// Something happened in conversation `id` that may call the user back.
    pub(super) fn call_back(
        &mut self,
        id: &str,
        moment: Moment,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let model = self.model.read(cx);
        // A conversation started by one the user drives here calls back too when it asks the
        // user or runs out of usage (its parent is told nothing of either); its turn's end goes
        // to its parent, which tells it in its own.
        let here = model.sent_here.contains(id)
            || (matches!(moment, Moment::Asks | Moment::OutOfUsage)
                && started_from_here(model, id));
        if self.window_active || !here || !model.engine.notifications() {
            return;
        }
        // Owned: the task tells it after the pause, and the map keeps it meanwhile.
        let waiting = cx.default_global::<Waiting>();
        if let Some(moments) = waiting.0.get_mut(id) {
            // A question first, then the turn's end: a few moments at most.
            if !moments.contains(&moment) {
                moments.push(moment);
            }
            return;
        }
        waiting.0.insert(id.to_string(), vec![moment]);
        let id = id.to_string();
        cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(SETTLE).await;
            this.update_in(cx, |this, window, cx| {
                let moments = cx
                    .default_global::<Waiting>()
                    .0
                    .remove(&id)
                    // Not there: nothing waited, nothing to tell.
                    .unwrap_or_default();
                // Back in front meanwhile: the window says it.
                if this.window_active {
                    return;
                }
                let model = this.model.read(cx);
                let Some(t) = model.threads.get(&id) else {
                    return;
                };
                let now = Now {
                    running: t.running(),
                    out_of_usage: notify::turn_calls_user(t.turn.as_ref()),
                    failure: t.failure.as_ref().map(|f| f.kind),
                    // An approval, or a question waiting for the user's answer, its agent
                    // waiting on it or not (`questions`).
                    asking: t.asks.all().iter().any(|a| a.answer.is_none())
                        || model
                            .meta(&id)
                            .is_some_and(alpaa_engine::questions::asks_user),
                    goal_on: model
                        .meta(&id)
                        .and_then(|m| m.goal.as_ref())
                        .is_some_and(|g| g.state == alpaa_engine::goal::GoalState::On),
                };
                let Some(said) = moments.into_iter().find_map(|m| notify::told(m, now)) else {
                    return;
                };
                let title = model
                    .meta(&id)
                    .map(|m| m.title.trim())
                    .filter(|t| !t.is_empty())
                    .unwrap_or(s::untitled());
                crate::notify::show(window, title, said, &id);
            })
            .ok();
        })
        .detach();
    }

    /// Notifies the user when new pending requests arrive on a project.
    pub(super) fn requests_arrived(
        &mut self,
        notice: &alpaa_engine::requests::NewRequestNotice,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let body = if notice.count <= 1 {
            s::requests_arrived_one()
                .replace("{id}", &notice.first_id.to_string())
                .replace("{title}", &notice.first_title)
        } else {
            s::requests_arrived_many()
                .replace("{n}", &notice.count.to_string())
                .replace("{id}", &notice.first_id.to_string())
                .replace("{title}", &notice.first_title)
        };
        if self.window_active {
            self.notify(&format!("{} : {body}", notice.project_name), None, cx);
            return;
        }
        if !self.model.read(cx).engine.notifications() {
            return;
        }
        let target = format!("requests:{}", notice.project.display());
        crate::notify::show(window, &notice.project_name, &body, &target);
    }

    /// The notifications the user clicks: each brings the window forward on its conversation
    /// (the system raised it already), unless it went to the trash meanwhile. And the one left
    /// in the notification area goes as the app quits.
    pub(super) fn hear_clicks(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        cx.on_app_quit(|_, _| {
            crate::notify::withdraw_now();
            async {}
        })
        .detach();
        let Some(mut clicks) = crate::notify::clicks() else {
            return;
        };
        cx.spawn_in(window, async move |this, cx| {
            while let Some(id) = clicks.recv().await {
                let opened = this.update_in(cx, |this, window, cx| {
                    // Hidden while a1pa worked behind it: shown again, its sign gone.
                    crate::background::reopen(window, cx);
                    if let Some(path) = id.strip_prefix("requests:") {
                        this.show_requests(std::path::PathBuf::from(path), window, cx);
                        return;
                    }
                    let there = this
                        .model
                        .read(cx)
                        .meta(&id)
                        .is_some_and(|m| m.trashed.is_none());
                    if there {
                        this.select(&id, window, cx);
                    }
                });
                if opened.is_err() {
                    return;
                }
            }
        })
        .detach();
    }
}

/// Whether conversation `id` was started (or its starter, and so on) by one this window sent to
/// in this run: a bounded walk up who started whom.
fn started_from_here(model: &crate::model::Model, id: &str) -> bool {
    let mut at = model.meta(id).and_then(|m| m.launched_by.as_deref());
    for _ in 0..64 {
        let Some(by) = at else {
            return false;
        };
        if model.sent_here.contains(by) {
            return true;
        }
        at = model.meta(by).and_then(|m| m.launched_by.as_deref());
    }
    false
}
