//! In production or in development (`alpaa_engine::cutover`): what the user says of the
//! projects of a conversation and of the conversation itself, shown at once, then the engine's
//! word on it, the same, follows.

use std::path::PathBuf;

use alpaa_engine::cutover::Production;
use alpaa_engine::skills::Cutover;
use gpui::Context;

use super::{Change, Model};

impl Model {
    /// What is in production for conversation `id`: its projects, what holds, its marks
    /// (`cutover::production`, as the engine's skills go by it).
    pub fn production_of(&self, id: Option<&str>) -> Production {
        let m = id.and_then(|id| self.meta(id));
        alpaa_engine::cutover::production(&self.projects, |i| self.meta(i), m)
    }

    /// What is in production for conversation `id` (drawn at each frame: no key made).
    pub fn cutover_in(&self, id: Option<&str>) -> Cutover {
        let Some(m) = id.and_then(|id| self.meta(id)) else {
            return Cutover::None;
        };
        let unreleased = alpaa_engine::cutover::unreleased_in(|i| self.meta(i), m);
        alpaa_engine::cutover::of(&self.projects, &m.folders, unreleased)
    }

    /// Project `key` in development (`dev`), or in production: the engine keeps the rest of what
    /// was said of it.
    pub fn set_project_dev(&mut self, key: PathBuf, dev: bool, cx: &mut Context<Model>) {
        self.engine.set_project_dev(&key, dev);
        // The model's copy at once (the engine tells it again, the same).
        let mut state = self.projects.state(&key);
        state.dev = dev;
        match state == alpaa_engine::projects::ProjectState::default() {
            true => self.projects.states.remove(&key),
            false => self.projects.states.insert(key, state),
        };
        self.list_rev += 1;
        cx.emit(Change::List);
        cx.notify();
    }

    /// The first project of the conversation shown, turned the other way (the palette).
    pub fn flip_project_dev(&mut self, cx: &mut Context<Model>) {
        let first = self
            .production_of(self.current.as_deref())
            .projects
            .into_iter()
            .next();
        if let Some((key, dev)) = first {
            self.set_project_dev(key, !dev, cx);
        }
    }

    /// The feature of the conversation shown, turned the other way (the palette).
    pub fn flip_unreleased(&mut self, cx: &mut Context<Model>) {
        // Cloned: the id outlives the borrow of `self` the update below takes.
        let Some(id) = self.current.clone() else {
            return;
        };
        let on = self.meta(&id).is_some_and(|m| m.unreleased);
        self.set_unreleased(&id, !on, cx);
    }

    /// Conversation `id`'s feature not yet in production (`on`), or as its project.
    pub fn set_unreleased(&mut self, id: &str, on: bool, cx: &mut Context<Model>) {
        // The list's copy follows at once: the menu shows it before the engine tells it.
        if let Some(m) = self.list.iter_mut().find(|m| m.id == id) {
            m.unreleased = on;
        }
        self.engine.set_unreleased(id, on);
        cx.emit(Change::List);
        cx.notify();
    }
}
