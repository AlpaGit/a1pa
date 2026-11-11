//! The worker as the dictation's ear: started at the first request, started again after it
//! stopped, ended when the model is let go. A request that takes far longer than it can
//! (a worker stuck, a machine out of memory and thrashing) ends the worker, and so does a
//! transcription the user abandons; the next request starts another.

use std::collections::VecDeque;
use std::io::{self, BufRead, BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use parking_lot::{Condvar, Mutex};

use super::super::mic::RATE;
use super::super::run::{self, Ask, Ear, Fault};
use super::{ARG, CPU, DONE, FAILED, HEAR, Hear, LOAD, TEXT, path_bytes, read, write};

/// Whether a load that fails may succeed on the processor alone: only where the build has a
/// graphics backend.
const GRAPHICS: bool = cfg!(target_os = "macos");

/// The longest piece of a recording asked at once: a long recording goes in pieces cut at its
/// quiet moments, so that one request stays a few tens of megabytes at most.
const PIECE: Duration = Duration::from_secs(10 * 60);

/// The abandoned dictations remembered at most.
const ABANDONED: usize = 16;

/// The lines of its error output a worker keeps for the logs (an abort's own words).
const SAID_LINES: usize = 20;

/// A running worker, as its client holds it.
pub struct Proc {
    pub to: Box<dyn Write + Send>,
    pub from: Box<dyn Read + Send>,
    /// Ends it at once, from any thread, without waiting: a request that hangs then reads the
    /// end of its pipe.
    pub kill: Arc<dyn Fn() + Send + Sync>,
    /// Ends it and waits until it is gone (its memory and its files let go).
    pub end: Box<dyn FnOnce() + Send>,
    /// The last lines it wrote on its error output.
    pub said: Arc<Mutex<VecDeque<String>>>,
}

/// Starts a worker: on the processor alone when told.
pub type Start = Box<dyn Fn(bool) -> io::Result<Proc> + Send + Sync>;

/// How long a request may take before the worker is taken for stuck.
pub struct Patience {
    /// A model's load (a large file from a slow disk).
    pub load: Duration,
    /// A transcription, besides its sound's own length, which counts `per_second` each second.
    pub hear: Duration,
    pub per_second: Duration,
}

impl Default for Patience {
    fn default() -> Patience {
        Patience {
            load: Duration::from_secs(180),
            hear: Duration::from_secs(120),
            per_second: Duration::from_secs(3),
        }
    }
}

pub struct Worker {
    start: Start,
    held: Mutex<Held>,
    /// The model to let go, asked while a request ran: done once it is answered.
    let_go: Mutex<Option<Option<PathBuf>>>,
    /// Ends the worker that runs now, from outside the request that holds it.
    killer: Mutex<Option<Arc<dyn Fn() + Send + Sync>>>,
    /// The dictation whose words are being heard now, if any (its ticket).
    hearing: Mutex<Option<u64>>,
    /// The dictations the user abandoned: none of their pieces is asked any more.
    abandoned: Mutex<Vec<u64>>,
    /// A worker that tried a graphics device failed, and one on the processor alone loaded:
    /// the processor alone from now on.
    cpu: AtomicBool,
    /// The build has a graphics backend: a load that stops is tried once more without it.
    pub(super) graphics: bool,
    /// The model whose load stopped its worker: a transcription with it is not asked twice.
    load_stopped: Mutex<Option<PathBuf>>,
    pub(super) patience: Patience,
}

#[derive(Default)]
struct Held {
    proc: Option<Proc>,
    /// The model the worker was last asked for.
    file: Option<PathBuf>,
    /// Set when the worker was ended from outside (a request too long, an abandon): it is not
    /// asked again, even if it answered meanwhile.
    killed: Arc<AtomicBool>,
}

impl Held {
    fn end(&mut self, killer: &Mutex<Option<Arc<dyn Fn() + Send + Sync>>>) {
        self.file = None;
        *killer.lock() = None;
        if let Some(p) = self.proc.take() {
            (p.end)();
        }
    }
}

/// Why a request got no answer: the worker stopped (`ours`: ended by the client itself, too
/// long or abandoned), or something else went wrong.
struct NoAnswer {
    fault: Fault,
    ours: bool,
}

impl From<NoAnswer> for Fault {
    fn from(n: NoAnswer) -> Fault {
        n.fault
    }
}

/// Signals the end of a request to the watch that kills a stuck worker.
#[derive(Default)]
struct Done {
    done: Mutex<bool>,
    told: Condvar,
}

impl Worker {
    pub fn new(start: Start) -> Worker {
        Worker {
            start,
            held: Mutex::new(Held::default()),
            let_go: Mutex::new(None),
            killer: Mutex::new(None),
            hearing: Mutex::new(None),
            abandoned: Mutex::new(Vec::new()),
            cpu: AtomicBool::new(false),
            graphics: GRAPHICS,
            load_stopped: Mutex::new(None),
            patience: Patience::default(),
        }
    }

    /// The worker of this machine: a1pa's own binary, run with `ARG`, its warnings in `data`.
    pub fn machine(data: &Path) -> Worker {
        // Owned: each start passes the folder.
        let data = data.to_path_buf();
        Worker::new(Box::new(move |cpu| spawn(&data, cpu)))
    }

    /// Asks the worker (started if it is not) and reads its answer, within `patience`; a
    /// worker that stops on the way, or takes too long, is ended, and the next request starts
    /// another.
    fn ask(
        &self,
        file: &Path,
        tag: u8,
        body: &[u8],
        patience: Duration,
        ticket: Option<u64>,
    ) -> Result<(u8, Vec<u8>), NoAnswer> {
        // A dictation wants this model: a wish to let it go, made before, is stale.
        *self.let_go.lock() = None;
        let answer = {
            let mut held = self.held.lock();
            // Ended from outside since its last answer: never asked again.
            if held.killed.load(Ordering::SeqCst) {
                held.end(&self.killer);
            }
            if held.proc.is_none() {
                match (self.start)(self.cpu.load(Ordering::SeqCst)) {
                    Ok(p) => {
                        // Shared: the flag set by whoever ends this worker from outside.
                        let killed = Arc::new(AtomicBool::new(false));
                        let (flag, kill) = (Arc::clone(&killed), Arc::clone(&p.kill));
                        // Shared with whoever ends the worker from outside the request.
                        *self.killer.lock() = Some(Arc::new(move || {
                            flag.store(true, Ordering::SeqCst);
                            kill();
                        }));
                        held.killed = killed;
                        held.proc = Some(p);
                    }
                    Err(e) => {
                        tracing::warn!("dictation: the worker did not start: {e}");
                        return Err(NoAnswer {
                            // Owned: the system's words, said under the composer.
                            fault: Fault::Unstarted(e.to_string()),
                            ours: false,
                        });
                    }
                }
            }
            {
                // Under the lock an abandon takes: either it sees this request hearing and ends
                // its worker, or this request sees the dictation abandoned and asks nothing.
                let mut hearing = self.hearing.lock();
                if ticket.is_some_and(|t| self.abandoned(t)) {
                    return Err(NoAnswer {
                        fault: Fault::Stopped,
                        ours: true,
                    });
                }
                *hearing = ticket;
            }
            // Owned: the model the worker holds from now on.
            held.file = Some(file.to_path_buf());
            // Shared with the watch, which ends the worker if no answer comes in time.
            let kill = self.killer.lock().as_ref().map(Arc::clone);
            let answer = held.proc.as_mut().zip(kill).map(|(p, kill)| {
                // Shared with the watch, which says the request is answered.
                let done = Arc::new(Done::default());
                let watch = watch(Arc::clone(&done), kill, patience);
                let answer = (|| {
                    write(&mut p.to, tag, body)?;
                    p.to.flush()?;
                    read(&mut p.from)
                })();
                *done.done.lock() = true;
                done.told.notify_all();
                drop(watch);
                answer
            });
            *self.hearing.lock() = None;
            let ours = held.killed.load(Ordering::SeqCst);
            match answer {
                Some(Ok(Some((tag, body)))) if !ours && [DONE, TEXT, FAILED].contains(&tag) => {
                    Ok((tag, body))
                }
                // It stopped, it was ended, or it answered what it cannot have meant.
                _ => {
                    if let Some(p) = held.proc.as_ref().filter(|_| !ours) {
                        // Owned: its last lines, copied out of their lock for the log.
                        let said: Vec<String> = p.said.lock().iter().cloned().collect();
                        tracing::warn!("dictation: the worker stopped; it said: {said:?}");
                    }
                    held.end(&self.killer);
                    Err(NoAnswer {
                        fault: Fault::Stopped,
                        ours,
                    })
                }
            }
        };
        self.settle();
        answer
    }

    /// Lets a model go if one was asked meanwhile, unless a request runs (it will).
    fn settle(&self) {
        while self.let_go.lock().is_some() {
            let Some(mut held) = self.held.try_lock() else {
                return;
            };
            // Taken out first: the lock is not held while the worker ends.
            let asked = self.let_go.lock().take();
            if let Some(file) = asked
                && file.is_none_or(|f| held.file.as_deref() == Some(&f))
            {
                held.end(&self.killer);
            }
        }
    }

    fn load_on(&self, file: &Path) -> Result<(), NoAnswer> {
        match self.ask(file, LOAD, &path_bytes(file), self.patience.load, None)? {
            (DONE, _) => Ok(()),
            (_, why) => Err(NoAnswer {
                fault: said(why),
                ours: false,
            }),
        }
    }

    /// Whether dictation `ticket` was abandoned.
    fn abandoned(&self, ticket: u64) -> bool {
        self.abandoned.lock().contains(&ticket)
    }

    /// One piece of a recording heard. A worker that stops on it on its own, while the silences
    /// model was asked, is asked once more by a new one without it (what failed is not asked again
    /// as it was), unless this model's load already stopped a worker.
    fn piece(&self, file: &Path, pcm: &[f32], ask: &Ask<'_>) -> Result<String, Fault> {
        let wait = self.patience.hear + self.patience.per_second * (pcm.len() as u32 / RATE).max(1);
        let request = |ask: &Ask<'_>| {
            self.ask(
                file,
                HEAR,
                &Hear::encode(file, pcm, ask),
                wait,
                Some(ask.ticket),
            )
        };
        let answer = match request(ask) {
            Err(NoAnswer {
                fault: Fault::Stopped,
                ours: false,
            }) if ask.silence.is_some()
                && !self.abandoned(ask.ticket)
                && self.load_stopped.lock().as_deref() != Some(file) =>
            {
                request(&Ask {
                    silence: None,
                    ..*ask
                })?
            }
            answer => answer?,
        };
        match answer {
            // Owned: the text, given to the dictation.
            (TEXT, text) => Ok(String::from_utf8_lossy(&text).into_owned()),
            (_, why) => Err(said(why)),
        }
    }
}

/// Ends the worker through `kill` if `done` is not told within `patience`. The watch ends with
/// the request.
fn watch(
    done: Arc<Done>,
    kill: Arc<dyn Fn() + Send + Sync>,
    patience: Duration,
) -> Option<std::thread::JoinHandle<()>> {
    std::thread::Builder::new()
        // Owned: the thread's name, once per request.
        .name("a1pa-dictation-watch".into())
        .spawn(move || {
            let mut over = done.done.lock();
            let waited = done.told.wait_while_for(&mut over, |over| !*over, patience);
            if waited.timed_out() {
                tracing::warn!("dictation: the worker took too long, ended");
                kill();
            }
        })
        .ok()
}

fn said(why: Vec<u8>) -> Fault {
    if why.is_empty() {
        Fault::Stopped
    } else {
        // Owned: the engine's words, said under the composer.
        Fault::Said(String::from_utf8_lossy(&why).into_owned())
    }
}

impl Ear for Worker {
    fn load(&self, file: &Path) -> Result<(), Fault> {
        *self.load_stopped.lock() = None;
        let stopped = |n: &NoAnswer| n.fault == Fault::Stopped && !n.ours;
        match self.load_on(file) {
            // Only a worker that stopped on its own while it loaded: a model the engine refuses
            // is refused on the processor too, and one ended for taking too long is not to blame.
            Err(n) if stopped(&n) && self.graphics && !self.cpu.load(Ordering::SeqCst) => {
                tracing::warn!("dictation: loading again on the processor alone");
                self.cpu.store(true, Ordering::SeqCst);
                let done = self.load_on(file);
                if done.is_err() {
                    self.cpu.store(false, Ordering::SeqCst);
                }
                if done.as_ref().is_err_and(stopped) {
                    // Owned: kept to spare the transcription a second try.
                    *self.load_stopped.lock() = Some(file.to_path_buf());
                }
                done.map_err(Fault::from)
            }
            Err(n) if stopped(&n) => {
                // Owned: kept to spare the transcription a second try.
                *self.load_stopped.lock() = Some(file.to_path_buf());
                Err(Fault::Stopped)
            }
            done => done.map_err(Fault::from),
        }
    }

    fn hear(&self, file: &Path, pcm: &[f32], ask: &Ask<'_>) -> Result<String, Fault> {
        let most = PIECE.as_secs() as usize * RATE as usize;
        // Owned: the pieces' texts, joined once.
        let mut texts = Vec::new();
        let mut from = 0;
        let mut heard = Ok(());
        for end in run::cuts(pcm, most) {
            if self.abandoned(ask.ticket) {
                heard = Err(Fault::Stopped);
                break;
            }
            match self.piece(file, &pcm[from..end], ask) {
                Ok(text) if !text.trim().is_empty() => texts.push(text),
                Ok(_) => {}
                Err(fault) => {
                    heard = Err(fault);
                    break;
                }
            }
            from = end;
        }
        let abandoned = {
            let mut list = self.abandoned.lock();
            let was = list.contains(&ask.ticket);
            list.retain(|t| *t != ask.ticket);
            was
        };
        match heard {
            Err(fault) if abandoned || texts.is_empty() => Err(fault),
            // A piece failed after others were heard: what was heard is kept.
            Err(fault) => {
                tracing::warn!("dictation: a piece was not heard: {fault:?}");
                Ok(texts.join(" "))
            }
            Ok(()) => Ok(texts.join(" ")),
        }
    }

    fn unload(&self, file: Option<&Path>) {
        // Owned: kept until the request that runs is answered.
        *self.let_go.lock() = Some(file.map(Path::to_path_buf));
        self.settle();
    }

    fn interrupt(&self, ticket: u64) {
        // Only the worker hearing this dictation now ends; a request still to come sees it
        // abandoned (both under the lock a request takes to say whose words it hears).
        let hearing = {
            let now = self.hearing.lock();
            let mut list = self.abandoned.lock();
            list.push(ticket);
            // A few at most: one abandoned once its words were written is never looked at.
            if list.len() > ABANDONED {
                list.remove(0);
            }
            *now == Some(ticket)
        };
        // Shared out of its lock: the worker ends without it held.
        let kill = self.killer.lock().as_ref().map(Arc::clone);
        if hearing && let Some(kill) = kill {
            kill();
        }
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.held.get_mut().end(&self.killer);
    }
}

/// a1pa's own binary as the worker, below the app's priority, with no window, under the guard
/// the CLIs are under; its error output kept for the logs.
fn spawn(data: &Path, cpu: bool) -> io::Result<Proc> {
    use std::process::{Command, Stdio};
    // The binary as it runs, even renamed aside since (an install, a rollback): the worker
    // speaks this version's frames.
    let program = crate::versions::own_exe()?;
    let mut cmd = Command::new(program);
    cmd.arg(ARG);
    if cpu {
        cmd.arg(CPU);
    }
    cmd.arg(data)
        // An abort writes its words and no backtrace (on Linux it would start a debugger).
        .env("GGML_NO_BACKTRACE", "1")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // CREATE_NO_WINDOW: no console flashes for it; BELOW_NORMAL_PRIORITY_CLASS: the
        // window's thread goes first.
        cmd.creation_flags(0x0800_0000 | 0x0000_4000);
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        // A group of its own, which the guard kills when the app ends.
        cmd.process_group(0);
    }
    let mut child = cmd.spawn()?;
    alpaa_connectors::guard_process(&child);
    let (Some(to), Some(from), Some(err)) =
        (child.stdin.take(), child.stdout.take(), child.stderr.take())
    else {
        let _ = child.kill();
        let _ = child.wait();
        return Err(io::Error::other("the worker started without its pipes"));
    };
    // Shared with the thread that reads its error output.
    let said = Arc::new(Mutex::new(VecDeque::new()));
    let keep = Arc::clone(&said);
    let _ = std::thread::Builder::new()
        // Owned: the thread's name, once per worker.
        .name("a1pa-dictation-said".into())
        .spawn(move || {
            let mut err = BufReader::new(err);
            // Owned: one line's bytes, the buffer used again for each.
            let mut line = Vec::new();
            // Read to its end whatever it writes, words in any encoding included: a pipe left
            // unread would fill, and hold the worker.
            while err.read_until(b'\n', &mut line).is_ok_and(|n| n > 0) {
                let mut kept = keep.lock();
                if kept.len() == SAID_LINES {
                    kept.pop_front();
                }
                // Owned: the line kept for the logs, its bytes read as text.
                kept.push_back(String::from_utf8_lossy(line.trim_ascii_end()).into_owned());
                line.clear();
            }
        });
    // Shared by whoever ends it: the request that waits on it, or the end.
    let child = Arc::new(Mutex::new(child));
    let (killing, ending) = (Arc::clone(&child), child);
    // Boxed: the client holds any worker the same way (a process here, a thread in the tests).
    Ok(Proc {
        to: Box::new(BufWriter::new(to)),
        from: Box::new(BufReader::new(from)),
        kill: Arc::new(move || {
            let _ = killing.lock().kill();
        }),
        end: Box::new(move || {
            let mut child = ending.lock();
            let _ = child.kill();
            // Before it is reaped: its number may then go to another process.
            alpaa_connectors::release_process(&child);
            let _ = child.wait();
        }),
        said,
    })
}
