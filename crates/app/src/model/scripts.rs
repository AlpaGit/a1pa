//! A project's scripts and services (`alpaa_engine::scripts`): what the conversation shown declares,
//! looked for off the window's thread when it becomes the one shown, when the palette opens (for
//! its next opening) and when its repository is looked at (at most once every few seconds for the
//! same conversation in the same folders), and on a gesture; the runs as the engine tells them; a
//! script started, stopped.

use std::sync::Arc;
use std::time::{Duration, Instant};

use alpaa_engine::scripts::{Listed, Run, Unoffered};
use gpui::Context;

use super::Model;

/// How long a look at the declared scripts stands before the next repository look reads again.
const FRESH: Duration = Duration::from_secs(5);

impl Model {
    /// Looks again for what the conversation shown declares, unless it was looked for a moment
    /// ago (`force`: a gesture, always). A look under way is replaced.
    pub fn look_for_scripts(&mut self, force: bool, cx: &mut Context<Model>) {
        // Copied: the look and the model each keep the conversation it is for.
        let Some(id) = self.current.clone() else {
            return;
        };
        let folders = self.folders();
        let fresh = self
            .scripts_looked
            .as_ref()
            .is_some_and(|(of, at, seen)| *of == id && *seen == folders && at.elapsed() < FRESH);
        if fresh && !force {
            return;
        }
        // Copied: the look names the conversation it was for, and its folders then.
        self.scripts_looked = Some((id.clone(), Instant::now(), folders));
        // Shared: the look runs on the engine's runtime.
        let engine = Arc::clone(&self.engine);
        let look = engine.scripts(&id);
        self.scripts_look = Some(cx.spawn(async move |this, cx| {
            let listed = look.await;
            this.update(cx, |m, cx| {
                let now = Some((id, listed));
                if m.scripts != now {
                    m.scripts = now;
                    cx.notify();
                }
            })
            .ok();
        }));
    }

    /// What the conversation shown declares: its scripts, or why none is offered; None while not
    /// looked for yet.
    pub fn scripts_shown(&self) -> Option<&Result<Listed, Unoffered>> {
        let (of, listed) = self.scripts.as_ref()?;
        (self.current.as_deref() == Some(of.as_str())).then_some(listed)
    }

    /// Script `name`'s last run in the conversation shown's project, as the engine told it.
    pub fn script_run(&self, name: &str) -> Option<&Run> {
        let Some(Ok(listed)) = self.scripts_shown() else {
            return None;
        };
        self.script_runs
            .iter()
            .find(|r| r.name == name && r.root == listed.root)
    }

    /// The runs, as the engine tells them at each change.
    pub(super) fn scripts_ran(&mut self, runs: Vec<Run>, cx: &mut Context<Model>) {
        if self.script_runs != runs {
            self.script_runs = runs;
            cx.notify();
        }
    }

    /// Starts script `name` of the conversation shown's project; why it could not is said under
    /// the composer.
    pub fn start_script(&mut self, name: &str, cx: &mut Context<Model>) {
        let Some(id) = self.current.as_deref() else {
            return;
        };
        let started = self.engine.start_script(id, name);
        cx.spawn(async move |this, cx| {
            if let Err(why) = started.await {
                this.update(cx, |_, cx| {
                    let line = alpaa_engine::scripts::said::unoffered(&why);
                    cx.emit(super::Change::Told(line));
                })
                .ok();
            }
        })
        .detach();
    }

    /// Stops script `name` of the conversation shown's project.
    pub fn stop_script(&mut self, name: &str) {
        if let Some(id) = self.current.as_deref() {
            self.engine.stop_script(id, name);
        }
    }
}
