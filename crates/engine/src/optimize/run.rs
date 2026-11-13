//! The action itself, on the engine's runtime (the disk is read and written off the interface's
//! thread): what it offers in a conversation, the work started in a conversation of its own, and
//! the files put back.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use alpaa_core::Pick;

use super::{Found, Instructions, Refused, SPLIT_AT, Undone, found, prompt, said, split};
use crate::conversations::{Out, new_id};
use crate::{Engine, Inner};

impl Engine {
    /// What the action offers in conversation `id`: its folders' instruction files, the coding
    /// agents that may optimize them, and whether `id` is itself such a work whose files from
    /// before are kept.
    pub fn instructions(&self, id: &str) -> impl Future<Output = Instructions> + Send + 'static {
        let (tx, rx) = tokio::sync::oneshot::channel();
        // Shared with the task, which outlives this call; the id copied for it.
        let (inner, id) = (Arc::clone(&self.inner), id.to_string());
        self.inner.rt.spawn(async move {
            let _ = tx.send(look(&inner, &id).await);
        });
        async move { rx.await.unwrap_or_default() }
    }

    /// Optimizes the instruction files of conversation `id`'s folders: they are kept first (and
    /// split by a1pa when one is too large to load), then a new conversation in the same
    /// folders, on `pick` (None: the first agent `instructions` offers), asks its coding agent
    /// to do it. The new conversation's id, or why nothing was done.
    pub fn optimize(
        &self,
        id: &str,
        pick: Option<Pick>,
    ) -> impl Future<Output = Result<String, Refused>> + Send + 'static {
        let (tx, rx) = tokio::sync::oneshot::channel();
        // Shared with the task, which outlives this call; the id copied for it.
        let (inner, id) = (Arc::clone(&self.inner), id.to_string());
        self.inner.rt.spawn(async move {
            let _ = tx.send(start(&inner, &id, pick).await);
        });
        // No answer (the engine stopped): nothing to say, a gesture asks anew.
        async move { rx.await.unwrap_or(Err(Refused::Again)) }
    }

    /// Puts back the files an optimizing conversation `id` changed, as they were before it (all
    /// or none; a file changed after the work ended is left, and counted); what they hold now
    /// is kept in turn, so the same gesture undoes it.
    pub fn optimize_undo(
        &self,
        id: &str,
    ) -> impl Future<Output = Result<Undone, Refused>> + Send + 'static {
        let (tx, rx) = tokio::sync::oneshot::channel();
        // Shared with the task, which outlives this call; the id copied for it.
        let (inner, id) = (Arc::clone(&self.inner), id.to_string());
        self.inner.rt.spawn(async move {
            // Its files no longer say how fast they grow.
            let folders = folders_of(&inner, &id);
            inner.instruction_sizes.forget_in(&folders);
            // The work's journal, for its last activity (opened if it is not).
            let chat = inner.chat(&id).await;
            let swapped = tokio::task::spawn_blocking(move || {
                let since = last_activity(&inner, &id, chat.as_deref());
                let swapped = inner.optimized.swap(&id, since);
                // The files as the user keeps them now: offered again only once they grow.
                if let Ok(Some(_)) = &swapped {
                    inner
                        .optimized_since
                        .settle(&sized_in(&inner, &folders), true);
                }
                swapped
            })
            .await;
            let _ = tx.send(match swapped {
                Ok(Ok(Some(s))) => Ok(Undone {
                    put: s.put,
                    left: s.left,
                }),
                Ok(Ok(None)) => Err(Refused::NothingKept),
                Ok(Err(e)) => Err(Refused::Write(e.to_string())),
                Err(e) => Err(Refused::Write(e.to_string())),
            });
        });
        // No answer (the engine stopped): nothing to say, a gesture asks anew.
        async move { rx.await.unwrap_or(Err(Refused::Again)) }
    }
}

/// When work `id` last did something: now while it is at work, else the date of the last record
/// of its journal (a step, an answer, a stop) or of its meta, the later. A file written after it
/// is someone else's change. Reads the journal: on the blocking pool.
fn last_activity(
    inner: &Inner,
    id: &str,
    chat: Option<&crate::chat::Chat>,
) -> Option<std::time::SystemTime> {
    if inner.at_work(id) {
        return Some(std::time::SystemTime::now());
    }
    let updated = inner.convs.lock().get(id).map(|m| m.updated)?;
    let logged = chat.and_then(|c| {
        let n = c.mem.count();
        n.checked_sub(1)
            .and_then(|i| c.mem.message(i))
            .map(|r| r.date)
    });
    let ms = logged.map_or(updated, |d| d.max(updated));
    Some(std::time::UNIX_EPOCH + std::time::Duration::from_millis(ms.max(0) as u64))
}

impl Inner {
    /// A call of conversation `id` ended: when it is an optimizing work, the files it optimized
    /// are weighed in its folders as it leaves them (`since`; only one work writes there at a
    /// time), so a retry after a failure, or the user's next ask in the work, sets the size it
    /// leaves. Reads the disk: on the blocking pool.
    pub(crate) fn optimizing_ended(self: &Arc<Self>, id: &str) {
        if !self.optimized.has(id) {
            return;
        }
        let folders = folders_of(self, id);
        // Shared with the blocking read, which outlives this call.
        let inner = Arc::clone(self);
        // Detached: the sizes are written on their own, nothing waits for them.
        drop(self.rt.spawn_blocking(move || {
            inner
                .optimized_since
                .settle(&sized_in(&inner, &folders), false);
        }));
    }
}

/// Where `path` lies in its repository: a file of a working copy a conversation alive works in
/// is its repository's (`since`), any other where it is. Owned: the record hashes it, a path
/// per instruction file looked at, a few.
fn place(inner: &Inner, path: &Path) -> PathBuf {
    inner
        .copy_at_folder(path)
        .and_then(|c| crate::copies::in_repo(path, &c))
        .unwrap_or_else(|| path.to_path_buf())
}

/// The instruction files in `folders`, each its place (`place`) and its bytes. Reads the disk:
/// on the blocking pool. Allocated: one per file found, a few.
fn sized_in(inner: &Inner, folders: &[PathBuf]) -> Vec<(PathBuf, u64)> {
    found(folders)
        .iter()
        .map(|f| (place(inner, &f.path()), f.bytes))
        .collect()
}

/// Whether an optimizing work whose folders meet `folders` is at work now (its agent writes).
fn at_work_in(inner: &Inner, folders: &[PathBuf]) -> bool {
    at_work_where(inner, |theirs| theirs.iter().any(|f| folders.contains(f)))
}

/// The same, folders compared by their places (`place`): a work in a working copy writes the
/// files the record keeps for its repository, whose sizes wait for it.
fn at_work_at(inner: &Inner, folders: &[PathBuf]) -> bool {
    // Allocated: the folders' places, a few, once per look.
    let ours: Vec<PathBuf> = folders.iter().map(|f| place(inner, f)).collect();
    at_work_where(inner, |theirs| {
        theirs.iter().any(|f| ours.contains(&place(inner, f)))
    })
}

/// Whether an optimizing work whose folders `meet` is at work now.
fn at_work_where(inner: &Inner, meet: impl Fn(&[PathBuf]) -> bool) -> bool {
    // Copied out of the conversations' lock: the works and their folders, a few, so a place
    // (which reads the list) is never weighed under it.
    let works: Vec<(String, Vec<PathBuf>)> = inner
        .convs
        .lock()
        .list()
        .into_iter()
        .filter(|m| inner.optimized.has(&m.id))
        .map(|m| (m.id, m.folders))
        .collect();
    works
        .iter()
        .any(|(w, folders)| meet(folders) && inner.at_work(w))
}

/// The folders of conversation `id`. Copied: the disk is read with them off the meta's lock.
fn folders_of(inner: &Inner, id: &str) -> Vec<PathBuf> {
    inner
        .convs
        .lock()
        .get(id)
        .map(|m| m.folders.clone())
        .unwrap_or_default()
}

/// The instruction files in `folders`, read on the blocking pool.
async fn files_in(folders: Vec<PathBuf>) -> Vec<Found> {
    match tokio::task::spawn_blocking(move || found(&folders)).await {
        Ok(files) => files,
        Err(e) => {
            // A look that panicked finds nothing, and says so; the next look reads again.
            tracing::warn!("optimize: looking for instruction files: {e}");
            Vec::new()
        }
    }
}

async fn look(inner: &Arc<Inner>, id: &str) -> Instructions {
    let folders = folders_of(inner, id);
    // A file a work still writes keeps its size from before until the work ends.
    let writing = at_work_at(inner, &folders);
    let claude = inner.claude_dirs();
    // Shared with the blocking read, which outlives this borrow.
    let reading = Arc::clone(inner);
    let read = tokio::task::spawn_blocking(move || {
        let files = found(&folders);
        let (settled, grown) = reading
            .optimized_since
            .check(&files, writing, |p| place(&reading, p));
        let (rules, pending) = crate::tool_rules::rules_in(&folders, &claude, &reading.tool_rules);
        (files, settled, grown, rules, pending)
    })
    .await;
    let (files, settled, grown, rules, pending) = match read {
        Ok(read) => read,
        Err(e) => {
            // A look that panicked finds nothing, and says so; the next look reads again.
            tracing::warn!("optimize: looking for instruction files: {e}");
            (Vec::new(), Vec::new(), None, Vec::new(), Vec::new())
        }
    };
    // The rules not judged yet, judged in the background: the next look shows those missing.
    inner.judge_rules(id, pending);
    // An optimized file offers the action again only by its growth since; another, when it
    // grows fast.
    let growing = grown.or_else(|| {
        inner
            .instruction_sizes
            .growing(&files, &settled, crate::conversations::now_ms())
    });
    Instructions {
        files,
        agents: inner.optimize_agents(id),
        kept: inner.optimized.has(id),
        growing,
        settled,
        rules,
    }
}

async fn start(inner: &Arc<Inner>, id: &str, pick: Option<Pick>) -> Result<String, Refused> {
    let folders = folders_of(inner, id);
    if folders.is_empty() {
        return Err(Refused::NoFolder);
    }
    // One work at a time on a folder: a second gesture, another interface's, waits for none,
    // nor one while an earlier work's agent still writes in them.
    let Some(_claim) = inner.optimized.claim(&folders) else {
        return Err(Refused::Busy);
    };
    if at_work_in(inner, &folders) {
        return Err(Refused::Busy);
    }
    // Copied: the files are read with them on the blocking pool (a path or two).
    let files = files_in(folders.clone()).await;
    let Some(largest) = files.iter().max_by_key(|f| f.bytes) else {
        return Err(Refused::NoFile);
    };
    let pick = match pick {
        Some(p) => p,
        None => inner
            .optimize_agents(id)
            .into_iter()
            .next()
            .map(|a| a.pick)
            .ok_or(Refused::NoAgent)?,
    };
    // Owned: the conversation's title names the largest file (its own name, a short word).
    let title = said::optimize_title().replace("{file}", file_name(&largest.rel));
    // The work's conversation first: its id names the copy, which its palette puts back even
    // after a crash in what follows. Copied: the meta keeps the folders.
    let meta = inner
        .convs
        .lock()
        .create_as(new_id(), Some(pick), folders.clone());
    inner.convs.lock().update(&meta.id, |m| m.title = title);
    inner.emit_conversations();
    // Shared with the blocking work; the id, the files and their docs folders copied for it.
    let (keeping, at) = (Arc::clone(inner), meta.id.clone());
    let paths: Vec<PathBuf> = files.iter().map(Found::path).collect();
    // Allocated: where the record finds them (`place`), a few.
    let places: Vec<PathBuf> = paths.iter().map(|p| place(inner, p)).collect();
    let mut watch: Vec<PathBuf> = Vec::new();
    for f in &files {
        let docs = super::docs_of(f);
        if !watch.contains(&docs) {
            watch.push(docs);
        }
    }
    // Copied: what a split goes by, file by file (a path and a folder each).
    let splits: Vec<(PathBuf, PathBuf)> = files
        .iter()
        .map(|f| (f.path(), super::docs_of(f)))
        .collect();
    // Allocated: each file as the agent's message names it (its path from its folder, its full
    // path when the conversation has several: two may share a name), a few.
    let names: Vec<String> = files
        .iter()
        .map(|f| match folders.len() {
            1 => f.rel.clone(),
            _ => f.path().display().to_string(),
        })
        .collect();
    let own_repo = folders.iter().all(|f| f.join(".git").exists());
    type Done = (Vec<String>, Vec<String>);
    let done = tokio::task::spawn_blocking(move || -> Result<Done, Refused> {
        let k = &keeping.optimized;
        k.keep(&at, &paths, &watch, &folders)
            .map_err(|e| Refused::Disk(e.to_string()))?;
        // Read before the split rewrites them; joined to the message only once it worked.
        let originals = read_all(&paths);
        // Allocated: the docs a split writes, a few.
        let mut made = Vec::new();
        let written = split_large(&splits, &mut made);
        // The docs it wrote are named in the copy (as files that did not exist) either way.
        let named = k.made(&at, &made);
        match named.and(written) {
            Ok(split) => {
                // A size measured before is no measure of growth now; the files' sizes once the
                // work ends a call are.
                keeping.instruction_sizes.forget_in(&folders);
                keeping.optimized_since.mark(&places);
                Ok((split, kept_for_the_agent(&keeping.files, &paths, originals)))
            }
            Err(e) => {
                // The folder as it was found, and no copy of a work that never began. Not put
                // back, the copy stays, with the conversation that offers it.
                match k.abandon(&at) {
                    Ok(()) => Err(Refused::Write(e.to_string())),
                    Err(back) => {
                        tracing::warn!("optimize: putting the files back: {back}");
                        Err(Refused::Kept(e.to_string()))
                    }
                }
            }
        }
    })
    .await
    .unwrap_or_else(|e| Err(Refused::Write(e.to_string())));
    let (split_out, before) = match done {
        Ok(done) => done,
        // The files could not be put back: the conversation stays, its palette puts them back.
        Err(r @ Refused::Kept(_)) => return Err(r),
        Err(r) => {
            // Nothing began: the conversation made for it goes to the trash (restorable).
            let at = crate::conversations::now_ms();
            inner
                .convs
                .lock()
                .update(&meta.id, |m| m.trashed = Some(at));
            inner.emit_conversations();
            return Err(r);
        }
    };
    let text = prompt(&super::Asked {
        files: &names,
        split: &split_out,
        own_repo,
        before: &before,
    });
    inner.send_or_queue(&meta.id, Out::text(text), None, Vec::new(), Vec::new());
    Ok(meta.id)
}

/// Each of `paths` as it is now (None: unreadable). Allocated: the instruction files' bytes, a
/// few small files, held until they are joined to the work's message or the work gives up.
fn read_all(paths: &[PathBuf]) -> Vec<Option<Vec<u8>>> {
    paths.iter().map(|p| std::fs::read(p).ok()).collect()
}

/// The instruction files as they were before the work (`originals`, by `paths`), where its agent
/// and a reviewer it starts read them to compare: joined to the work's message as files are
/// (the store of joined files, which Claude Code and an ACP agent read without asking; the same
/// bytes kept once), each as the note that names it there (`attach::kept_note`). A file that
/// cannot be kept there is left out: its copy for putting it back stays (`keep`). Writes the
/// disk: on the blocking pool.
fn kept_for_the_agent(
    store: &crate::files::Store,
    paths: &[PathBuf],
    originals: Vec<Option<Vec<u8>>>,
) -> Vec<String> {
    // Allocated: the notes, one per file kept.
    paths
        .iter()
        .zip(originals)
        .filter_map(|(p, bytes)| {
            let bytes = bytes?;
            let name = p.file_name()?.to_string_lossy();
            match store.put(&bytes) {
                // Allocated: the note, for the message (a short line each).
                Ok(hex) => Some(crate::attach::kept_note(
                    &name,
                    bytes.len() as u64,
                    &store.link(&hex, Some("md")),
                )),
                Err(e) => {
                    tracing::warn!("optimize: keeping {name} for the agent: {e}");
                    None
                }
            }
        })
        .collect()
}

/// The last part of a path from a folder (`crates/x/AGENTS.md`: `AGENTS.md`).
fn file_name(rel: &str) -> &str {
    rel.rsplit('/').next().unwrap_or(rel)
}

/// Splits each file of `splits` past `SPLIT_AT` (`split`), with the docs folder it goes to: its
/// docs written there, never over one there, then its own text (through a link, to the file it
/// names). The docs written, by their paths from the docs folder's parent; each also in `made`.
fn split_large(
    splits: &[(PathBuf, PathBuf)],
    made: &mut Vec<PathBuf>,
) -> std::io::Result<Vec<String>> {
    // Allocated: the docs written, a few, named in the agent's message.
    let mut out = Vec::new();
    for (p, docs) in splits {
        if std::fs::metadata(p).map(|m| m.len()).unwrap_or(0) <= SPLIT_AT {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(p) else {
            // Not text: left as it is, the agent sees it.
            continue;
        };
        let Some(base) = docs.parent() else {
            continue;
        };
        let taken = docs_there(docs);
        let Some(done) = split(&text, &taken) else {
            continue;
        };
        for (name, body) in &done.docs {
            let to = base.join(name);
            if let Some(dir) = to.parent() {
                std::fs::create_dir_all(dir)?;
            }
            crate::saver::write_atomic(&to, body.as_bytes())?;
            // Copied: the copy names each doc, the message too.
            made.push(to);
            out.push(name.clone());
        }
        let target = std::fs::canonicalize(p).unwrap_or_else(|_| p.clone());
        crate::saver::write_atomic(&target, done.kept.as_bytes())?;
    }
    Ok(out)
}

/// The Markdown files already in folder `docs`, as `docs/<name>`.
fn docs_there(docs: &std::path::Path) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(docs) else {
        return Vec::new();
    };
    entries
        .flatten()
        // Owned: the names the split must not write over, a few.
        .map(|e| format!("docs/{}", e.file_name().to_string_lossy()))
        .collect()
}
