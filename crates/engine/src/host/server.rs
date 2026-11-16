//! The host's side: it answers knocks and serves clients (`hub` sends them what the engine
//! tells).
//!
//! A knock without the folder's token gets no answer at all. Each client's commands run in order
//! on its own thread, each one once (`Calls`); one that breaks is answered as such and the link
//! goes on; their answers follow the events they caused. A client's socket that takes no line
//! for `WRITE_WAIT` lets that client go: it joins again. When a client goes, a terminal that quit
//! may have left commands no host got (`outbox`): they are taken in.

use std::fs::File;
use std::io::{BufReader, Write};
use std::net::{Shutdown, SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex, RwLock};
use std::time::Duration;

use super::calls;
use super::commands::At;
use super::hub::{self, Client, Hub};
use super::wire::{self, Answer, Call, KNOCK_MAX, Knock, LINE_MAX};
use super::{BUILD, Seat, Who, outbox};
use crate::Engine;
use crate::drafts::Writer;

/// How long a write to a client may take before that client is let go.
const WRITE_WAIT: Duration = Duration::from_secs(20);

/// What a knock asks of the front end that hosts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Knocked {
    /// A window launched again on this folder: the host's window comes to the front.
    Show,
    /// A window starts while a terminal hosts: the terminal lets the folder go for it.
    TakeOver,
}

/// The host serving: as long as it lives, it holds the folder (dropped, it lets it go).
pub struct Serving {
    srv: Arc<Srv>,
    _lock: File,
}

struct Srv {
    hub: Mutex<Sender<Hub>>,
    /// Closed: no command runs any more. A command running holds it for reading, so a handover
    /// waits for it (and for its answer to be on its way) before it tells the clients.
    gate: RwLock<bool>,
    accepting: AtomicBool,
    addr: Option<SocketAddr>,
    token: String,
    /// Clients serving or about to: while none, the engine's tap hands on only what the hub
    /// mirrors for the next one.
    clients: Arc<AtomicUsize>,
    /// The phones, served while this host serves: let go with the clients.
    phones: Mutex<Option<crate::phone::Attached>>,
}

type OnKnock = Box<dyn Fn(Knocked) + Send + Sync>;

pub(super) fn start(seat: Seat, engine: Arc<Engine>, who: Who, knocked: OnKnock) -> Serving {
    let (tx, rx) = mpsc::channel();
    let tap = tx.clone();
    let clients = Arc::new(AtomicUsize::new(0));
    let serving = clients.clone();
    engine.inner.events.tap(Box::new(move |ev, to| {
        let wanted = ev.travels()
            && (serving.load(Ordering::SeqCst) > 0 || (to.is_none() && hub::mirrored(ev)));
        !wanted || tap.send(Hub::Event(ev.clone(), to)).is_ok()
    }));
    let addr = seat.listener.as_ref().and_then(|l| l.local_addr().ok());
    // A phone joins as a client on the loopback channel: none without it.
    let phones = addr.map(|addr| {
        let door = crate::phone::Door {
            addr,
            // Owned: the phones' bridges knock with it, the token stays the host's too.
            token: seat.token.clone(),
        };
        crate::phone::attach(&engine.inner, door)
    });
    let srv = Arc::new(Srv {
        hub: Mutex::new(tx),
        gate: RwLock::new(false),
        accepting: AtomicBool::new(true),
        addr,
        token: seat.token,
        clients,
        phones: Mutex::new(phones),
    });
    let hub_engine = engine.clone();
    spawn("a1pa-hub", move || hub::run(rx, &hub_engine));
    // What a terminal that quit with no host to take it left (`outbox`).
    outbox::adopt(&engine, Gate(srv.clone()));
    if let Some(listener) = seat.listener {
        let (srv, knocked) = (srv.clone(), Arc::new(knocked));
        spawn("a1pa-host", move || {
            accept(listener, srv, engine, who, knocked)
        });
    }
    Serving {
        srv,
        _lock: seat.lock,
    }
}

impl Serving {
    /// What runs commands while this host serves (a terminal host's own, `Front`).
    pub(crate) fn gate(&self) -> Gate {
        Gate(self.srv.clone())
    }

    /// The folder goes to a window: once the commands running are done, every client is told
    /// to wait for it, then let go. No command runs here after this returns.
    pub fn hand_over(&self) {
        self.srv.shut(Hub::HandOver);
    }

    /// The host quits: no command runs here after this returns, and every client is let go
    /// (one of them takes its place, once this process lets the folder go). `by_user`: the user
    /// quit it on purpose, which every client is told first (`Out::QuitByUser`).
    pub fn close(&self, by_user: bool) {
        self.srv.shut(match by_user {
            true => Hub::QuitByUser,
            false => Hub::Close,
        });
    }
}

impl Drop for Serving {
    fn drop(&mut self) {
        self.close(false);
    }
}

/// Lets commands run while the host serves, none once it hands over or quits: nothing runs on an
/// engine letting its folder go, and what did not run is asked of the next host.
#[derive(Clone)]
pub(crate) struct Gate(Arc<Srv>);

impl Gate {
    /// `f`'s answer, or None: the host runs no more commands. A handover waits for `f` to end.
    pub(crate) fn run<T>(&self, f: impl FnOnce() -> T) -> Option<T> {
        let closed = self.0.gate.read().unwrap_or_else(|e| e.into_inner());
        if *closed {
            return None;
        }
        Some(f())
    }
}

impl Srv {
    fn shut(&self, how: Hub) {
        {
            let mut closed = self.gate.write().unwrap_or_else(|e| e.into_inner());
            if *closed {
                return;
            }
            *closed = true;
            self.send(how);
        }
        // The phones go with the clients: they come back to the next host.
        drop(self.phones.lock().unwrap_or_else(|e| e.into_inner()).take());
        // The accepting thread wakes on a connection of its own, and ends.
        if self.accepting.swap(false, Ordering::SeqCst)
            && let Some(addr) = self.addr
        {
            let _ = TcpStream::connect_timeout(&addr, Duration::from_millis(300));
        }
    }

    fn send(&self, msg: Hub) {
        let _ = self.hub.lock().unwrap_or_else(|e| e.into_inner()).send(msg);
    }

    fn closed(&self) -> bool {
        *self.gate.read().unwrap_or_else(|e| e.into_inner())
    }
}

fn spawn(name: &str, f: impl FnOnce() + Send + 'static) {
    if let Err(e) = std::thread::Builder::new().name(name.into()).spawn(f) {
        tracing::warn!("host: {name}: {e}");
    }
}

fn accept(
    listener: TcpListener,
    srv: Arc<Srv>,
    engine: Arc<Engine>,
    who: Who,
    knocked: Arc<OnKnock>,
) {
    let next = Arc::new(AtomicU64::new(1));
    for stream in listener.incoming() {
        if !srv.accepting.load(Ordering::SeqCst) {
            return;
        }
        let Ok(stream) = stream else {
            std::thread::sleep(Duration::from_millis(100));
            continue;
        };
        let (srv, engine, knocked) = (srv.clone(), engine.clone(), knocked.clone());
        let conn = next.fetch_add(1, Ordering::Relaxed);
        spawn("a1pa-knock", move || {
            knock(stream, conn, &srv, &engine, who, &knocked);
        });
    }
}

/// One connection: its knock, then, for a client, its commands until it goes.
fn knock(
    mut stream: TcpStream,
    conn: u64,
    srv: &Arc<Srv>,
    engine: &Arc<Engine>,
    who: Who,
    knocked: &OnKnock,
) {
    let _ = stream.set_nodelay(true);
    // The knock comes at once from a front end of the user's; a silent connection is let go.
    let knock_wait = if cfg!(test) {
        Duration::from_millis(500)
    } else {
        Duration::from_secs(2)
    };
    let Ok(read) = stream.try_clone() else {
        return;
    };
    // On the handle that reads: under Windows a cloned socket keeps timeouts of its own, so one
    // set on the other handle would never be lifted from this one (`serve`).
    let _ = read.set_read_timeout(Some(knock_wait));
    let mut reader = BufReader::new(read);
    let Ok(Some(knock)) = wire::recv::<Knock>(&mut reader, KNOCK_MAX) else {
        return;
    };
    // Not one of the user's own front ends (it could not read the data folder): nothing is
    // said, not even which build runs here.
    if knock.a1pa != 1 || knock.token != srv.token {
        return;
    }
    match (knock.who, who) {
        (Who::Window, Who::Window) => {
            let _ = wire::send(&mut stream, &Answer::Shown);
            knocked(Knocked::Show);
        }
        (Who::Window, Who::Terminal) => {
            if matches!(crate::bench::has_windows(), Ok(false)) {
                let _ = wire::send(&mut stream, &Answer::Leaving);
                knocked(Knocked::TakeOver);
            } else {
                // A live private desktop stays with its current process; clients and phones
                // remain connected, and the window explains why takeover is waiting.
                let _ = wire::send(&mut stream, &Answer::BenchHeld);
            }
        }
        (Who::Terminal, _) if knock.build != BUILD => {
            let other = Answer::OtherBuild {
                build: BUILD.to_string(),
            };
            let _ = wire::send(&mut stream, &other);
        }
        (Who::Terminal, _) => {
            srv.clients.fetch_add(1, Ordering::SeqCst);
            serve(stream, reader, conn, knock.front, srv, engine);
            srv.clients.fetch_sub(1, Ordering::SeqCst);
            // A terminal that quit may have left what no host took.
            outbox::adopt(engine, Gate(srv.clone()));
        }
    }
}

/// A client: its writer thread, then its commands, in order, until it goes.
fn serve(
    stream: TcpStream,
    mut reader: BufReader<TcpStream>,
    conn: u64,
    front: u64,
    srv: &Arc<Srv>,
    engine: &Arc<Engine>,
) {
    if srv.closed() {
        return;
    }
    // A client may stay silent as long as it likes: the knock's wait is lifted from the handle
    // that reads (a client cut at the knock's wait joins again and again, its screen emptied).
    if reader.get_ref().set_read_timeout(None).is_err() {
        return;
    }
    // A client that gives no number of its own (or 0, this process's) gets one.
    let writer: Writer = if front == 0 { conn | 1 << 63 } else { front };
    #[cfg(test)]
    if let Ok(mut left) = super::LEFT_WAITS.lock() {
        left.push((writer, reader.get_ref().read_timeout().ok().flatten()));
    }
    let (out, lines) = mpsc::channel::<Arc<[u8]>>();
    let queued = Arc::new(AtomicUsize::new(0));
    let (Ok(mut write), Ok(cut)) = (stream.try_clone(), stream.try_clone()) else {
        return;
    };
    let _ = write.set_write_timeout(Some(WRITE_WAIT));
    let left = queued.clone();
    spawn("a1pa-client", move || {
        for line in lines {
            let written = write.write_all(&line).is_ok();
            left.fetch_sub(line.len(), Ordering::SeqCst);
            if !written {
                break;
            }
        }
        let _ = write.shutdown(Shutdown::Both);
    });
    let client = Client { out, queued, cut };
    srv.send(Hub::Join {
        conn,
        writer,
        client,
    });
    while let Ok(Some(line)) = wire::read_line(&mut reader, LINE_MAX) {
        // A line that does not read (a protocol raised without its number, `BUILD`) is
        // skipped: the link goes on.
        let Ok(Call { n, command, again }) = serde_json::from_slice::<Call>(&line) else {
            tracing::warn!("host: a call that does not read was skipped");
            continue;
        };
        let gate = srv.gate.read().unwrap_or_else(|e| e.into_inner());
        if *gate {
            break;
        }
        if command.aside() {
            drop(gate);
            // Shared with the thread that answers it.
            let (srv, engine) = (Arc::clone(srv), Arc::clone(engine));
            spawn("a1pa-aside", move || {
                // Held while it runs, as on the client's line: a handover waits for it.
                let gate = srv.gate.read().unwrap_or_else(|e| e.into_inner());
                if *gate {
                    return;
                }
                let at = At {
                    engine: &engine,
                    writer,
                    again,
                    from: Some((writer, n)),
                    conn,
                };
                // As on the client's line: a call that would act twice runs once.
                let answered = if command.once() {
                    engine.inner.calls.once((writer, n), || command.run(&at))
                } else {
                    calls::caught(|| command.run(&at))
                };
                srv.send(match answered {
                    Ok(value) => Hub::Reply { conn, n, value },
                    Err(()) => Hub::Failed { conn, n },
                });
                drop(gate);
            });
            continue;
        }
        let at = At {
            engine,
            writer,
            again,
            from: Some((writer, n)),
            conn,
        };
        let answered = if command.once() {
            engine.inner.calls.once((writer, n), || command.run(&at))
        } else {
            calls::caught(|| command.run(&at))
        };
        srv.send(match answered {
            Ok(value) => Hub::Reply { conn, n, value },
            Err(()) => Hub::Failed { conn, n },
        });
    }
    srv.send(Hub::Leave(conn));
    let _ = stream.shutdown(Shutdown::Both);
    // Its drafts as it had them go with it: back, it says them again (`Front`), and what it
    // left on disk says them too (`outbox`).
    engine.inner.forget_drafts(writer);
    crate::phone::left(engine, writer, conn);
}
