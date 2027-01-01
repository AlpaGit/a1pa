//! Commands an agent leaves running (docs/CONNECTORS.md §6.15): the same way for every agent, a
//! CLI's or a1pa's own loop, by two tools (`prompt`). Each command has a keeper of its own
//! (`keeper`), a process apart from a1pa: it goes on when the turn, the CLI or a1pa itself ends.
//!
//! The conversation's meta says what it left running (`Meta::background`), on the disk before it
//! starts, and that it ended in the same write as the report that says so (`Meta::mail`): whatever
//! stops in between, the next a1pa finds each command again, goes on showing it, and reports each
//! end once. A thread per command waits for its keeper's lock; nothing looks again and again.
//!
//! On the disk, a folder per command (`<data>/background/<id>`): its log, 12 MiB at most
//! (`keeper`). The logs of a conversation's last `KEPT` commands stay; they leave with it.

use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock, Weak};
use std::time::{Duration, Instant};

use alpaa_core::{BoxFuture, JobControl};
use serde::{Deserialize, Serialize};

use crate::Inner;
use crate::conversations::{Meta, now_ms};

mod follow;
pub mod keeper;
mod owners;
pub mod prompt;
mod stop;
#[cfg(test)]
mod tests;

use keeper::{End, Spec};
use owners::owner;
pub(crate) use stop::Stopped;
use stop::end_now;

/// The source these commands are told to the background work under (`jobs`): no CLI's process
/// number, which counts up from 1, nor the user's commands' (`bang::SOURCE`).
pub(crate) const SOURCE: u64 = u64::MAX - 1;
/// How many ended commands of a conversation keep their log.
const KEPT: usize = 20;
/// How long a keeper is given to say it is ready, on a machine at its limit.
const START: Duration = Duration::from_secs(20);
/// The end of a log the interfaces show.
const SHOWN: u64 = 8 << 10;
/// The command as its meta keeps it, in characters: enough to know it again.
const COMMAND: usize = 300;

/// One command, as its conversation keeps it.
// Clone: the meta it is part of is cloned.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Run {
    /// Its folder's name, and how its agent names it.
    pub id: String,
    /// A few words naming it.
    pub what: String,
    /// The command, its start alone when it is long.
    pub command: String,
    /// When it started (ms since the epoch).
    pub since: i64,
    /// A line it was asked to tell of is still to come.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub watched: bool,
    /// The user or an agent stopped it: its end is not reported.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub stopped: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ended: Option<Ended>,
}

/// How it ended. Copied: a few plain values.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ended {
    pub at: i64,
    /// None: by a signal, or cut.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<i32>,
    /// Its keeper went before it: with the machine, or ended from outside.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub cut: bool,
    /// Windows it opened on the private desktop stay: they are still the conversation's.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub windows: bool,
}

/// The commands as this version reads them: one of another shape is left out (logged), and the
/// rest of the meta still reads.
pub(crate) fn lenient<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<Run>, D::Error> {
    let serde_json::Value::Array(list) = serde_json::Value::deserialize(d)? else {
        tracing::warn!("the background commands of a conversation do not read: no list");
        return Ok(Vec::new());
    };
    // Owned: the meta keeps them.
    Ok(list
        .into_iter()
        .filter_map(|v| {
            serde_json::from_value(v)
                .inspect_err(|e| tracing::warn!("a background command does not read: {e}"))
                .ok()
        })
        .collect())
}

/// Whether `m` has a command running.
pub(crate) fn runs(m: &Meta) -> bool {
    m.background.iter().any(|r| r.ended.is_none())
}

/// How this program starts a keeper: the program and its first arguments, the command's folder
/// after them.
type Keeper = fn() -> io::Result<(PathBuf, Vec<&'static str>)>;
static KEEPER: OnceLock<Keeper> = OnceLock::new();

/// Called early by a binary that runs `keeper::main` when started with `keeper::ARG`.
pub fn serve() {
    // This binary, where it is now (`versions`): an install may have renamed it aside.
    serve_with(|| Ok((crate::versions::own_exe()?, vec![keeper::ARG])));
}

fn serve_with(how: Keeper) {
    let _ = KEEPER.set(how);
}

/// What an agent asks to run.
pub(crate) struct Asked {
    pub command: String,
    pub what: String,
    pub dir: PathBuf,
    /// The words of the lines to tell of (`keeper::Spec::tell`).
    pub tell: Vec<String>,
}

/// How the interfaces act on a conversation's commands. The engine it names may be gone.
struct Control(Weak<Inner>);

impl JobControl for Control {
    fn stop(&self, id: &str) {
        if let Some(inner) = self.0.upgrade() {
            // Owned: the thread outlives the borrow. It reads the process list.
            let id = id.to_string();
            std::thread::spawn(move || inner.stop_run(&id));
        }
    }

    fn output(&self, id: &str) -> BoxFuture<'static, Option<String>> {
        let dir = self.0.upgrade().map(|inner| inner.run_dir(id));
        Box::pin(async move {
            let dir = dir?;
            tokio::task::spawn_blocking(move || tail(&dir, SHOWN).ok())
                .await
                .ok()?
        })
    }
}

/// The last `most` bytes of the output of folder `dir`, from a whole line on, as text to read.
fn tail(dir: &Path, most: u64) -> io::Result<String> {
    // Allocated: the end of the output, once per read.
    let mut bytes = Vec::new();
    let mut cut = false;
    let mut add = |name: &str, most: u64| -> io::Result<u64> {
        let mut file = std::fs::File::open(dir.join(name))?;
        let len = file.metadata()?.len();
        let from = len.saturating_sub(most);
        cut |= from > 0;
        file.seek(SeekFrom::Start(from))?;
        file.take(most).read_to_end(&mut bytes)?;
        Ok(len - from)
    };
    // The log has just turned: its last lines are in the piece before.
    let len = std::fs::metadata(dir.join(keeper::LOG))?.len();
    if len < most && (add(keeper::BEFORE, most - len).is_err()) {
        let _ = add(keeper::FIRST, most - len);
    }
    add(keeper::LOG, most)?;
    let text = String::from_utf8_lossy(&bytes);
    let text = match cut {
        true => text.split_once('\n').map_or(&*text, |(_, rest)| rest),
        false => &*text,
    };
    Ok(alpaa_connectors::plain_output(text))
}

fn read<T: serde::de::DeserializeOwned>(dir: &Path, name: &str) -> Option<T> {
    serde_json::from_slice(&std::fs::read(dir.join(name)).ok()?).ok()
}

impl Inner {
    pub(crate) fn run_dir(&self, id: &str) -> PathBuf {
        self.paths.data.join("background").join(id)
    }

    /// Changes command `id`, wherever its conversation went meanwhile (a branch takes it): that
    /// conversation.
    fn update_run(&self, id: &str, change: impl FnOnce(&mut Meta, usize)) -> Option<String> {
        let mut convs = self.convs.lock();
        // Owned: the list is written below.
        let chat = owner(convs.iter(), id)?.id.clone();
        convs.update(&chat, |m| {
            if let Some(k) = m.background.iter().position(|r| r.id == id) {
                change(m, k);
            }
        });
        Some(chat)
    }

    /// Conversation `chat`'s meta as it stands, on the disk. The error: the disk does not hold it.
    fn saved(&self, chat: &str) -> io::Result<()> {
        let meta = {
            let convs = self.convs.lock();
            if !convs.is_written(chat) {
                return Err(io::Error::other("its file does not read"));
            }
            convs.dir(chat).join("meta.json")
        };
        self.saver.flush_path(&meta)
    }

    /// Whether conversation `id` takes the two tools: one that began with them, or took them since
    /// (`offer_late`).
    pub(crate) fn runs_offered(&self, id: &str) -> bool {
        let since = crate::conversations::BACKGROUND_TOOLS;
        self.late_offered(id, since)
            || self
                .convs
                .lock()
                .get(id)
                .is_some_and(|m| m.background_tools)
    }

    /// Starts what the agent of conversation `chat` asks: the command, running. The error, for
    /// the agent: why it does not run. On a thread that may wait.
    pub(crate) fn keep_running(self: &Arc<Self>, chat: &str, asked: Asked) -> Result<Run, String> {
        let Some(how) = KEEPER.get() else {
            return Err("this a1pa keeps no background command".into());
        };
        let said = |e: io::Error| e.to_string();
        let (program, args) = how().map_err(said)?;
        let root = self.paths.data.join("background");
        std::fs::create_dir_all(&root).map_err(said)?;
        let since = now_ms();
        let (id, dir) = folder(&root, since).map_err(said)?;
        let run = Run {
            // Cloned: the run is the meta's, a copy goes back to the caller.
            id: id.clone(),
            what: asked.what,
            command: clipped(&asked.command, COMMAND),
            since,
            watched: !asked.tell.is_empty(),
            stopped: false,
            ended: None,
        };
        let spec = self.spec(chat, asked.command, asked.dir, asked.tell, &dir);
        // Known before it runs: an a1pa that stops here finds it again.
        let known = self
            .convs
            .lock()
            .update(chat, |m| m.background.push(run.clone()))
            .is_some();
        let started = match known {
            false => Err("this chat is gone".into()),
            true => self
                .saved(chat)
                .map_err(|e| io::Error::other(format!("this chat could not be saved: {e}")))
                .and(spec)
                .and_then(|spec| {
                    keeper::place(&dir, keeper::SPEC, &spec)?;
                    let desktop = spec.desktop;
                    // Borrowed: the folder's name after the program's own arguments.
                    let folder = dir.to_string_lossy();
                    let mut args: Vec<&str> = args;
                    args.push(&folder);
                    alpaa_connectors::start_apart(&program, &args, &root, desktop.as_deref())
                })
                .map_err(said)
                .and_then(|keeper| ready(&dir, keeper)),
        };
        let keeper = match started {
            Ok(keeper) => keeper,
            Err(why) => {
                self.update_run(&id, |m, k| {
                    m.background.remove(k);
                });
                remove(&dir);
                return Err(why);
            }
        };
        self.follow(chat, &run, Some(keeper));
        // Stopped, or its conversation gone, while it started: nothing could end it then.
        let goes_on = |m: &Meta| m.background.iter().any(|r| r.id == id && !r.stopped);
        if !self.convs.lock().iter().any(goes_on) {
            end_now(&dir);
        }
        self.tell_runs(chat);
        Ok(run)
    }

    /// What the keeper reads, the line in a file of its own for a shell that reads one.
    fn spec(
        &self,
        chat: &str,
        line: String,
        dir: PathBuf,
        tell: Vec<String>,
        folder: &Path,
    ) -> io::Result<Spec> {
        let shell = crate::bang::shell(self);
        let script = match &shell {
            crate::bang::Interpreter::Posix(_) => {
                let file = folder.join("run.sh");
                std::fs::write(&file, &line)?;
                Some(file)
            }
            _ => None,
        };
        let work = self.work_of(chat);
        // Allocated: a few variables, once per command. One that is not Unicode is left out.
        let env = alpaa_connectors::login_env()
            .iter()
            .cloned()
            .chain(alpaa_connectors::a1pa_env(work.as_ref()))
            .chain(alpaa_connectors::deep_env(&dir))
            .filter_map(|(k, v)| Some((k.into_string().ok()?, v.into_string().ok()?)))
            .collect();
        Ok(Spec {
            shell,
            line,
            script,
            dir,
            env,
            tell,
            desktop: match self.config.read().apps_on_desktop() {
                true => None,
                false => alpaa_connectors::bench::desktop(),
            },
        })
    }
}

/// A folder of its own for a command started at `since`, and its name: short, its agent writes it.
fn folder(root: &Path, since: i64) -> io::Result<(String, PathBuf)> {
    let mut n = since & 0xff_ffff;
    loop {
        // Allocated: once per command, or a few when two start at once.
        let id = format!("b{n:x}");
        let dir = root.join(&id);
        match std::fs::create_dir(&dir) {
            Ok(()) => return Ok((id, dir)),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => n += 1,
            Err(e) => return Err(e),
        }
    }
}

/// Waits for `keeper` to say that its command runs: a few milliseconds.
fn ready(
    dir: &Path,
    mut keeper: alpaa_connectors::Apart,
) -> Result<alpaa_connectors::Apart, String> {
    let start = Instant::now();
    loop {
        // Asked first: what an ended keeper wrote is all there.
        let gone = keeper.ended();
        if dir.join(keeper::READY).exists() {
            return Ok(keeper);
        }
        if gone {
            let end: Option<End> = read(dir, keeper::END);
            return Err(end
                .and_then(|e| e.failed)
                .unwrap_or_else(|| "its keeper stopped".into()));
        }
        if start.elapsed() > START {
            // The command goes with it, if it began at last.
            keeper.kill();
            keeper.reap();
            return Err("it took too long to start".into());
        }
        std::thread::sleep(Duration::from_millis(3));
    }
}

/// A folder that does not go now (a program still reads the log) goes at a later start.
fn remove(dir: &Path) {
    if let Err(e) = std::fs::remove_dir_all(dir)
        && e.kind() != io::ErrorKind::NotFound
    {
        tracing::debug!("{}: stays for now: {e}", dir.display());
    }
}

/// `text` on one line, `most` characters at most.
fn clipped(text: &str, most: usize) -> String {
    let mut chars = text.trim().chars();
    // Allocated: a short line, once per command.
    let mut out: String = chars
        .by_ref()
        .take(most)
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    if chars.next().is_some() {
        out.push('…');
    }
    out
}
