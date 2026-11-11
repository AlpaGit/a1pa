//! The Anthropic account connector: the official Claude Code CLI, driven with `stream-json`
//! (its arguments: `claude_args`).
//!
//! The account: `CLAUDE_CONFIG_DIR`. Status: `claude auth status --json`, read before calls (an
//! account signed in with an API key does not run): it only reads the login, and starts nothing
//! of the user's. Login: `claude auth login --claudeai`. Plan windows: told by a turn's rate
//! limit events, and read at rest through the control protocol (`claude_limits`, no model call).
//!
//! In a conversation linked to folders (`ToolHost::work`), Claude Code works there with its own
//! tools, and asks us before what its mode does not let go (`claude_ask`): the user answers
//! through `ToolHost::approve`, as long as they take, while the call goes on reading.

use std::ffi::OsString;
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;

use alpaa_core::{Ask, BoxFuture, Caps, Decision, End, Event, Mode, Provider, Say, Stop, Work};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender};
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

use super::account::Account;
use super::asking::Asking;
use super::claude_args;
use super::claude_ask::{self, control, on_control};
use super::claude_env;
use super::claude_jobs;
use super::claude_limits;
use super::claude_session;
use super::claude_stream::{ClaudeStream, Outcome};
use super::plan::{PlanLimits, gated};
use super::process::{DRAIN, Errors, IDLE, ended_with, fatal, finish, writer};
use super::{
    AccountStatus, CliConfig, LoginCommand, Scratch, blocked, missing_folder, output, steady,
};
use crate::agent::send::fail;
use crate::agent::wire::{Halt, Live};
use crate::platform;
use crate::{ConnectorError, classify, models};

/// A Claude subscription's connector.
pub struct ClaudeCodeCli {
    inner: Arc<Claude>,
}

struct Claude {
    config: CliConfig,
    account: Arc<Account>,
}

impl ClaudeCodeCli {
    pub fn new(config: CliConfig) -> ClaudeCodeCli {
        let account = Account::of(&config.config_dir);
        ClaudeCodeCli {
            inner: Arc::new(Claude { config, account }),
        }
    }

    /// Whether the account is signed in: `claude auth status --json` (no model call). Read
    /// now, it is also what the account's calls go by from then on: after a login, asking it
    /// lets them run at once.
    pub async fn status(&self) -> AccountStatus {
        let inner = &self.inner;
        inner.account.status_now(inner.check()).await
    }

    /// Where its CLI is, as a call would run it; None: not installed.
    pub fn installed(&self) -> Option<PathBuf> {
        self.inner.bin()
    }

    /// The official login, in this account's config dir: `claude auth login --claudeai`.
    pub fn login_command(&self) -> Result<LoginCommand, ConnectorError> {
        self.inner.login_command()
    }

    /// The plan and its windows, read now through Claude Code's control protocol (no model
    /// call), or by the read already under way: what the engine asks at rest. None: a read of
    /// this account began within `every`. A turn tells them too, as its rate limit events come.
    pub async fn limits(&self, every: Duration) -> Option<Result<PlanLimits, String>> {
        let inner = &self.inner;
        let Some(bin) = inner.bin() else {
            return Some(Err(ConnectorError::Missing("Claude Code").to_string()));
        };
        let env = inner.env();
        // The usage service answered with windows: the account's session works. Without
        // them (plan limits that do not apply, or a service that failed), nothing says so.
        let read = gated(
            inner.account.gate.clone(),
            async move { claude_limits::read(&bin, env).await },
            |l| !l.windows.is_empty(),
        );
        inner.account.windows.read(read, every).await
    }

    /// The commands Claude Code announces in a conversation's `folders` (no model call): with
    /// the user's settings and the folders' own, as a call there loads them, so the user's
    /// commands and skills and the folders' are among them, which a read at rest, with nothing
    /// of the user's, never sees. MCP servers stay off: their prompts are not read.
    pub async fn commands_in(
        &self,
        folders: &[PathBuf],
    ) -> Result<Vec<crate::OfferedCommand>, String> {
        let inner = &self.inner;
        let bin = inner
            .bin()
            .ok_or_else(|| ConnectorError::Missing("Claude Code").to_string())?;
        claude_limits::read_commands(&bin, inner.env(), folders).await
    }
}

fn lost() -> End {
    End::failed(Stop::Lost, "Stopped.")
}

impl Claude {
    fn bin(&self) -> Option<PathBuf> {
        platform::resolve(self.config.bin.as_deref(), "claude")
    }

    /// No API key or provider override may turn this account into API billing; the account
    /// is the config dir's (`claude_env::STRIP`). Nothing of the user's: a status, a login,
    /// a read of the plan, a chat.
    fn env(&self) -> Vec<(OsString, OsString)> {
        self.env_for(false)
    }

    /// The environment of a call; `coding`: in a conversation linked to folders, with the
    /// user's own setup.
    fn env_for(&self, coding: bool) -> Vec<(OsString, OsString)> {
        self.config.with_users(claude_env::env(
            platform::vars_os().into_iter(),
            &self.config.config_dir,
            coding,
            &self.config.shell,
        ))
    }

    async fn check(&self) -> AccountStatus {
        let Some(bin) = self.bin() else {
            return AccountStatus::Missing;
        };
        match output(
            &bin,
            &["auth", "status", "--json"],
            self.env(),
            Duration::from_secs(20),
        )
        .await
        {
            Ok((_, stdout, stderr)) => match claude_args::status(&stdout) {
                Some(status) => self.config.chosen(status, &claude_env::STRIP),
                None => {
                    let said: Vec<&str> = [stdout.trim(), stderr.trim()]
                        .into_iter()
                        .filter(|t| !t.is_empty())
                        .collect();
                    AccountStatus::Unknown(said.join(
                        "
",
                    ))
                }
            },
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => AccountStatus::Missing,
            Err(e) => AccountStatus::Unknown(e.to_string()),
        }
    }

    fn login_command(&self) -> Result<LoginCommand, ConnectorError> {
        let program = self.bin().ok_or(ConnectorError::Missing("Claude Code"))?;
        let args = ["auth", "login", "--claudeai"].map(String::from).to_vec();
        Ok(LoginCommand {
            program,
            args,
            env: self.env(),
        })
    }

    async fn run(
        self: Arc<Self>,
        ask: Ask,
        events: UnboundedSender<Event>,
        mut inbox: UnboundedReceiver<Say>,
        stop: CancellationToken,
    ) -> End {
        let mut work = ask.tools.as_ref().and_then(|t| t.work());
        let mut end;
        // Messages taken out of the inbox and not handed to the CLI yet: those of a request the
        // user declined by a message, which go once the turn it stopped ends.
        let mut held: Vec<Say> = Vec::new();
        loop {
            let mut again = None;
            end = self
                .go(
                    &ask,
                    work.as_ref(),
                    &events,
                    (&mut inbox, &mut held),
                    &stop,
                    &mut again,
                )
                .await;
            // A mode refused before anything ran: the call runs again in the one that follows
            // (`claude_session::again`), at most twice (Full, Auto, Manual).
            let (Some((mode, why)), Some(w)) = (again, work.as_mut()) else {
                break;
            };
            tracing::info!("claude code: no {:?} here ({why}): {mode:?}", w.mode);
            if mode == Mode::Auto
                && let Some(tools) = &ask.tools
            {
                // Full access is not allowed here (a setting of the user's, root): the
                // conversation goes on in Auto, and says so.
                tools.ran_in(Mode::Auto);
            }
            w.mode = mode;
        }
        if stop.is_cancelled() {
            end = lost();
        }
        // Those taken out first came first.
        end.left.append(&mut held);
        inbox.close();
        while let Ok(say) = inbox.try_recv() {
            end.left.push(say);
        }
        end
    }

    /// One run of the call, in `work` (None: a chat). A mode refused here sets `again` to the
    /// one to run in and why (and what it returns does not count). `inbox`: the messages handed
    /// to the call, and those taken out of it but not handed to the CLI yet.
    async fn go(
        &self,
        ask: &Ask,
        work: Option<&Work>,
        events: &UnboundedSender<Event>,
        (inbox, held): (&mut UnboundedReceiver<Say>, &mut Vec<Say>),
        stop: &CancellationToken,
        again: &mut Option<(Mode, String)>,
    ) -> End {
        // Not installed, or not where its settings say: only the user can act, so a turn says so
        // at once, naming the program (as an agent's does).
        let Some(bin) = self.bin() else {
            return End::failed(Stop::Missing, self.config.program("claude"));
        };
        let mcp = ask.tools.as_ref().and_then(|t| t.mcp_url());
        if ask.tools.is_some() && mcp.is_none() {
            tracing::warn!("claude code: the tools have no MCP server; the call runs without them");
        }
        if let Some(work) = work
            && let Some(why) = missing_folder(work).await
        {
            return End::failed(Stop::Down, why);
        }
        let status = tokio::select! {
            s = self.account.status(self.check()) => s,
            _ = stop.cancelled() => return lost(),
        };
        if let Some(why) = blocked(&status, "Claude") {
            return End::failed(Stop::Auth, why);
        }
        let (_room, mut pass) = tokio::select! {
            entered = self.account.enter(!ask.foreground) => entered,
            _ = stop.cancelled() => return lost(),
        };
        let scratch = match Scratch::new("claude").await {
            Ok(s) => s,
            Err(e) => {
                return End::failed(Stop::Down, format!("Could not prepare Claude Code: {e}"));
            }
        };
        // Smart-Compact off: the conversation's own session, Claude Code's own prompt with the
        // user's instructions after it (docs/MEMORY.md §9 bis); else ours, a fresh session.
        let native = ask.tools.as_ref().and_then(|t| t.native());
        let prompt = scratch.path.join("system.txt");
        let written = match &native {
            Some(_) if ask.system.trim().is_empty() => Ok(()),
            _ => tokio::fs::write(&prompt, ask.system.as_bytes()).await,
        };
        if let Err(e) = written {
            return End::failed(Stop::Down, format!("Could not prepare Claude Code: {e}"));
        }
        // A chat works in a folder of its own that never changes: Claude Code names its working
        // directory in the context it puts before our text, and a folder per call would make
        // each call's prefix differ from there on, view included.
        let cwd = match work {
            Some(w) => w.cwd().to_path_buf(),
            None => match steady("claude").await {
                Ok(dir) => dir,
                Err(e) => {
                    return End::failed(Stop::Down, format!("Could not prepare Claude Code: {e}"));
                }
            },
        };
        let mut line = claude_args::call_args(ask, native.as_ref(), &prompt, mcp.as_deref(), work);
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
        // The user's own last (`--chrome`): copied, the call's line owns its words.
        line.extend(self.config.args.iter().cloned());
        let mut cmd = platform::command(&bin);
        cmd.args(line)
            .env_clear()
            .envs(self.env_for(work.is_some()))
            .env(super::HOOK_DIR, scratch.path.join("hook"))
            .current_dir(&cwd)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = match cmd.spawn() {
            Ok(c) => c,
            Err(e) => {
                let why = format!("Could not start Claude Code: {e}");
                return End::failed(classify::rejected(ask), why);
            }
        };
        platform::guard(&child);
        let (Some(stdin), Some(stdout), Some(stderr)) =
            (child.stdin.take(), child.stdout.take(), child.stderr.take())
        else {
            platform::kill(&mut child).await;
            return End::failed(Stop::Down, "Claude Code started without its pipes.");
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
        let mut stream = ClaudeStream::new(mcp.is_some(), Live::new(events.clone()));
        // Shared: the engine stops a job or reads its output through it, from another task.
        let jobs = claude_jobs::Control::new(input.clone(), &stream.jobs);
        let mut told_jobs = false;
        let mut lines = BufReader::new(stdout).lines();
        let mut outcome: Option<Outcome> = None;
        let mut broken: Option<String> = None;
        let mut told_gate = false;
        // A request was declined by the user's message: the turn it stopped ends next, its
        // message going on after it whatever that end says.
        let mut answering = false;
        // Smart-Compact off: whether it said the session it runs on (it does first thing).
        let mut on_session = false;
        let mut asking: Asking<claude_ask::Tag> = Asking::new();
        let asked = work.map(|w| w.mode);
        // The mode the session runs in, once it said: what decides whether its prompts are
        // approved on their own.
        let mut took: Option<Mode> = None;
        // When the CLI exited: its output then has `DRAIN` to end (a child of it may hold it).
        let mut exited: Option<Instant> = None;
        loop {
            let until = exited.map_or_else(|| Instant::now() + IDLE, |at| at + DRAIN);
            // A CLI waiting on the user is not stuck, however long they take.
            let timed = exited.is_some() || !asking.waiting();
            let line = tokio::select! {
                l = lines.next_line() => l,
                _ = stop.cancelled() => break,
                _ = child.wait(), if exited.is_none() => {
                    exited = Some(Instant::now());
                    continue;
                }
                Some((id, tag, decision)) = asking.next(), if asking.busy() => {
                    let _ = input.send(claude_ask::answer(&id, &tag, decision));
                    if decision == Decision::Answered {
                        // Declined by the user's message (docs/CONNECTORS.md §6.3): its turn
                        // stops at once, and the message goes on in the same session as the
                        // user's next words, as Claude Code's own "tell Claude what to do
                        // differently" does. Seen live: the message told in the refusal alone
                        // was passed over, the action tried again.
                        if let Some(call) = claude_ask::tool_use(&tag) {
                            // Owned: the stream keeps the ids past the request.
                            stream.answered.insert(call.to_string());
                        }
                        held.extend(std::iter::from_fn(|| inbox.try_recv().ok()));
                        if !answering {
                            jobs.interrupt();
                            answering = true;
                        }
                    }
                    continue;
                }
                _ = tokio::time::sleep_until(until), if timed => {
                    if exited.is_none() {
                        broken = Some(format!("Claude Code was silent for {} minutes.", IDLE.as_secs() / 60));
                    }
                    break;
                }
            };
            let line = match line {
                Ok(Some(line)) => line,
                Ok(None) => break,
                Err(e) => {
                    broken = Some(format!("Could not read Claude Code: {e}"));
                    break;
                }
            };
            if line.trim().is_empty() || jobs.answered(&line) {
                continue;
            }
            if let Some(control) = control(&line) {
                on_control(control, ask.tools.as_ref(), took, &mut asking, &input);
                continue;
            }
            let read = stream.line(&line);
            if stream.key.is_some() {
                break;
            }
            if let Some(live) = stream.jobs.take_changed()
                && let Some(tools) = &ask.tools
            {
                told_jobs = true;
                tools.jobs(jobs.source, live, Arc::<claude_jobs::Control>::clone(&jobs));
            }
            // It said the mode it started in: another than asked means a setting (or the model,
            // or root) forbids the one asked.
            if took.is_none()
                && let (Some(asked), Some(mode)) = (asked, stream.mode.as_deref())
            {
                if let Some(next) = claude_session::again(asked, mode) {
                    *again = Some((next, format!("it started in {mode}")));
                    break;
                }
                took = claude_session::mode_of(mode);
            }
            if stream.began && !told_gate {
                told_gate = true;
                pass.begun();
            }
            // The session it runs on, told once it said so (Smart-Compact off).
            if native.is_some()
                && let Some(id) = stream.session.take()
                && let Some(tools) = &ask.tools
            {
                on_session = true;
                tools.session(Some(id));
            }
            match read {
                Err(why) => {
                    broken = Some(why);
                    break;
                }
                Ok(None) => {}
                Ok(Some(out)) => {
                    // Taken only while the CLI can still read them: else they stay in the
                    // inbox, and the call gives them back.
                    let open = exited.is_none() && !writing.is_finished();
                    // The turn the user's message stopped: whatever its end says, the message
                    // goes on now.
                    let stopped = std::mem::take(&mut answering) && !held.is_empty();
                    let next: Vec<Say> = if ((out.ok && !out.refused) || stopped) && open {
                        held.drain(..)
                            .chain(std::iter::from_fn(|| inbox.try_recv().ok()))
                            .collect()
                    } else {
                        Vec::new()
                    };
                    if !next.is_empty() {
                        // Messages handed during the turn go on in the same session.
                        let text = next
                            .iter()
                            .map(|s| s.text.as_str())
                            .collect::<Vec<_>>()
                            .join("\n\n");
                        let imgs: Vec<_> =
                            next.iter().flat_map(|s| s.imgs.iter().cloned()).collect();
                        let caps = models::claude_code(&ask.pick.model).images;
                        let count = imgs.len();
                        let imgs = crate::images::fit_list(imgs, caps, count).await;
                        let _ = input.send(claude_session::user(&text, &imgs));
                        continue;
                    }
                    // The turn ended: its input closed, the CLI has only to exit, and nothing
                    // it writes or keeps open from then on (a child of it holding the pipe)
                    // changes the answer.
                    outcome = Some(out);
                    break;
                }
            }
        }
        // Answered while work runs in the background: the turn ends now, its process stays with
        // that work, its input open for the stops (`claude_jobs::hold`).
        let answered = outcome.as_ref().is_some_and(|o| o.ok && !o.refused);
        if answered
            && broken.is_none()
            && exited.is_none()
            && !stop.is_cancelled()
            && !stream.jobs.live().is_empty()
            && let Some(tools) = &ask.tools
        {
            let text = outcome.map(|o| o.text).unwrap_or_default();
            claude_jobs::hold(claude_jobs::Held {
                child,
                lines,
                writing,
                jobs: std::mem::take(&mut stream.jobs),
                control: jobs,
                // Shared: the held process tells its work to the conversation after the call.
                tools: Arc::clone(tools),
                mode: took,
                scratch,
            });
            return End::ok(text);
        }
        if told_jobs && let Some(tools) = &ask.tools {
            // Its process goes with the call: so does its work.
            tools.jobs(
                jobs.source,
                Vec::new(),
                Arc::<claude_jobs::Control>::clone(&jobs),
            );
        }
        writing.abort();
        drop(lines);
        if stop.is_cancelled() || broken.is_some() || stream.key.is_some() || again.is_some() {
            platform::kill(&mut child).await;
        }
        if again.is_some() {
            return lost();
        }
        if stop.is_cancelled() {
            log_cut(events, &fail("stopped", stream.seen(), Halt::Lost));
            return lost();
        }
        if let Some(source) = &stream.key {
            // Only its owner can act (signing in again changes nothing): the turn says why.
            tracing::warn!("claude code started on an API key ({source}): stopped");
            let why = format!(
                "Claude Code would bill this call to an API key ({source}) that a settings file \
                 of this folder or of the account gives it, not to the subscription: remove the \
                 key there to work here."
            );
            return End::failed(classify::rejected(ask), why);
        }
        let answered = outcome.as_ref().is_some_and(|o| o.ok) && broken.is_none();
        let (code, errors) = finish(&mut child, errors, stop, answered).await;
        let end = match (&outcome, &broken) {
            (Some(out), None) if out.ok && out.refused => {
                End::failed(Stop::Fail, "stopped: refusal")
            }
            // The turn ended answered: however the CLI exits after, the answer stands.
            (Some(out), None) if out.ok => {
                if code != Some(0) {
                    tracing::debug!("claude code exited with {code:?} after its answer");
                }
                End::ok(out.text.clone())
            }
            _ => {
                // Only the CLI's error channels say why, never the model's words.
                let told = outcome.as_ref().map_or("", |o| o.errors.as_str());
                let broken = broken.as_deref().unwrap_or_default();
                let why = [broken, told, &stream.error_text, fatal(&errors)]
                    .into_iter()
                    .find(|t| !t.trim().is_empty())
                    .map_or_else(
                        || {
                            format!(
                                "{} Run claude to check its login and plan limits.",
                                ended_with("Claude Code", code)
                            )
                        },
                        str::to_string,
                    );
                let said = format!("{broken}\n{told}\n{errors}");
                // The session to resume is not there: the engine starts a new one, handed what
                // it should know, at once. Said so, or failed before it said its session for no
                // reason of the account's (a sign-in, a limit): its words may change, a new
                // session costs nothing more.
                let halt = stream.stop(&said, ask);
                if native.as_ref().is_some_and(|n| n.resume.is_some())
                    && (claude_args::session_gone(&said)
                        || (!on_session && matches!(halt, Stop::Fail | Stop::Down | Stop::Unknown)))
                {
                    if let Some(tools) = &ask.tools {
                        tools.session(None);
                    }
                    return End::failed(Stop::Down, why);
                }
                // Full access refused before anything ran (a setting forbids it, root).
                if asked == Some(Mode::Full) && !stream.began && refuses_full(&said) {
                    *again = Some((Mode::Auto, why));
                    return lost();
                }
                log_cut(events, &fail(&why, stream.seen(), Halt::Down));
                End::failed(halt, why)
            }
        };
        if end.stop == Some(Stop::Auth) {
            pass.signed_out();
            self.account.forget_status().await;
        }
        end
    }
}

/// Whether Claude Code's words refuse full access: a setting forbids it, or the user is root.
fn refuses_full(said: &str) -> bool {
    let lower = said.to_ascii_lowercase();
    lower.contains("disabled by settings") || lower.contains("root/sudo privileges")
}

/// Logs what a call cut short had streamed.
fn log_cut(events: &UnboundedSender<Event>, step: &crate::agent::wire::Step) {
    for (kind, text) in &step.entries {
        let _ = events.send(Event::Entry {
            kind: *kind,
            text: text.clone(),
        });
    }
}

impl Provider for ClaudeCodeCli {
    fn caps(&self, model: &str) -> Caps {
        models::claude_code(model)
    }

    fn modes(&self, _model: &str) -> &'static [Mode] {
        &Mode::ALL
    }

    // Its sessions are kept and resumed: with Smart-Compact off, it compacts its own context.
    fn sessions(&self) -> bool {
        true
    }

    fn call(
        &self,
        ask: Ask,
        events: UnboundedSender<Event>,
        inbox: UnboundedReceiver<Say>,
        stop: CancellationToken,
    ) -> BoxFuture<'static, End> {
        Box::pin(self.inner.clone().run(ask, events, inbox, stop))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calls_of_one_account_share_its_state() {
        let a = ClaudeCodeCli::new(CliConfig::new("acct-claude"));
        let b = ClaudeCodeCli::new(CliConfig::new("acct-claude"));
        assert!(Arc::ptr_eq(&a.inner.account, &b.inner.account));
    }
}
