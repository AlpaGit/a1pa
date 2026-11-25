//! The ChatGPT account connector: the official Codex CLI (its arguments: `codex_args`).
//!
//! Every call runs through Codex's app server (`codex_app`): a conversation linked to folders
//! (`ToolHost::work`) with Codex's own tools in them, the mode's approval and sandbox policies,
//! its approvals answered by the user; a chat and a compaction with Codex's own tools off, in a
//! steady empty folder, never asking. Each resumes its conversation's thread, opened empty, so
//! one call reads from the cache what the one before wrote (`codex_app::session`). Messages
//! handed mid-call are steered in. Plan windows come with the call, or are read on its own
//! connection once it ends; `CodexCli::limits()` reads them at rest (`codex_limits`, no model
//! call). Status: `codex login status`, read before calls (an account signed in with an API key
//! does not run): it only reads the login in `CODEX_HOME`, and starts nothing of the user's.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use alpaa_core::{Ask, BoxFuture, Caps, End, Event, Mode, Provider, Stop};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender};
use tokio_util::sync::CancellationToken;

use super::account::{Account, Lane};
use super::codex_app;
use super::codex_args;
use super::codex_limits;
use super::plan::{PlanLimits, gated};
use super::{AccountStatus, CliConfig, LoginCommand, output};
use crate::agent::send::fail;
use crate::agent::wire::Halt;
use crate::gate::AuthGate;
use crate::platform;
use crate::{ConnectorError, models};

/// A ChatGPT subscription's connector.
pub struct CodexCli {
    inner: Arc<Codex>,
}

pub(super) struct Codex {
    pub(super) config: CliConfig,
    pub(super) account: Arc<Account>,
}

impl CodexCli {
    pub fn new(config: CliConfig) -> CodexCli {
        let account = Account::of(&config.config_dir);
        CodexCli {
            inner: Arc::new(Codex { config, account }),
        }
    }

    /// Whether the account is signed in: `codex login status` (no model call). Read now, it is
    /// also what the account's calls go by from then on: after a login, asking it lets them run
    /// at once.
    pub async fn status(&self) -> AccountStatus {
        let inner = &self.inner;
        inner.account.status_now(inner.check()).await
    }

    /// Where its CLI is, as a call would run it; None: not installed.
    pub fn installed(&self) -> Option<PathBuf> {
        self.inner.bin()
    }

    /// The official login, in this account's `CODEX_HOME`: `codex login`.
    pub fn login_command(&self) -> Result<LoginCommand, ConnectorError> {
        let program = self.inner.bin().ok_or(ConnectorError::Missing("Codex"))?;
        Ok(LoginCommand {
            program,
            args: vec!["login".into()],
            env: self.inner.env(),
        })
    }

    /// The plan and its windows, read now by Codex's app server (no model call), or by the read
    /// already under way: what the engine asks at rest. None: a read of this account began
    /// within `every` (after a call: the account's next call tells what it read).
    pub async fn limits(&self, every: Duration) -> Option<Result<PlanLimits, String>> {
        let inner = &self.inner;
        let Some(bin) = inner.bin() else {
            return Some(Err(ConnectorError::Missing("Codex").to_string()));
        };
        let read = read_windows(inner.account.gate.clone(), bin, inner.env());
        inner.account.windows.read(read, every).await
    }

    /// The image `ask` describes, made by the account's Codex with its own image tool
    /// (`codex_image`): one short turn of its app server, billed to the subscription.
    pub async fn make_image(
        &self,
        ask: &crate::image_gen::CodexImage,
    ) -> Result<crate::image_gen::Made, crate::image_gen::Unmade> {
        super::codex_image::make(&self.inner, ask).await
    }

    /// Spends one of the account's banked resets under `key` (one attempt: the same key when
    /// it is tried again), then reads its windows again: only on the user's gesture, never on
    /// its own (a reserve that does not come back). It goes through the account's auth gate,
    /// as a read does; the windows read are told to the account's next reads.
    pub async fn use_reset(&self, key: &str) -> Result<codex_limits::ResetSpent, String> {
        let inner = &self.inner;
        let Some(bin) = inner.bin() else {
            return Err(ConnectorError::Missing("Codex").to_string());
        };
        let _pass = inner.account.gate.pass().await;
        let spent = codex_limits::use_reset(&bin, inner.env(), key).await?;
        if let Some(limits) = &spent.limits {
            // Cloned: the account keeps the windows for its next reads; the engine takes them too.
            inner.account.windows.told(limits.clone());
        }
        Ok(spent)
    }
}

pub(super) fn lost() -> End {
    End::failed(Stop::Lost, "Stopped.")
}

impl Codex {
    /// The account's Codex home (`CODEX_HOME`): its login and its `config.toml`.
    pub(super) fn home(&self) -> &Path {
        &self.config.config_dir
    }

    /// Brings the user's Codex setup into the account's home, when it has a folder of its own
    /// (`home`). A part that could not be shared is logged; the call goes on.
    pub(super) async fn share_setup(&self) {
        let Some(from) = &self.config.shared else {
            return;
        };
        // Owned: the copy runs on a blocking thread (files, and once per folder a junction).
        let (from, home) = (from.clone(), self.config.config_dir.clone());
        match tokio::task::spawn_blocking(move || {
            super::home::share(&from, &home, &super::home::CODEX)
        })
        .await
        {
            Ok(Ok(())) => {}
            Ok(Err(e)) => tracing::warn!("codex: the user's setup was not all shared: {e}"),
            Err(e) => tracing::warn!("codex: sharing the user's setup stopped: {e}"),
        }
    }

    pub(super) fn bin(&self) -> Option<PathBuf> {
        platform::resolve(self.config.bin.as_deref(), "codex")
    }

    /// No API key or provider override may turn this account into API billing.
    pub(super) fn env(&self) -> Vec<(OsString, OsString)> {
        self.config.with_users(codex_args::env(
            platform::vars_os().into_iter(),
            &self.config.config_dir,
        ))
    }

    pub(super) async fn check(&self) -> AccountStatus {
        let Some(bin) = self.bin() else {
            return AccountStatus::Missing;
        };
        match output(
            &bin,
            &["login", "status"],
            self.env(),
            Duration::from_secs(20),
        )
        .await
        {
            Ok((_, stdout, stderr)) => self.config.chosen(
                codex_args::status(&format!("{stdout}\n{stderr}")),
                &codex_args::STRIP,
            ),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => AccountStatus::Missing,
            Err(e) => AccountStatus::Unknown(e.to_string()),
        }
    }

    async fn run(
        self: Arc<Self>,
        (ask, lane): (Ask, Lane),
        events: UnboundedSender<Event>,
        mut inbox: UnboundedReceiver<alpaa_core::Input>,
        stop: CancellationToken,
    ) -> End {
        let work = ask.tools.as_ref().and_then(|t| t.work());
        let mut end = codex_app::turn(
            &self,
            (&ask, lane),
            work.as_ref(),
            &events,
            &mut inbox,
            &stop,
        )
        .await;
        if stop.is_cancelled() {
            // What the turn never took goes back, before what is left in the inbox.
            let left = std::mem::take(&mut end.left);
            end = lost();
            end.left = left;
        }
        inbox.close();
        while let Ok(say) = inbox.try_recv() {
            end.left.extend(say.returned());
        }
        end
    }
}

/// The plan's windows, through the account's auth gate. Codex answers them only for a session
/// that works.
async fn read_windows(
    gate: Arc<AuthGate>,
    bin: PathBuf,
    env: Vec<(OsString, OsString)>,
) -> Result<PlanLimits, String> {
    gated(gate, codex_limits::read(&bin, env), |_| true).await
}

pub(super) fn log_cut(
    events: &UnboundedSender<Event>,
    seen: &[(alpaa_core::Kind, String)],
    why: &str,
    halt: Halt,
) {
    for (kind, text) in fail(why, seen, halt).entries {
        let _ = events.send(Event::Entry { kind, text });
    }
}

impl Provider for CodexCli {
    fn caps(&self, model: &str) -> Caps {
        models::codex(model)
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
        // Shared with the owned call future instead of borrowing the connector.
        Box::pin(Arc::clone(&self.inner).run((ask, lane), events, inbox, stop))
    }

    fn call_waited(
        &self,
        ask: Ask,
        events: UnboundedSender<Event>,
        inbox: UnboundedReceiver<alpaa_core::Input>,
        stop: CancellationToken,
    ) -> BoxFuture<'static, End> {
        // Shared with the owned call future; only its admission lane changes.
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
        let a = CodexCli::new(CliConfig::new("acct-codex"));
        let b = CodexCli::new(CliConfig::new("acct-codex"));
        assert!(Arc::ptr_eq(&a.inner.account, &b.inner.account));
        assert!(Arc::ptr_eq(
            &a.inner.account.windows,
            &b.inner.account.windows
        ));
    }
}
