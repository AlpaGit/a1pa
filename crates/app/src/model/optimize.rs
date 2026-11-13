//! "Optimize the instructions" (`alpaa_engine::optimize`), as the window holds it: what the
//! conversation shown offers (looked at on the engine's runtime when it is shown, and when the
//! palette opens), the work started in a conversation of its own, and its files put back.

use std::sync::Arc;

use alpaa_core::Pick;
use alpaa_engine::optimize::{Instructions, said};
use gpui::Context;

use super::{Change, Model};

impl Model {
    /// What the action offers in the conversation shown, as last looked at; None: not looked at
    /// yet, or another conversation is shown.
    pub fn instructions(&self) -> Option<&Instructions> {
        let id = self.current.as_deref()?;
        self.instructions
            .as_ref()
            .filter(|(of, _)| of == id)
            .map(|(_, i)| i)
    }

    /// Looks at what the action offers in the conversation shown, off the window's thread.
    pub fn look_instructions(&mut self, cx: &mut Context<Model>) {
        let Some(id) = self.current.clone() else {
            return;
        };
        // Shared with the task; the id copied for it.
        let engine = Arc::clone(&self.engine);
        cx.spawn(async move |this, cx| {
            let found = engine.instructions(&id).await;
            this.update(cx, |m, cx| {
                // A look for a conversation no longer shown keeps nothing.
                if m.current.as_deref() == Some(id.as_str()) {
                    m.instructions = Some((id, found));
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// Starts the work on `pick` (None: the agent offered first), in a conversation of its own
    /// shown at once; why not, in the line under the composer.
    pub fn optimize(&mut self, pick: Option<Pick>, cx: &mut Context<Model>) {
        let Some(id) = self.current.clone() else {
            return;
        };
        // Copied: the line under the composer says the work starting, in this conversation.
        self.optimize_said = Some((id.clone(), said::optimize_starting().to_string()));
        cx.notify();
        // Shared with the task.
        let engine = Arc::clone(&self.engine);
        cx.spawn(async move |this, cx| {
            let started = engine.optimize(&id, pick).await;
            this.update(cx, |m, cx| {
                m.optimize_said = None;
                match started {
                    // Shown only if the user is still where the gesture was made.
                    Ok(new) if m.current.as_deref() == Some(id.as_str()) => m.select(&new, cx),
                    Ok(_) => {}
                    Err(refused) => {
                        m.optimize_said = said::refused(&refused).map(|line| (id, line));
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Adds `rules` to their folders' shared files (`alpaa_engine::tool_rules`), off the window's
    /// thread: offered back in the window's notice, or why not; what the action offers is looked
    /// at again.
    pub fn add_tool_rules(
        &mut self,
        rules: Vec<alpaa_engine::tool_rules::ToolRule>,
        cx: &mut Context<Model>,
    ) {
        use alpaa_engine::tool_rules::said;
        let added = self.engine.add_tool_rules(rules);
        cx.spawn(async move |this, cx| {
            let added = added.await;
            this.update(cx, |m, cx| {
                match added {
                    Ok(added) if !added.is_empty() => cx.emit(Change::RulesAdded { added }),
                    Ok(_) => {}
                    // Owned: the notice keeps its words.
                    Err(why) => cx.emit(Change::Told(
                        said::add_failed().replace("{why}", &alpaa_engine::words::plain(&why)),
                    )),
                }
                m.look_instructions(cx);
            })
            .ok();
        })
        .detach();
    }

    /// Takes rules added back (the notice's Undo); a file changed since is left, and said.
    pub fn tool_rules_undo(
        &mut self,
        added: Vec<alpaa_engine::tool_rules::add::Added>,
        cx: &mut Context<Model>,
    ) {
        use alpaa_engine::tool_rules::said;
        let undone = self.engine.tool_rules_undo(added);
        cx.spawn(async move |this, cx| {
            let undone = undone.await;
            this.update(cx, |m, cx| {
                if undone.left > 0 {
                    // Owned: the notice keeps its words.
                    cx.emit(Change::Told(said::undo_left().to_string()));
                }
                m.look_instructions(cx);
            })
            .ok();
        })
        .detach();
    }

    /// Puts back the files work `id` changed; `notice`: offered back in the window's notice
    /// (its own Undo puts the work back, and offers nothing more).
    pub fn optimize_undo(&mut self, id: String, notice: bool, cx: &mut Context<Model>) {
        // Shared with the task.
        let engine = Arc::clone(&self.engine);
        cx.spawn(async move |this, cx| {
            let swapped = engine.optimize_undo(&id).await;
            this.update(cx, |m, cx| {
                match swapped {
                    Ok(undone) if notice && undone.put > 0 => {
                        cx.emit(Change::Optimized { id, undone })
                    }
                    // Nothing put back, or files left: said where the gesture was made.
                    Ok(undone) if notice || undone.left > 0 => {
                        m.optimize_said = Some((id, said::undone(&undone)));
                    }
                    Ok(_) => {}
                    Err(refused) => {
                        m.optimize_said = said::refused(&refused).map(|line| (id, line));
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}
