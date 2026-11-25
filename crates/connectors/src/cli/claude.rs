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
use std::sync::Arc;
use std::time::Duration;

use alpaa_core::{Ask, BoxFuture, Caps, End, Event, Mode, Provider};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender};
use tokio_util::sync::CancellationToken;

use super::account::{Account, Lane};
use super::claude_args;
use super::claude_env;
use super::claude_limits;
use super::plan::{PlanLimits, gated};
use super::{AccountStatus, CliConfig, LoginCommand, output};
use crate::platform;
use crate::{ConnectorError, models};

/// A Claude subscription's connector.
pub struct ClaudeCodeCli {
    inner: Arc<Claude>,
}

/// What a call reads of its account: its settings, and the state its calls share.
pub(super) struct Claude {
    pub(super) config: CliConfig,
    pub(super) account: Arc<Account>,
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
        inner.share_setup().await;
        claude_limits::read_commands(&bin, inner.env(), folders).await
    }
}

impl Claude {
    /// Brings the user's Claude Code setup into the account's folder, when it has a folder of
    /// its own (`home`): what a call linked to folders loads. A part that could not be shared
    /// is logged; the call goes on.
    pub(super) async fn share_setup(&self) {
        let Some(from) = &self.config.shared else {
            return;
        };
        // Owned: the copy runs on a blocking thread (files, and once per folder a junction).
        let (from, home) = (from.clone(), self.config.config_dir.clone());
        let shared = move || super::home::share(&from, &home, &super::home::CLAUDE);
        match tokio::task::spawn_blocking(shared).await {
            Ok(Ok(())) => {}
            Ok(Err(e)) => tracing::warn!("claude code: the user's setup was not all shared: {e}"),
            Err(e) => tracing::warn!("claude code: sharing the user's setup stopped: {e}"),
        }
    }

    /// Smart-Compact off (docs/CONNECTORS.md §1.2): the store of the user's Claude Code sessions
    /// linked into the account's folder when it has one of its own and no sessions of its own
    /// yet (`home::CLAUDE_SESSIONS`; one that had some joined it at a1pa's start). What could
    /// not be done is logged; the call goes on, and a session it does not find makes way for a
    /// new one (docs/CONNECTORS.md §6.9).
    pub(super) async fn share_sessions(&self) {
        let Some(from) = &self.config.shared else {
            return;
        };
        // Owned: the link is made on a blocking thread, once per account.
        let (from, home) = (from.clone(), self.config.config_dir.clone());
        let shared = move || super::home::share(&from, &home, &super::home::CLAUDE_SESSIONS);
        match tokio::task::spawn_blocking(shared).await {
            Ok(Ok(())) => {}
            Ok(Err(e)) => tracing::warn!("claude code: the user's sessions were not shared: {e}"),
            Err(e) => tracing::warn!("claude code: sharing the sessions stopped: {e}"),
        }
    }

    pub(super) fn bin(&self) -> Option<PathBuf> {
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
    pub(super) fn env_for(&self, coding: bool) -> Vec<(OsString, OsString)> {
        self.config.with_users(claude_env::env(
            platform::vars_os().into_iter(),
            &self.config.config_dir,
            coding,
            &self.config.shell,
        ))
    }

    pub(super) async fn check(&self) -> AccountStatus {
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
                    AccountStatus::Unknown(said.join("\n"))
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
        inbox: UnboundedReceiver<alpaa_core::Input>,
        stop: CancellationToken,
    ) -> BoxFuture<'static, End> {
        let lane = Lane::of(&ask);
        // Shared with the owned call future; borrowing cannot outlive this connector reference.
        Box::pin(Arc::clone(&self.inner).run((ask, lane), events, inbox, stop))
    }

    fn call_waited(
        &self,
        ask: Ask,
        events: UnboundedSender<Event>,
        inbox: UnboundedReceiver<alpaa_core::Input>,
        stop: CancellationToken,
    ) -> BoxFuture<'static, End> {
        // Same request semantics, but an urgent summary may use room reserved for waiting calls.
        // Shared with the owned call future instead of borrowing the connector.
        Box::pin(Arc::clone(&self.inner).run((ask, Lane::Waiting), events, inbox, stop))
    }

    fn call_promotable(
        &self,
        ask: Ask,
        events: UnboundedSender<Event>,
        inbox: UnboundedReceiver<alpaa_core::Input>,
        stop: CancellationToken,
        admission: alpaa_core::Admission,
    ) -> BoxFuture<'static, End> {
        // Shared connector outlives this borrow; admission follows this summary's live priority
        // and tells the memory while it waits for room.
        Box::pin(Arc::clone(&self.inner).run((ask, Lane::Summary(admission)), events, inbox, stop))
    }

    fn room(&self) -> bool {
        self.inner.account.has_room()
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
