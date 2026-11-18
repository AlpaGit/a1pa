//! The track of the conversation's children, above its composer (`alpaa_engine::subchats::track`):
//! one quiet line in words ("2 au travail, 1 attend"), only while it has children or subagents
//! of its CLI to show, its place kept while it does; its menu (a click, the right button,
//! Shift+F10 or the Menu key) lists each child (its title, model, effort in force, mode and state;
//! a row opens its latest branch beside), then its CLI's own subagents (`track::agents`: a row
//! opens its thread, read only), then stops them all. Idle and ended agents have no entry.

use std::time::Instant;

use alpaa_engine::conversations::Meta;
use alpaa_engine::subchats::track::{self, Child, Facts, State};
use alpaa_ui::{Button, IconName, MenuEntry, MenuItem, space};
use gpui::{
    AnyElement, Context, InteractiveElement, IntoElement, MouseButton, ParentElement, Styled,
    Window, div,
};

use super::{Composer, REOPEN_AFTER, open_menu};
use crate::model::{Change, Model};

/// What conversation `m` does now, as the window's events tell it: the engine's one rule
/// (`track::state`).
pub(crate) fn state_of(model: &Model, m: &Meta) -> State {
    let t = model.threads.get(&m.id);
    track::state(Facts::of(
        m,
        t.is_some_and(|t| t.asks.waits()),
        // At work as the list says it: never a wait for a limit's end.
        t.is_some_and(|t| t.at_work()),
        t.is_some_and(|t| t.failure.is_some()),
    ))
}

/// Each child of `id` with what it does now (its family of branches' most pressing member, or
/// what calls the user further down its track), borrowed from the model.
pub(crate) fn children_of<'a>(model: &'a Model, id: &str) -> Vec<(Child<'a>, State)> {
    let kids = track::children(&model.list, id);
    if kids.is_empty() {
        return Vec::new();
    }
    let below = track::Tracks::new(&model.list).below(&model.list, |m| state_of(model, m).calls());
    kids.into_iter()
        .map(|c| {
            let deeper = c.members.iter().any(|m| below.contains(m.id.as_str()));
            let state = track::most(
                c.members
                    .iter()
                    .map(|m| state_of(model, m))
                    .chain(deeper.then_some(State::Below)),
            );
            (c, state)
        })
        .collect()
}

/// Work still owns a place during a retry, queued delivery or a background command. This is
/// deliberately separate from `state_of`: waiting for a quota must not be labelled working.
fn holds_work(model: &Model, m: &Meta) -> bool {
    !m.ended
        && m.trashed.is_none()
        && (model
            .threads
            .get(&m.id)
            .is_some_and(|t| t.running() || !t.jobs.is_empty())
            || !m.queue.is_empty()
            || !m.sending.is_empty()
            || !m.mail.is_empty())
}

/// Only current work or a request for attention, including the path to an active descendant.
fn current_children<'a>(model: &'a Model, id: &str) -> Vec<(Child<'a>, State)> {
    // Reuse the track's borrowed rows, rather than clone metadata for the filtered menu.
    let mut children = children_of(model, id);
    if children.is_empty() {
        return children;
    }
    let below = track::Tracks::new(&model.list).below(&model.list, |m| holds_work(model, m));
    children.retain(|(child, state)| {
        (*state != State::AtRest && child.members.iter().any(|m| !m.ended))
            || child
                .members
                .iter()
                .any(|m| holds_work(model, m) || below.contains(m.id.as_str()))
    });
    children
}

impl Composer {
    pub(crate) fn render_track(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let id = self.draft_of.as_deref()?;
        let model = self.model.read(cx);
        // Allocated: the children's states, a few, once per drawing.
        let states: Vec<State> = current_children(model, id)
            .into_iter()
            .map(|(_, s)| s)
            .collect();
        // Reuse the borrowed rows for the chip as well as its menu: completed CLI agents hide.
        let mut agents = model.agents_shown(id);
        agents.retain(|agent| agent.ended.is_none());
        let limits = alpaa_engine::subchats::limits::said::line(
            self.subagent_counts.read(&model.engine, id),
        );
        let line = limits.or_else(|| track::agents::line(track::line(&states), &agents))?;
        let open = self.adds.track.is_some();
        // Its menu floats above it, over the thread, never over the field. Shared, not copied:
        // the menu entity's handle.
        let menu = self
            .adds
            .track
            .as_ref()
            .filter(|o| o.conv.as_deref() == Some(id))
            .map(|o| super::above(o.menu.clone(), gpui::px(0.)));
        Some(
            div()
                .w_full()
                .flex()
                .relative()
                .px(space::S1)
                .children(menu)
                .child(
                    // The right button and the context menu keys open the same menu.
                    div()
                        .key_context("Track")
                        .on_action(cx.listener(|this, _: &crate::actions::ContextMenu, w, cx| {
                            this.toggle_track(w, cx)
                        }))
                        .on_mouse_down(
                            MouseButton::Right,
                            cx.listener(|this, _, window, cx| {
                                cx.stop_propagation();
                                this.toggle_track(window, cx)
                            }),
                        )
                        .child(
                            Button::new("track", line)
                                .ghost()
                                .small()
                                .icon(IconName::MessageSquare)
                                .menu(open)
                                .on_click(
                                    cx.listener(|this, _, window, cx| {
                                        this.toggle_track(window, cx)
                                    }),
                                ),
                        ),
                )
                .into_any_element(),
        )
    }

    /// The track's line: its menu opens, or closes.
    pub(crate) fn toggle_track(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self
            .adds
            .track_closed
            .take()
            .is_some_and(|t| t.elapsed() < REOPEN_AFTER)
        {
            return;
        }
        if self.adds.track.is_some() {
            self.close_track(window, cx);
            return;
        }
        let restore = self.close_others_for(window, cx);
        let entries = self.track_entries(cx);
        if entries.is_empty() {
            return;
        }
        // Copied: the menu outlives the model's borrow.
        let conv = self.draft_of.clone();
        self.adds.track = Some(open_menu(
            entries,
            conv,
            restore,
            Self::close_track,
            window,
            cx,
        ));
        cx.notify();
    }

    pub(super) fn close_track(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(open) = self.adds.track.take() {
            self.adds.track_children.clear();
            self.adds.track_agents.clear();
            self.adds.track_closed = Some(Instant::now());
            self.give_focus_back(open, window, cx);
            cx.notify();
        }
    }

    pub(super) fn track_rows_gone(&self, cx: &gpui::App) -> bool {
        let Some(id) = self.draft_of.as_deref() else {
            return true;
        };
        let model = self.model.read(cx);
        let children = current_children(model, id);
        let agents = model.agents_shown(id);
        self.adds
            .track_children
            .iter()
            .any(|id| !children.iter().any(|(c, _)| c.root.id == *id))
            || self
                .adds
                .track_agents
                .iter()
                .any(|call| !agents.iter().any(|a| a.call == *call && a.ended.is_none()))
    }

    fn track_entries(&mut self, cx: &mut Context<Self>) -> Vec<MenuEntry> {
        let Some(id) = self.draft_of.clone() else {
            return Vec::new();
        };
        let model = self.model.read(cx);
        // Reuse the existing borrowed row buffers; idle and ended agents have no menu entry.
        let children = current_children(model, &id);
        let mut agents = model.agents_shown(&id);
        agents.retain(|agent| agent.ended.is_none());
        // Owned ids: the menu outlives this model borrow and must close when a row ends.
        // Reuse its buffers instead of retaining whole child metadata or CLI transcripts.
        self.adds.track_children.clear();
        self.adds
            .track_children
            .extend(children.iter().map(|(c, _)| c.root.id.clone()));
        self.adds.track_agents.clear();
        self.adds
            .track_agents
            .extend(agents.iter().map(|a| a.call.clone()));
        if children.is_empty()
            && agents.is_empty()
            && alpaa_engine::subchats::limits::said::line(model.engine.subagent_status(&id))
                .is_none()
        {
            return Vec::new();
        }
        let weak = cx.weak_entity();
        // Allocated: the menu's rows, made when it opens.
        let mut out: Vec<MenuEntry> = Vec::new();
        // Weak: the deferred selection must not retain its composer or update it under the menu.
        let controls = weak.clone();
        out.push(
            MenuItem::new(alpaa_engine::subchats::limits::said::settings())
                .on_select(move |window, cx| {
                    // Weak: the menu has gone before its owner's popover is opened.
                    let controls = controls.clone();
                    window.defer(cx, move |window, cx| {
                        let _ = controls.update(cx, |c, cx| c.show_subagents(window, cx));
                    });
                })
                .into(),
        );
        if !children.is_empty() {
            out.push(MenuEntry::Header(track::track_current().into()));
        }
        for (child, state) in &children {
            // Weak: a row's handler must not keep the composer alive.
            let weak = weak.clone();
            // Copied: the row keeps the id it opens: its family's latest branch.
            let open = child.latest.id.clone();
            // Allocated: the row's title, made plain once when the menu opens.
            let title = match child.root.title.trim() {
                "" => alpaa_engine::subchats::said::subchat_untitled().to_string(),
                t => alpaa_engine::words::plain(t),
            };
            out.push(
                MenuItem::new(title)
                    .icon(IconName::MessageSquare)
                    .detail(child_detail(model, child, *state))
                    .on_select(move |_, cx| {
                        weak.update(cx, |c, cx| {
                            // Copied: the row may run again while its menu lives.
                            let open = open.clone();
                            c.model.update(cx, |m, cx| m.open_beside(&open, None, cx));
                        })
                        .ok();
                    })
                    .into(),
            );
        }
        if !agents.is_empty() {
            if !children.is_empty() {
                out.push(MenuEntry::Separator);
            }
            out.push(MenuEntry::Header(track::agents::heading(&agents).into()));
        }
        for agent in &agents {
            // Weak: a row's handler must not keep the composer alive.
            let weak = weak.clone();
            // Copied: the row keeps the conversation and the call it opens.
            let (conv, call) = (id.clone(), agent.call.clone());
            out.push(
                MenuItem::new(track::agents::title(agent))
                    .icon(IconName::User)
                    // What it does now, whole: a title made from a task may be long. Its kind
                    // shows in its thread.
                    .state(track::agents::now(agent))
                    .on_select(move |_, cx| {
                        weak.update(cx, |c, cx| {
                            // Copied: the row may run again while its menu lives.
                            let (id, call) = (conv.clone(), call.clone());
                            c.model
                                .update(cx, |_, cx| cx.emit(Change::OpenCliAgent { id, call }));
                        })
                        .ok();
                    })
                    .into(),
            );
        }
        let stop = !children.is_empty() || !agents.is_empty();
        if stop {
            out.push(MenuEntry::Separator);
        }
        if stop {
            // Moved: the row keeps the conversation it stops.
            let parent = id;
            out.push(
                MenuItem::new(track::track_stop_all())
                    .icon(IconName::Stop)
                    .on_select(move |_, cx| {
                        weak.update(cx, |c, cx| {
                            c.model.read(cx).engine.stop_all(&parent);
                        })
                        .ok();
                    })
                    .into(),
            );
        }
        out
    }
}

/// A child's row, after its title: what it does first (a narrow menu cuts the end), then its
/// model and the effort it runs at, its mode.
fn child_detail(model: &Model, family: &Child<'_>, state: State) -> String {
    let child = family.latest;
    let words = if state == State::AtRest {
        if family.members.iter().any(|m| holds_work(model, m)) {
            track::track_state_pending()
        } else {
            track::track_state_descendants()
        }
    } else {
        state.words()
    };
    // Allocated: the row's words, once when the menu opens.
    let mut parts: Vec<String> = vec![words.to_string()];
    if let Some(pick) = &child.pick {
        let view = model
            .connectors
            .iter()
            .find(|c| c.config.id == pick.connector);
        match view {
            Some(c) => {
                let offer = alpaa_engine::connect::Offering::of(c);
                parts.push(offer.label(&pick.model, crate::strings::demo()));
                if let Some(e) = offer.effort_in_force(&pick.model, pick.effort.as_deref()) {
                    parts.push(alpaa_engine::effort::level_name(e));
                }
            }
            // Copied: the model's own name, its connector gone.
            None => parts.push(pick.model.clone()),
        }
    }
    if !child.folders.is_empty() {
        parts.push(crate::strings::mode_label(model.mode_of(&child.id).0).to_string());
    }
    parts.join(", ")
}
