//! A short exchange with a CLI over JSON lines on stdio (Codex's app server, Claude Code's
//! control protocol): to read state without a model call, or for one short turn of its own (an
//! image a ChatGPT account makes, `codex_image`).
//!
//! It runs in a scratch directory of its own, so no project's settings around the app's own
//! folder reach it, unless it is to read a folder's (`start_in`). Once answered, its input is closed and it ends on its own: a CLI killed
//! while it writes its own files (its config, its caches) could leave them broken. Only one
//! that does not end within `CLOSE` is killed.

use std::ffi::OsString;
use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

use serde_json::Value;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, Lines};
use tokio::process::{Child, ChildStdin, ChildStdout};

use super::{Scratch, ScratchFor};
use crate::platform;

/// How long a CLI whose input closed may take to end.
const CLOSE: Duration = Duration::from_secs(3);

pub(crate) struct Probe {
    child: Child,
    stdin: Option<ChildStdin>,
    lines: Lines<BufReader<ChildStdout>>,
    /// Removed once the CLI has ended (`end`); None: it runs in a folder of the user's.
    _scratch: Option<Scratch>,
}

impl Probe {
    /// Starts `bin` with `args` and only `env`; `name` tells it in errors.
    pub(crate) async fn start(
        bin: &Path,
        args: &[String],
        env: Vec<(OsString, OsString)>,
        name: &str,
    ) -> Result<Probe, String> {
        Probe::start_in(bin, args, env, name, None).await
    }

    /// `start`, in folder `cwd` (None: a scratch directory of its own): what the CLI reads
    /// there is what it reads in a conversation working in that folder.
    pub(crate) async fn start_in(
        bin: &Path,
        args: &[String],
        env: Vec<(OsString, OsString)>,
        name: &str,
        cwd: Option<&Path>,
    ) -> Result<Probe, String> {
        // Owned: the folder outlives the borrow of the scratch directory, which moves into the
        // probe (one short path per read).
        let (scratch, dir) = match cwd {
            Some(dir) => (None, dir.to_path_buf()),
            None => {
                let s = Scratch::new(ScratchFor::Probe)
                    .await
                    .map_err(|e| format!("Could not prepare {name}: {e}"))?;
                let dir = s.path().to_path_buf();
                (Some(s), dir)
            }
        };
        let mut cmd = platform::command(bin);
        cmd.args(args)
            .env_clear()
            .envs(env)
            .current_dir(&dir)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        let mut child = cmd
            .spawn()
            .map_err(|e| format!("Could not start {name}: {e}"))?;
        platform::guard(&child);
        let (Some(stdin), Some(stdout)) = (child.stdin.take(), child.stdout.take()) else {
            platform::kill(&mut child).await;
            return Err(format!("{name} started without its pipes"));
        };
        Ok(Probe {
            child,
            stdin: Some(stdin),
            lines: BufReader::new(stdout).lines(),
            _scratch: scratch,
        })
    }

    /// Writes one message, as a line.
    pub(crate) async fn send(&mut self, msg: &Value) -> Result<(), String> {
        let stdin = self.stdin.as_mut().ok_or("its input is closed")?;
        stdin
            .write_all(format!("{msg}\n").as_bytes())
            .await
            .map_err(|e| e.to_string())?;
        stdin.flush().await.map_err(|e| e.to_string())
    }

    /// What `pick` takes of the first line it takes, skipping the others (notifications, lines
    /// that are not JSON).
    pub(crate) async fn until<T>(
        &mut self,
        mut pick: impl FnMut(&Value) -> Option<T>,
    ) -> Result<T, String> {
        while let Some(line) = self.lines.next_line().await.map_err(|e| e.to_string())? {
            let Ok(msg) = serde_json::from_str::<Value>(&line) else {
                continue;
            };
            if let Some(got) = pick(&msg) {
                return Ok(got);
            }
        }
        Err("it ended without an answer".to_string())
    }

    /// Closes its input and lets it end on its own; kills it if it does not.
    pub(crate) async fn end(mut self) {
        drop(self.stdin.take());
        if tokio::time::timeout(CLOSE, self.child.wait())
            .await
            .is_err()
        {
            tracing::debug!("a CLI did not end once its input closed: killed");
            // A look leaves nothing behind it (AGENTS.md §8): all it started ends with it.
            platform::stop(&mut self.child).await;
        }
    }
}
