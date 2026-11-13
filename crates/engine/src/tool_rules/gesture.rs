//! The gestures on the rules a project keeps in one tool: added to their folders' shared files
//! (the palettes, the folder's menu), and taken back by the notice's Undo. The judge's verdicts
//! follow a1pa's own change of a file (`Verdicts::moved`): adding one rule asks nothing again of
//! the others.

use std::future::Future;
use std::path::Path;
use std::sync::Arc;

use super::add::{self, Added};
use super::{ToolRule, lf, read_shared};
use crate::optimize::Undone;
use crate::{Engine, Inner};

impl Engine {
    /// Adds `rules` to their folders' shared files, those a file holds word for word already left
    /// out (asked twice, nothing goes in twice); every file or none: one that fails puts the
    /// others back. What was done, for the notice's Undo (empty: nothing was left to add); why
    /// not, in the system's words.
    pub fn add_tool_rules(
        &self,
        rules: Vec<ToolRule>,
    ) -> impl Future<Output = Result<Vec<Added>, String>> + Send + 'static {
        // Shared with the blocking write, which outlives this borrow. On the engine's runtime: an
        // interface awaits the answer on its own executor.
        let inner = Arc::clone(&self.inner);
        let written = self
            .inner
            .rt
            .spawn_blocking(move || add_all(&inner, &rules));
        async move {
            written
                .await
                .unwrap_or_else(|_| Err("the write stopped".to_string()))
        }
    }

    /// Takes `added` back, the last first: each file as it was while it holds what a1pa wrote; one
    /// changed since is left as it is, counted.
    pub fn tool_rules_undo(
        &self,
        added: Vec<Added>,
    ) -> impl Future<Output = Undone> + Send + 'static {
        let n = added.len();
        // Shared with the blocking write, which outlives this borrow; on the engine's runtime, as
        // above.
        let inner = Arc::clone(&self.inner);
        let undone = self
            .inner
            .rt
            .spawn_blocking(move || undo_all(&inner, &added));
        // A stopped task put nothing back: each file is said left.
        async move { undone.await.unwrap_or(Undone { put: 0, left: n }) }
    }
}

fn add_all(inner: &Inner, rules: &[ToolRule]) -> Result<Vec<Added>, String> {
    // A rule names the folder it goes to: never one relative to this process's own folder.
    if rules.iter().any(|r| !r.folder.is_absolute()) {
        return Err("a rule names no folder".to_string());
    }
    let _one = inner.tool_rules.writing.lock();
    // Borrowed: the folders in the order their rules come, a few.
    let mut folders: Vec<&Path> = Vec::new();
    for r in rules {
        if !folders.contains(&r.folder.as_path()) {
            folders.push(&r.folder);
        }
    }
    // Allocated: what each file's write did, for the Undo.
    let mut done: Vec<Added> = Vec::new();
    for folder in folders {
        let shared = read_shared(folder).map(lf).unwrap_or_default();
        // Cloned: the rules written, the folder's own, each text once (a few short texts).
        let mut these: Vec<ToolRule> = Vec::new();
        for r in rules.iter().filter(|r| r.folder == folder) {
            if !shared.contains(r.text.trim()) && !these.iter().any(|t| t.text == r.text) {
                these.push(r.clone());
            }
        }
        if these.is_empty() {
            continue;
        }
        match add::add(folder, &these) {
            Ok(added) => {
                moved(inner, &added, true);
                done.push(added);
            }
            Err(e) => {
                // Every file or none: those written go back (the lock held: no other write
                // comes between).
                for a in done.iter().rev() {
                    if matches!(add::undo(a), Ok(true)) {
                        moved(inner, a, false);
                    }
                }
                return Err(crate::words::system(&e));
            }
        }
    }
    Ok(done)
}

fn undo_all(inner: &Inner, added: &[Added]) -> Undone {
    let _one = inner.tool_rules.writing.lock();
    let mut undone = Undone::default();
    for a in added.iter().rev() {
        match add::undo(a) {
            Ok(true) => {
                moved(inner, a, false);
                undone.put += 1;
            }
            Ok(false) => undone.left += 1,
            Err(e) => {
                tracing::warn!("tool rules: a shared file was not put back: {}", e.kind());
                undone.left += 1;
            }
        }
    }
    undone
}

/// The judge's verdicts follow a change a1pa made to a shared file: `added` written (`on`), or
/// taken back.
fn moved(inner: &Inner, added: &Added, on: bool) {
    let Some(folder) = added.path.parent() else {
        return;
    };
    // Allocated: both texts in line feeds, as the verdicts read them, once per gesture.
    let before = lf(added.before.clone().unwrap_or_default());
    let after = lf(added.after.clone());
    let (from, to) = match on {
        true => (&before, &after),
        false => (&after, &before),
    };
    inner.tool_rules.verdicts.moved(folder, from, to);
}
