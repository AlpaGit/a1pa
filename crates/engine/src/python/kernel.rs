//! One private interpreter. The socket is control only; descriptor output cannot corrupt it.

use std::collections::HashMap;
use std::path::Path;
use std::process::{Child, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Weak};

use alpaa_core::{BoxFuture, JobControl, Say};
use parking_lot::Mutex;
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;
use tokio::sync::{mpsc, oneshot};

use crate::Inner;

type Answers = Mutex<HashMap<u64, oneshot::Sender<Say>>>;

/// Ownership also covers a launch future dropped before its socket is ready.
struct GuardedChild(Child);
impl Drop for GuardedChild {
    fn drop(&mut self) {
        alpaa_connectors::end_guarded_process(self.0.id());
        let _ = self.0.wait();
        alpaa_connectors::release_process(&self.0);
    }
}

pub(super) struct Kernel {
    pub generation: u64,
    pub dead: AtomicBool,
    killed: AtomicBool,
    delivery: Mutex<()>,
    stopped: tokio_util::sync::CancellationToken,
    child: Mutex<GuardedChild>,
    send: mpsc::UnboundedSender<Value>,
    answers: Answers,
    images: Mutex<HashMap<u64, Vec<alpaa_core::Img>>>,
    raw: Arc<Mutex<String>>,
    next: AtomicU64,
    pub serial: tokio::sync::Mutex<()>,
}

impl Kernel {
    pub async fn start(
        python: &Path,
        folder: Option<&Path>,
        generation: u64,
        inner: Weak<Inner>,
        conversation: String,
    ) -> Result<Arc<Self>, String> {
        let listener = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0))
            .await
            .map_err(|e| e.to_string())?;
        let port = listener.local_addr().map_err(|e| e.to_string())?.port();
        // Owned once per launch: the rendezvous token and command arguments cross the blocking spawn.
        let token = crate::conversations::new_id();
        let on_desktop = !alpaa_connectors::bench::configured()
            || inner
                .upgrade()
                .is_none_or(|inner| inner.config.read().apps_on_desktop());
        let mut cmd = if on_desktop {
            std::process::Command::new(python)
        } else {
            alpaa_connectors::bench::prepare(python, &conversation)
                .map_err(|e| e.to_string())?
                .into_std()
        };
        cmd.args([
            "-I",
            "-u",
            "-c",
            include_str!("runtime.py"),
            &port.to_string(),
            &token,
        ]);
        cmd.stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        if let Some(folder) = folder {
            cmd.current_dir(folder);
        }
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x08000000);
        }
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            cmd.process_group(0);
        }
        // Owned attribution crosses the blocking spawn and stays distinct from another chat's kernel.
        let owner = conversation.clone();
        let mut child = tokio::task::spawn_blocking(move || {
            let child = cmd.spawn()?;
            alpaa_connectors::guard_process_for(&child, Some(&owner));
            Ok::<_, std::io::Error>(GuardedChild(child))
        })
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())?;
        // Separate pipes: native writes never become protocol or a later cell's labelled result.
        // Shared only between the two descriptor drains and result collection; bounded by CAP.
        let raw = Arc::new(Mutex::new(String::new()));
        for pipe in [
            child
                .0
                .stdout
                .take()
                .map(|p| Box::new(p) as Box<dyn std::io::Read + Send>),
            child
                .0
                .stderr
                .take()
                .map(|p| Box::new(p) as Box<dyn std::io::Read + Send>),
        ]
        .into_iter()
        .flatten()
        {
            // A blocking drain owns its pipe, keeps no output, and ends at process exit.
            let raw = Arc::clone(&raw);
            tokio::task::spawn_blocking(move || {
                let mut pipe = pipe;
                let mut buffer = [0u8; 4096];
                while let Ok(n) = pipe.read(&mut buffer) {
                    if n == 0 {
                        break;
                    }
                    let mut raw = raw.lock();
                    raw.push_str(&String::from_utf8_lossy(&buffer[..n]));
                    if raw.len() > alpaa_memory::text::CAP {
                        let mut at = raw.len() - alpaa_memory::text::CAP;
                        while !raw.is_char_boundary(at) {
                            at += 1;
                        }
                        raw.drain(..at);
                    }
                }
            });
        }
        let connected =
            tokio::time::timeout(std::time::Duration::from_secs(20), listener.accept()).await;
        let socket = match connected {
            Ok(Ok((socket, _))) => socket,
            error => {
                // Owned error crosses the async launch boundary.
                return Err(format!("Python did not connect: {error:?}"));
            }
        };
        let (read, mut write) = socket.into_split();
        let mut lines = BufReader::new(read).lines();
        let hello =
            tokio::time::timeout(std::time::Duration::from_secs(5), lines.next_line()).await;
        let valid = match hello {
            Ok(Ok(Some(line))) => serde_json::from_str::<Value>(&line)
                .is_ok_and(|v| v["kind"] == "hello" && v["token"] == token),
            _ => false,
        };
        if !valid {
            return Err("Python rendezvous failed.".into());
        }
        let (send, mut messages) = mpsc::unbounded_channel::<Value>();
        // Shared between wire reader, one active cell and background-job controls.
        let kernel = Arc::new(Self {
            generation,
            dead: AtomicBool::new(false),
            killed: AtomicBool::new(false),
            delivery: Mutex::new(()),
            stopped: tokio_util::sync::CancellationToken::new(),
            child: Mutex::new(child),
            send,
            answers: Mutex::new(HashMap::new()),
            images: Mutex::new(HashMap::new()),
            raw,
            next: AtomicU64::new(1),
            serial: tokio::sync::Mutex::new(()),
        });
        tokio::spawn(async move {
            while let Some(message) = messages.recv().await {
                // Serialized once per wire message, never mixed with descriptor output.
                let mut bytes = match serde_json::to_vec(&message) {
                    Ok(b) => b,
                    Err(_) => break,
                };
                bytes.push(b'\n');
                if write.write_all(&bytes).await.is_err() {
                    break;
                }
            }
        });
        // Weak: the wire must not keep an engine or an otherwise unused kernel alive.
        let weak = Arc::downgrade(&kernel);
        tokio::spawn(async move {
            while let Ok(Some(line)) = lines.next_line().await {
                let Some(kernel) = weak.upgrade() else { break };
                if kernel.dead.load(Ordering::Acquire) {
                    break;
                }
                let Ok(value) = serde_json::from_str::<Value>(&line) else {
                    kernel.stop();
                    break;
                };
                match value["kind"].as_str() {
                    Some("done") => {
                        if let Some(id) = value["id"].as_u64()
                            && let Some(answer) = kernel.answers.lock().remove(&id)
                        {
                            // Owned result travels to its exact request; late ids are discarded.
                            let mut text = value["text"].as_str().unwrap_or("").to_string();
                            let raw = std::mem::take(&mut *kernel.raw.lock());
                            if !raw.is_empty() {
                                use std::fmt::Write as _;
                                let _ = write!(
                                    text,
                                    "\nKernel descriptor output (generation {}, unattributed to a cell; background threads can write late, tail only):\n{raw}",
                                    kernel.generation
                                );
                            }
                            let imgs = kernel.images.lock().remove(&id).unwrap_or_default();
                            let _ = answer.send(Say { text, imgs });
                        }
                    }
                    Some("rpc") => {
                        // Shared only for this asynchronous callback; never hold a state lock across it.
                        let (inner, conv, kernel) =
                            (inner.clone(), conversation.clone(), Arc::clone(&kernel));
                        tokio::spawn(async move {
                            let cell = value["cell"].as_u64().unwrap_or(0);
                            let said = if value["name"] == "guard_process" {
                                if let Some(pid) = value["arguments"]["pid"]
                                    .as_u64()
                                    .and_then(|p| u32::try_from(p).ok())
                                {
                                    // Process-group bookkeeping can read the OS process table.
                                    // Shared until adoption ends; the child lock serializes it with Stop.
                                    let owned = Arc::clone(&kernel);
                                    let _ = tokio::task::spawn_blocking(move || {
                                        let child = owned.child.lock();
                                        if !owned.dead.load(Ordering::Acquire) {
                                            alpaa_connectors::adopt_process_group(
                                                child.0.id(),
                                                pid,
                                            );
                                        }
                                    })
                                    .await;
                                }
                                Say::text("Background process guarded.")
                            } else {
                                match inner.upgrade() {
                                    Some(inner) => tokio::select! {
                                        biased;
                                        _ = kernel.stopped.cancelled() => return,
                                        said = super::bridge::call(
                                            &inner,
                                            &conv,
                                            value["name"].as_str().unwrap_or(""),
                                            &value["arguments"],
                                        ) => said,
                                    },
                                    None => Say::text("The engine has closed."),
                                }
                            };
                            if kernel.dead.load(Ordering::Acquire) {
                                return;
                            }
                            if !said.imgs.is_empty() && kernel.answers.lock().contains_key(&cell) {
                                let mut images = kernel.images.lock();
                                let images = images.entry(cell).or_default();
                                let left = alpaa_memory::PICS.saturating_sub(images.len());
                                images.extend(said.imgs.into_iter().take(left));
                            }
                            let _ = kernel
                                .send
                                .send(json!({"kind":"reply", "id":value["id"], "value":said.text}));
                        });
                    }
                    Some("jobs" | "job_end") => {
                        // Stop invalidation and mail delivery have one order: an old generation
                        // cannot finish a report after Stop has returned to its caller.
                        let _delivery = kernel.delivery.lock();
                        if !kernel.dead.load(Ordering::Acquire)
                            && let Some(inner) = inner.upgrade()
                        {
                            super::bridge::event(&inner, &conversation, &kernel, &value);
                        }
                    }
                    _ => {}
                }
            }
            if let Some(kernel) = weak.upgrade() {
                kernel.stop();
                kernel.answers.lock().clear();
                if let Some(inner) = inner.upgrade() {
                    inner.jobs_told(&conversation, kernel.generation, Vec::new(), kernel);
                }
            }
        });
        Ok(kernel)
    }

    pub fn invalidate(&self) {
        let _delivery = self.delivery.lock();
        self.dead.store(true, Ordering::Release);
        self.stopped.cancel();
        self.answers.lock().clear();
        self.images.lock().clear();
    }

    pub fn stop(&self) {
        self.invalidate();
        if !self.killed.swap(true, Ordering::AcqRel) {
            // The child handle remains owned until wait: its pid cannot be reused during the kill.
            let child = self.child.lock();
            alpaa_connectors::end_guarded_process(child.0.id());
        }
    }

    pub async fn request(&self, mut value: Value) -> Result<Say, String> {
        if self.dead.load(Ordering::Acquire) {
            return Err(
                "Python kernel ended; the next cell starts a fresh kernel. No cell was replayed."
                    .into(),
            );
        }
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        value["id"] = json!(id);
        let (tx, rx) = oneshot::channel();
        self.answers.lock().insert(id, tx);
        if self.send.send(value).is_err() {
            self.answers.lock().remove(&id);
            return Err("Python control connection closed.".into());
        }
        rx.await.map_err(|_| "Python kernel exited during the cell; effects may already have happened. Check them before trying again. No cell was replayed.".into())
    }
}

impl Drop for Kernel {
    fn drop(&mut self) {
        self.stop();
    }
}

impl JobControl for Kernel {
    fn stop(&self, id: &str) {
        let _ = self.send.send(json!({"kind":"job_stop", "job":id}));
    }
    fn output(&self, id: &str) -> BoxFuture<'static, Option<String>> {
        let number = self.next.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = oneshot::channel();
        self.answers.lock().insert(number, tx);
        let sent = self
            .send
            .send(json!({"kind":"job_output", "id":number,"job":id}))
            .is_ok();
        Box::pin(async move {
            if sent {
                rx.await.ok().map(|s| s.text)
            } else {
                None
            }
        })
    }
}

/// A dropped or stopped tool call also stops a synchronous Python loop, without cooperation.
pub(super) struct CellGuard<'a> {
    pub kernel: &'a Kernel,
    pub armed: bool,
}
impl Drop for CellGuard<'_> {
    fn drop(&mut self) {
        if self.armed {
            self.kernel.stop();
        }
    }
}
