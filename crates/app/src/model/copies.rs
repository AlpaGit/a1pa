//! "Work in a copy" (`alpaa_engine::copies`): the conversation shown moves to a git working copy
//! of its repository (a new branch, a branch that exists, a pull request's head), made off the
//! window's thread; the line under its composer says it being made, made, its setup's failures,
//! a setup held for the user's word ("Prepare"), or why it could not be.

use std::sync::Arc;

use alpaa_engine::copies::{CopyFrom, said};
use gpui::Context;

use super::Model;

impl Model {
    /// Whether "Work in a copy" is offered for conversation `id`: tied to a folder, no copy yet,
    /// and nothing said in it yet (its agent's earlier work would stay behind in the repository).
    pub fn copy_offered(&self, id: Option<&str>) -> bool {
        let Some(id) = id else { return false };
        // Being made: offered no more.
        if self
            .copy_said
            .get(id)
            .is_some_and(|line| line == said::making())
        {
            return false;
        }
        let empty = self
            .threads
            .get(id)
            .is_none_or(|t| t.count.unwrap_or(0) == 0);
        empty
            && self
                .list
                .iter()
                .find(|m| m.id == id)
                .is_some_and(|m| m.in_copy().is_none() && !m.folders.is_empty())
    }

    /// Whether conversation `id`'s copy holds its setup for the user's word (a pull request from
    /// a fork), and nothing runs it yet.
    pub fn copy_held(&self, id: Option<&str>) -> bool {
        let Some(id) = id else { return false };
        let running = self
            .copy_said
            .get(id)
            .is_some_and(|line| line == said::preparing());
        !running
            && self
                .list
                .iter()
                .find(|m| m.id == id)
                .and_then(|m| m.in_copy())
                .is_some_and(|c| c.held)
    }

    /// The name a folder of the shown conversation goes by: a working copy by its repository's
    /// (`copies::outside`), the copy's own drawn name meaning nothing to the user.
    pub fn folder_shown_name(&self, folder: &std::path::Path) -> String {
        let copy = self.current.as_deref().and_then(|id| {
            self.list
                .iter()
                .find(|m| m.id == id)
                .and_then(|m| m.in_copy())
        });
        // Owned: one path, as the list hands them out.
        let named = alpaa_engine::copies::outside(&[folder.to_path_buf()], copy);
        crate::git_panel::folder_name(named.first().map_or(folder, |p| p.as_path()))
    }

    /// "Preparing the copy…" while conversation `id`'s copy, made, runs its setup (the gesture
    /// still said "Copying the repository…"): the meta shows the copy before the setup ends.
    pub fn copy_preparing(&self, id: Option<&str>) -> Option<&'static str> {
        let id = id?;
        let making = self
            .copy_said
            .get(id)
            .is_some_and(|line| line == said::making());
        let made = self
            .list
            .iter()
            .find(|m| m.id == id)
            .is_some_and(|m| m.in_copy().is_some());
        (making && made).then(said::preparing)
    }

    /// The branch the shown conversation's copy integrates into (`WorkCopy::target_branch`): the git
    /// panel's Integrate names it.
    pub fn copy_into(&self) -> Option<String> {
        let id = self.current.as_deref()?;
        let copy = self.list.iter().find(|m| m.id == id)?.in_copy()?;
        // Owned: the label is drawn past the model's borrow.
        copy.target_branch().map(str::to_string)
    }

    /// Whether the conversation shown works in a working copy of a1pa's.
    pub fn in_copy(&self) -> bool {
        let id = self.current.as_deref();
        self.list
            .iter()
            .find(|m| Some(m.id.as_str()) == id)
            .is_some_and(|m| m.in_copy().is_some())
    }

    /// The conversation shown works in a copy of its repository from now on, made as `from`
    /// says.
    pub fn work_in_copy(&mut self, from: CopyFrom, cx: &mut Context<Model>) {
        // Copied: the id names the conversation in the line and the call, past this borrow.
        let Some(id) = self.current.clone() else {
            return;
        };
        // Copied: the line under the composer names the conversation it is for.
        self.copy_said
            .insert(id.clone(), said::making().to_string());
        cx.notify();
        // Shared with the task.
        let engine = Arc::clone(&self.engine);
        cx.spawn(async move |this, cx| {
            let made = engine.work_in_copy(&id, from).await;
            this.update(cx, |m, cx| {
                let line = match made {
                    Ok(made) => said::made_line(&made),
                    Err(why) => said::failure(&why),
                };
                m.copy_said.insert(id, line);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// The setup the shown conversation's copy held runs now ("Prepare").
    pub fn prepare_copy(&mut self, cx: &mut Context<Model>) {
        // Copied: as above.
        let Some(id) = self.current.clone().filter(|id| self.copy_held(Some(id))) else {
            return;
        };
        // Copied: as above.
        self.copy_said
            .insert(id.clone(), said::preparing().to_string());
        cx.notify();
        // Shared with the task.
        let engine = Arc::clone(&self.engine);
        cx.spawn(async move |this, cx| {
            let ran = engine.prepare_copy(&id).await;
            this.update(cx, |m, cx| {
                m.copy_said.insert(id, said::prepared_line(&ran));
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}
