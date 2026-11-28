//! One import: a source's conversations with something new, a few at once on blocking threads,
//! each from where it stopped; its progress told four times a second at most; how it ended.

use std::collections::{HashMap, VecDeque};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::time::{Duration, SystemTime};

use parking_lot::Mutex;

use super::detect::{self, Unit};
use super::job::{emit, known};
use super::logs::{self, LineMap};
use super::map::{About, Msg, note};
use super::write::{Known, Writer, busy};
use super::{
    Chosen, Origin, Outcome, Problem, What, antigravity, claude_code, codex, export, jsonl, zip,
};
use crate::Inner;

/// Sessions imported at once.
const AT_ONCE: usize = 3;
/// How often progress is told.
const TICK: Duration = Duration::from_millis(250);

/// What one import does, as it goes.
#[derive(Default)]
struct Progress {
    done: AtomicUsize,
    total: AtomicUsize,
    records: AtomicU64,
    created: Mutex<Vec<String>>,
    updated: AtomicUsize,
    /// A conversation was made or changed since the list was last told.
    listed: AtomicBool,
    problem: Mutex<Option<Problem>>,
}

/// What every session of one import shares.
struct Ctx {
    inner: Arc<Inner>,
    tools: bool,
    known: HashMap<String, Known>,
    /// Codex's threads' names, Antigravity's titles (`detect::names`).
    names: HashMap<String, String>,
    stop: Arc<AtomicBool>,
    progress: Progress,
}

impl Ctx {
    fn stopped(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }

    /// A conversation's import ended: counted, and remembered empty if nothing of it was.
    fn ended(&self, key: &str, len: u64, w: &Writer, result: Result<(), Problem>) {
        let p = &self.progress;
        let failed = result.is_err();
        if let Err(problem) = result {
            self.failed(key, problem);
        }
        match w.id() {
            Some(id) if w.created => p.created.lock().push(id.to_string()),
            Some(_) if w.updated => {
                p.updated.fetch_add(1, Ordering::Relaxed);
            }
            Some(_) => {}
            None if !self.stopped() && !failed => {
                self.inner.import.found_empty(key, len);
            }
            None => {}
        }
        p.listed.store(true, Ordering::Relaxed);
        p.done.fetch_add(1, Ordering::Relaxed);
    }

    /// Why a conversation could not be imported now: told, unless another process holds it (it
    /// comes with the next import, on its own).
    fn failed(&self, key: &str, problem: Problem) {
        if problem == busy() {
            tracing::info!("import {key}: open in another process; imported next time");
            return;
        }
        tracing::warn!("import {key}: {problem:?}");
        self.progress.problem.lock().get_or_insert(problem);
    }

    /// A step of a conversation, logged.
    fn write(&self, w: &mut Writer, msgs: Vec<Msg>, at: u64, about: &About) -> Result<(), Problem> {
        let records: Vec<_> = msgs.iter().flat_map(Msg::records).collect();
        let before = w.records;
        w.write(records, at, about)?;
        self.progress
            .records
            .fetch_add(w.records - before, Ordering::Relaxed);
        Ok(())
    }
}

/// Runs one import to its end (or its stop); tells its progress meanwhile.
pub(super) async fn one(inner: &Arc<Inner>, what: &What) -> Outcome {
    let tools = inner.import.tools();
    let home = inner.import.home.read().clone();
    let ctx = Arc::new(Ctx {
        inner: inner.clone(),
        tools,
        known: known(inner),
        names: match what {
            What::Local(origin) => detect::names(&home, [*origin]),
            What::File(_) => detect::names(&home, [Origin::Codex]),
            What::Chosen(c) => detect::names(&home, c.iter().map(|c| c.origin)),
        },
        stop: inner.import.stop_flag(),
        progress: Progress::default(),
    });
    let work = {
        let (ctx, what, home) = (ctx.clone(), what.clone(), home.clone());
        async move {
            match what {
                What::Local(origin) => local(&ctx, &home, origin).await,
                What::File(path) => {
                    let c = ctx.clone();
                    tokio::task::spawn_blocking(move || file(&c, &path))
                        .await
                        .unwrap_or_else(|e| Err(Problem::Unreadable(e.to_string())))
                }
                What::Chosen(chosen) => picked(&ctx, chosen).await,
            }
        }
    };
    tokio::pin!(work);
    let mut tick = tokio::time::interval(TICK);
    let result = loop {
        tokio::select! {
            r = &mut work => break r,
            _ = tick.tick() => tell(&ctx),
        }
    };
    tell(&ctx);
    let p = &ctx.progress;
    let problem = result.err().or_else(|| p.problem.lock().take());
    Outcome {
        what: what.clone(),
        created: std::mem::take(&mut *p.created.lock()),
        updated: p.updated.load(Ordering::Relaxed),
        messages: p.records.load(Ordering::Relaxed),
        stopped: ctx.stopped(),
        problem,
    }
}

/// Progress, to the window.
fn tell(ctx: &Ctx) {
    let inner = &ctx.inner;
    let p = &ctx.progress;
    inner.import.progress(
        p.done.load(Ordering::Relaxed),
        p.total.load(Ordering::Relaxed),
        p.records.load(Ordering::Relaxed),
    );
    if p.listed.swap(false, Ordering::Relaxed) {
        inner.emit_conversations();
    }
    emit(inner);
}

/// A local source: its sessions with something new, a few at once.
async fn local(ctx: &Arc<Ctx>, home: &Path, origin: Origin) -> Result<(), Problem> {
    let units = {
        let (inner, home, ctx2) = (ctx.inner.clone(), home.to_path_buf(), ctx.clone());
        tokio::task::spawn_blocking(move || {
            let empty = inner.import.empty();
            let knows = |k: &str| ctx2.known.contains_key(k) || empty.contains_key(k);
            let units = inner
                .import
                .measuring(|m| detect::units(&home, origin, m, &knows));
            units
                .into_iter()
                .filter(|u| !detect::done(u, &ctx2.known, &empty))
                .collect::<VecDeque<Unit>>()
        })
        .await
        .map_err(|e| Problem::Unreadable(e.to_string()))?
    };
    ctx.progress.total.store(units.len(), Ordering::Relaxed);
    sessions(ctx, units).await;
    Ok(())
}

/// Sessions of this computer, a few at once.
async fn sessions(ctx: &Arc<Ctx>, mut units: VecDeque<Unit>) {
    let mut set = tokio::task::JoinSet::new();
    loop {
        while set.len() < AT_ONCE && !ctx.stopped() {
            let Some(u) = units.pop_front() else { break };
            let c = ctx.clone();
            set.spawn_blocking(move || session(&c, &u));
        }
        if set.join_next().await.is_none() {
            return;
        }
    }
}

/// Conversations picked in the list: the sessions among them with something new, a few at once,
/// then the chats of each export they are in, that export read once.
async fn picked(ctx: &Arc<Ctx>, chosen: Vec<Chosen>) -> Result<(), Problem> {
    ctx.progress.total.store(chosen.len(), Ordering::Relaxed);
    let (sessions_picked, chats): (Vec<Chosen>, Vec<Chosen>) = chosen
        .into_iter()
        .partition(|c| !matches!(c.origin, Origin::ChatGpt | Origin::Claude));
    let units = {
        // Shared with the blocking thread that measures the picked sessions.
        let c = Arc::clone(ctx);
        tokio::task::spawn_blocking(move || {
            let empty = c.inner.import.empty();
            // Allocated: the picked sessions with something new, a few.
            let mut units = VecDeque::new();
            for pick in sessions_picked {
                match unit_of(&pick) {
                    Some(u) if !detect::done(&u, &c.known, &empty) => units.push_back(u),
                    // Nothing new, or in the trash (left out, as by every import).
                    Some(_) => {
                        c.progress.done.fetch_add(1, Ordering::Relaxed);
                    }
                    None => {
                        let gone = Problem::Unreadable(pick.path.display().to_string());
                        c.failed(&pick.key, gone);
                        c.progress.done.fetch_add(1, Ordering::Relaxed);
                    }
                }
            }
            units
        })
        .await
        .map_err(|e| Problem::Unreadable(e.to_string()))?
    };
    sessions(ctx, units).await;
    if chats.is_empty() || ctx.stopped() {
        return Ok(());
    }
    // Shared with the blocking thread that reads the exports.
    let c = Arc::clone(ctx);
    tokio::task::spawn_blocking(move || {
        // Allocated: each export once, borrowed from the picks.
        let mut files: Vec<&Path> = chats.iter().map(|c| c.path.as_path()).collect();
        files.sort();
        files.dedup();
        for path in files {
            // Allocated: the keys picked in this export, borrowed, a few.
            let keys: std::collections::HashSet<&str> = chats
                .iter()
                .filter(|p| p.path == path)
                .map(|p| p.key.as_str())
                .collect();
            let read = export::read(path, c.tools, &mut |chat| {
                if c.stopped() {
                    return Ok(false);
                }
                if keys.contains(chat.origin.key(&chat.id).as_str()) {
                    chat_into(&c, chat);
                }
                Ok(true)
            });
            if let Err(p) = read {
                c.failed(&path.display().to_string(), p);
            }
        }
    })
    .await
    .map_err(|e| Problem::Unreadable(e.to_string()))
}

/// A picked session's unit as it is now (its length measured again: it may have grown).
fn unit_of(pick: &Chosen) -> Option<Unit> {
    let len = match pick.origin {
        Origin::Jsonl => jsonl::count(&pick.path),
        Origin::Antigravity => antigravity::len(&pick.path).ok()?,
        _ => logs::text_len(&pick.path).ok()?,
    };
    Some(Unit {
        origin: pick.origin,
        // Copied: the unit outlives the pick it comes from (a key and a path).
        key: pick.key.clone(),
        path: pick.path.clone(),
        len,
        modified: std::time::SystemTime::UNIX_EPOCH,
    })
}

/// One session (or JSONL memory) of this computer, from where it stopped.
fn session(ctx: &Ctx, u: &Unit) {
    let mut w = match Writer::new(&ctx.inner, u.origin, u.key.clone(), ctx.known.get(&u.key)) {
        Ok(w) => w,
        Err(p) => {
            ctx.failed(&u.key, p);
            ctx.progress.done.fetch_add(1, Ordering::Relaxed);
            return;
        }
    };
    let (result, len) = match u.origin {
        Origin::Jsonl => (memory(ctx, &mut w, &u.path), u.len),
        // Remembered as holding nothing (if it does) only as far as it was read: a step still
        // being made before its first message is finished in place, and is read then.
        Origin::Antigravity => match steps(ctx, &mut w, &u.path) {
            Ok(reached) => (Ok(()), reached),
            Err(p) => (Err(p), u.len),
        },
        origin => (log(ctx, &mut w, &u.path, origin), u.len),
    };
    ctx.ended(&u.key, len, &w, result);
}

/// What logs each step of a conversation read, opened by the note the first time.
fn logging<'a>(
    ctx: &'a Ctx,
    w: &'a mut Writer<'_>,
    origin: Origin,
) -> impl FnMut(Vec<Msg>, u64, &About) -> Result<bool, Problem> + 'a {
    let mut noted = w.from() > 0;
    move |mut msgs: Vec<Msg>, at: u64, about: &About| {
        if !noted && let Some(first) = msgs.first() {
            msgs.insert(0, note(origin, about, first.date));
            noted = true;
        }
        ctx.write(w, msgs, at, about)?;
        Ok(true)
    }
}

/// An Antigravity conversation, read from where its conversation stopped; answers how far.
fn steps(ctx: &Ctx, w: &mut Writer, path: &Path) -> Result<u64, Problem> {
    // A step without a date is of the conversation's last change, as its list's row says.
    let since = super::glance::millis(antigravity::stamp(path).1);
    let id = path.file_stem().and_then(|s| s.to_str()).unwrap_or("");
    let title = ctx.names.get(id).map(String::as_str);
    let mut map = antigravity::Steps::new(ctx.tools, since, title);
    let (from, now, stopped) = (w.from(), SystemTime::now(), || ctx.stopped());
    let reached = antigravity::read(
        path,
        from,
        &mut map,
        now,
        &stopped,
        &mut logging(ctx, w, Origin::Antigravity),
    )?;
    w.finish(map.about())?;
    // Antigravity started writing it while it was read alone: like a conversation another
    // process holds, it comes with the next import.
    reached.ok_or_else(busy)
}

/// A log, read from where its conversation stopped.
fn log(ctx: &Ctx, w: &mut Writer, path: &Path, origin: Origin) -> Result<(), Problem> {
    let since = std::fs::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_millis() as i64);
    let from = w.from();
    let stopped = || ctx.stopped();
    let mut map: Box<dyn LineMap> = match origin {
        Origin::Codex => {
            let id = codex::session_id(path).unwrap_or_default();
            Box::new(codex::Codex::new(
                ctx.tools,
                since,
                ctx.names.get(&id).map(String::as_str),
            ))
        }
        _ => Box::new(claude_code::ClaudeCode::new(ctx.tools, since)),
    };
    logs::read(
        path,
        from,
        map.as_mut(),
        &stopped,
        &mut logging(ctx, w, origin),
    )?;
    w.finish(map.about())
}

/// A JSONL memory: its messages from where they stopped, then (the first time) its tree and its
/// views.
fn memory(ctx: &Ctx, w: &mut Writer, dir: &Path) -> Result<(), Problem> {
    let mut about = jsonl::about(dir);
    // Its tree comes once its messages are in: nobody opens it in between.
    w.hold();
    let stopped = || ctx.stopped();
    let records = jsonl::messages(dir, w.from(), &stopped, &mut |recs, at| {
        for r in &recs {
            about.first = Some(about.first.map_or(r.date, |d| d.min(r.date)));
            about.last = Some(about.last.map_or(r.date, |d| d.max(r.date)));
        }
        let before = w.records;
        w.write(recs, at, &about)?;
        ctx.progress
            .records
            .fetch_add(w.records - before, Ordering::Relaxed);
        Ok(true)
    })?;
    if ctx.stopped() {
        return w.finish(&about);
    }
    let views = jsonl::views(dir, records);
    let nodes = |each: &mut dyn FnMut(Vec<alpaa_memory::store::NodeRecord>)| {
        jsonl::nodes(dir, records, each)
    };
    w.finish_memory(&about, records, &nodes, views)
}

/// A file the user picked: an export, or one session's log.
fn file(ctx: &Arc<Ctx>, path: &Path) -> Result<(), Problem> {
    if !path.is_file() {
        return Err(Problem::Unreadable(path.display().to_string()));
    }
    if detect::is_log(path) {
        return one_log(ctx, path);
    }
    let json = path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("json"));
    if !zip::is_zip(path) && !json {
        return Err(Problem::NotExport);
    }
    export::read(path, ctx.tools, &mut |chat| {
        if ctx.stopped() {
            return Ok(false);
        }
        chat_into(ctx, chat);
        Ok(true)
    })
    .map(|_| ())
}

/// One chat of an export, from where its import stopped. A chat's progress is the date of its
/// last message imported: what is dated after it is new (a chat continued, a reply asked again),
/// whatever the tool steps option was.
fn chat_into(ctx: &Ctx, chat: export::Chat) {
    let key = chat.origin.key(&chat.id);
    let date = |m: &Msg| u64::try_from(m.date).unwrap_or(0);
    let last = chat.msgs.iter().map(date).max().unwrap_or(0);
    let known = ctx.known.get(&key);
    // In the trash: the user left it out. Imported up to its last message: nothing new.
    if known.is_some_and(|k| k.trashed || k.src.at >= last) {
        ctx.progress.done.fetch_add(1, Ordering::Relaxed);
        return;
    }
    let mut w = match Writer::new(&ctx.inner, chat.origin, key.clone(), known) {
        Ok(w) => w,
        Err(p) => {
            ctx.failed(&key, p);
            ctx.progress.done.fetch_add(1, Ordering::Relaxed);
            return;
        }
    };
    let since = w.from();
    let mut fresh: Vec<Msg> = if since == 0 {
        chat.msgs
    } else {
        chat.msgs.into_iter().filter(|m| date(m) > since).collect()
    };
    if since == 0
        && let Some(first) = fresh.first()
    {
        let opening = note(chat.origin, &chat.about, first.date);
        fresh.insert(0, opening);
    }
    let result = if fresh.is_empty() {
        Ok(())
    } else {
        ctx.write(&mut w, fresh, last.max(since), &chat.about)
            .and_then(|()| w.finish(&chat.about))
    };
    ctx.ended(&key, last, &w, result);
}

/// One session's log the user picked (Claude Code's or Codex's, told by its first line).
fn one_log(ctx: &Arc<Ctx>, path: &Path) -> Result<(), Problem> {
    let unit = detect::log_unit(path)?;
    ctx.progress.total.store(1, Ordering::Relaxed);
    if !detect::done(&unit, &ctx.known, &HashMap::new()) {
        session(ctx, &unit);
    } else {
        ctx.progress.done.fetch_add(1, Ordering::Relaxed);
    }
    Ok(())
}
