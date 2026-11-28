//! Claude Code started for a call: the checks only the user can act on, its folder and its
//! prompt, its command line and environment, its pipes, and the call's first message.

use std::process::Stdio;

use alpaa_core::{Ask, End, Native, Stop, Work};
use tokio::process::{Child, ChildStdout};
use tokio::sync::mpsc::UnboundedSender;
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;

use super::lost;
use super::timing::Timing;
use crate::cli::account::{Lane, Room};
use crate::cli::claude::Claude;
use crate::cli::process::{Errors, writer};
use crate::cli::{
    Scratch, ScratchFor, blocked, claude_args, claude_ask, claude_session, prepare_work, steady,
};
use crate::gate::Pass;
use crate::platform;
use crate::{classify, models};

/// Claude Code running for a call, its pipes taken and its first message written.
pub(super) struct Started {
    pub child: Child,
    pub stdout: ChildStdout,
    pub errors: Errors,
    /// What the call writes to its input, and the task that writes it.
    pub input: UnboundedSender<String>,
    pub writing: JoinHandle<()>,
    /// The call's own folder (its prompt, its hook's): it goes with the process.
    pub scratch: Scratch,
    /// Smart-Compact off: the conversation's own session.
    pub native: Option<Native>,
    /// Our tools' MCP server, when the call has them.
    pub mcp: Option<String>,
    /// The account's gate and its place among its calls, held for the call.
    pub pass: Pass,
    pub room: Room,
}

impl Claude {
    /// Starts Claude Code for `ask` in `work` (None: a chat); the call's end when it cannot.
    pub(super) async fn start(
        &self,
        (ask, lane, timing): (&Ask, &Lane, &mut Timing<'_>),
        work: Option<&Work>,
        stop: &CancellationToken,
    ) -> Result<Started, End> {
        // Not installed, or not where its settings say: only the user can act, so a turn says so
        // at once, naming the program (as an agent's does).
        let Some(bin) = self.bin() else {
            return Err(End::failed(Stop::Missing, self.config.program("claude")));
        };
        let mcp = ask.tools.as_ref().and_then(|t| t.mcp_url());
        if ask.tools.is_some() && mcp.is_none() {
            tracing::warn!("claude code: the tools have no MCP server; the call runs without them");
        }
        let work = match work {
            Some(w) => Some(prepare_work(w, "claude", stop).await?),
            None => None,
        };
        let work = work.as_deref();
        // Linked to folders, it works with the user's setup (a chat loads none of it).
        if work.is_some() {
            self.share_setup().await;
        }
        let status = tokio::select! {
            s = self.account.status(self.check()) => s,
            _ = stop.cancelled() => return Err(lost()),
        };
        if let Some(why) = blocked(&status, "Claude") {
            return Err(End::failed(Stop::Auth, why));
        }
        timing.mark("waiting_for_admission");
        let (room, pass) = tokio::select! {
            // Shared priority token: admission owns it across its asynchronous waits.
            entered = self.account.enter_traced(lane.clone(), Some(timing.id())) => entered,
            _ = stop.cancelled() => return Err(lost()),
        };
        timing.mark("preparing_process");
        let scratch = match Scratch::new(ScratchFor::Claude).await {
            Ok(s) => s,
            Err(e) => {
                return Err(End::failed(
                    Stop::Down,
                    format!("Could not prepare Claude Code: {e}"),
                ));
            }
        };
        // Smart-Compact off: the conversation's own session, Claude Code's own prompt with the
        // user's instructions after it (docs/MEMORY.md §9 bis); else ours, a fresh session.
        let native = ask.tools.as_ref().and_then(|t| t.native());
        // Its session where every account finds it: the user's store, linked in the account's
        // folder.
        if native.is_some() {
            self.share_sessions().await;
        }
        let prompt = scratch.path().join("system.txt");
        let written = match &native {
            Some(_) if ask.system.trim().is_empty() => Ok(()),
            _ => tokio::fs::write(&prompt, ask.system.as_bytes()).await,
        };
        if let Err(e) = written {
            return Err(End::failed(
                Stop::Down,
                format!("Could not prepare Claude Code: {e}"),
            ));
        }
        // A chat works in a folder of its own that never changes: Claude Code names its working
        // directory in the context it puts before our text, and a folder per call would make
        // each call's prefix differ from there on, view included.
        let cwd = match work {
            Some(w) => w.cwd().to_path_buf(),
            None => match steady("claude").await {
                Ok(dir) => dir,
                Err(e) => {
                    return Err(End::failed(
                        Stop::Down,
                        format!("Could not prepare Claude Code: {e}"),
                    ));
                }
            },
        };
        let python = ask.tools.as_ref().is_some_and(|t| t.python_only());
        let mut line = claude_args::call_args(
            ask,
            native.as_ref(),
            &prompt,
            mcp.as_deref(),
            if python { None } else { work },
        );
        // Git Bash kept: its long commands are repaired by a hook of ours (docs/CONNECTORS.md
        // §6.10), writing to a folder of the call's, gone with it.
        let shell = &self.config.shell;
        let hook = match (work, &shell.bash, &shell.hook) {
            (Some(_), Some(_), Some(program)) => Some(program),
            _ => None,
        };
        if let Some(program) = hook {
            line.extend(claude_args::hook_settings(program));
        }
        claude_args::fast_mode(&mut line, ask.pick.speed.as_deref());
        // Account arguments are owned by this call; its execution policy goes last.
        line.extend(self.config.args.iter().cloned());
        if work.is_some_and(|w| w.mode == alpaa_core::Mode::Full) && !python {
            // Keep exactly one permission flag, including legacy account overrides.
            claude_args::full_access(&mut line);
        }
        if python {
            claude_args::python_only(&mut line, mcp.as_deref());
            // The fixed Python settings retain the speed the conversation requested.
            claude_args::fast_mode(&mut line, ask.pick.speed.as_deref());
        }
        if ask.tools.as_ref().is_some_and(|t| !t.native_subagents()) {
            // Owned: appended after the account's arguments so its subagent settings cannot
            // bypass a family limit the user chose in a1pa. Both historical tool names work.
            line.extend([
                "--disallowedTools".into(),
                "Agent".into(),
                "Task".into(),
                "EnterPlanMode".into(),
            ]);
        }
        let mut cmd = match crate::bench::command(&bin, ask) {
            Ok(command) => command,
            Err(error) => {
                return Err(End::failed(
                    Stop::Down,
                    format!("Could not prepare the application bench: {error}"),
                ));
            }
        };
        cmd.args(line)
            .env_clear()
            .envs(self.env_for(work.is_some() && !python))
            .env(crate::cli::HOOK_DIR, scratch.path().join("hook"))
            // Git takes long paths in a working copy deep in the data folder.
            .envs(crate::platform::deep_env(&cwd))
            // a1pa's command line typed in its shell knows whose child it starts.
            .envs(crate::platform::a1pa_env(work))
            .current_dir(&cwd)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let child = match cmd.spawn() {
            Ok(c) => c,
            Err(e) => {
                let why = format!("Could not start Claude Code: {e}");
                return Err(End::failed(classify::rejected(ask), why));
            }
        };
        timing.mark("process_spawned");
        let conversation = work.and_then(|w| w.conversation_env()).map(|(_, id)| id);
        platform::guard_for(&child, conversation);
        let mut child = child;
        let (Some(stdin), Some(stdout), Some(stderr)) =
            (child.stdin.take(), child.stdout.take(), child.stderr.take())
        else {
            platform::kill(&mut child).await;
            return Err(End::failed(
                Stop::Down,
                "Claude Code started without its pipes.",
            ));
        };
        let errors = Errors::read(stderr);
        let (input, writing) = writer(stdin);
        if work.is_some() {
            // Its prompts come to us: the session opens as the Agent SDK opens it.
            let _ = input.send(claude_ask::initialize());
        }
        // Claude Code hands them to the API as they are: fit to its limits first.
        let caps = models::claude_code(&ask.pick.model).images;
        let imgs = crate::images::fit_list(ask.imgs.clone(), caps, ask.imgs.len()).await;
        let command = native.as_ref().is_some_and(|n| n.command);
        let _ = input.send(claude_session::first(&ask.blocks, &imgs, command));
        timing.mark("input_queued");
        Ok(Started {
            child,
            stdout,
            errors,
            input,
            writing,
            scratch,
            native,
            mcp,
            pass,
            room,
        })
    }
}
