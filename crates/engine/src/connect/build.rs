//! What builds each kind of connector, the prices, and what starts an account's CLI to read
//! its plan windows or its commands, or to spend a reset.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use alpaa_connectors::{AnthropicApi, ApiConfig, ClaudeCodeCli, CodexCli, OpenAiApi, ServerApi};
use alpaa_core::{BoxFuture, Pick, Provider};

use super::{PlanLimits, cli_config};
use crate::config::{ConnectorConfig, ConnectorKind, Paths};
use crate::purge::Erase;
use crate::{Build, Factory, Pricer, demo};

/// Reads an account's plan and windows without a model call (docs/CONNECTORS.md §3); None: not
/// an account, or read within the given time already.
pub type PlanReader = Arc<
    dyn Fn(
            &ConnectorConfig,
            &Paths,
            Duration,
        ) -> BoxFuture<'static, Option<Result<PlanLimits, String>>>
        + Send
        + Sync,
>;

/// The accounts' own CLIs reading their plan windows: Claude Code's control protocol, Codex's
/// app server, agy's `/usage`.
pub fn plan_reader() -> PlanReader {
    Arc::new(
        |c: &ConnectorConfig,
         paths: &Paths,
         every: Duration|
         -> BoxFuture<'static, Option<Result<PlanLimits, String>>> {
            // Each kind builds its own settings, only when it reads.
            match c.kind {
                ConnectorKind::AnthropicAccount => {
                    let cli = ClaudeCodeCli::new(cli_config(c, paths));
                    Box::pin(async move { cli.limits(every).await })
                }
                ConnectorKind::ChatgptAccount => {
                    let cli = CodexCli::new(cli_config(c, paths));
                    Box::pin(async move { cli.limits(every).await })
                }
                // agy's own `/usage`, in the account's Gemini folder: no turn, nothing spent.
                ConnectorKind::GoogleAccount => {
                    let agent = crate::google::config(c, paths);
                    Box::pin(async move {
                        alpaa_connectors::antigravity::read_quota(&agent, every).await
                    })
                }
                _ => Box::pin(async { None }),
            }
        },
    )
}

/// Reads the commands an account's CLI announces in a conversation's folders, without a model
/// call (`slash::folders`); None: its CLI does not tell them.
pub type CommandReader = Arc<
    dyn Fn(
            &ConnectorConfig,
            &Paths,
            Vec<PathBuf>,
        )
            -> BoxFuture<'static, Option<Result<Vec<alpaa_connectors::OfferedCommand>, String>>>
        + Send
        + Sync,
>;

/// Claude Code reading its commands in a conversation's folders, with the user's settings and
/// the folders' own (`ClaudeCodeCli::commands_in`).
pub fn command_reader() -> CommandReader {
    Arc::new(
        |c: &ConnectorConfig,
         paths: &Paths,
         folders: Vec<PathBuf>|
         -> BoxFuture<'static, Option<Result<Vec<alpaa_connectors::OfferedCommand>, String>>> {
            match c.kind {
                ConnectorKind::AnthropicAccount => {
                    let cli = ClaudeCodeCli::new(cli_config(c, paths));
                    Box::pin(async move { Some(cli.commands_in(&folders).await) })
                }
                _ => Box::pin(async { None }),
            }
        },
    )
}

/// Codex's app server spending a ChatGPT account's banked reset (`resets`).
pub fn reset_spender() -> crate::resets::ResetSpender {
    Arc::new(
        |c: &ConnectorConfig,
         paths: &Paths,
         key: String|
         -> BoxFuture<'static, Result<alpaa_connectors::ResetSpent, String>> {
            let cli = CodexCli::new(cli_config(c, paths));
            Box::pin(async move { cli.use_reset(&key).await })
        },
    )
}

/// Each account's CLI erasing the sessions of conversations deleted for good (`purge`): Claude
/// Code's in the store the Claude accounts share (and an account's own, not joined yet), Codex's
/// threads through its own app server, agy's in the Google account's folder. Other connectors
/// keep no session. The sessions no conversation names (`Erase::Unnamed`): Codex's, through its
/// app server, those a1pa made only (agy's go by the engine's own pass; Claude Code's share the
/// user's folder, where nothing tells a1pa's apart); then the free pages Codex keeps in that
/// account's databases go back to the disk (`CodexCli::reclaim_space`).
pub fn session_eraser() -> crate::purge::SessionEraser {
    Arc::new(
        |c: &ConnectorConfig,
         paths: &Paths,
         erase: Erase|
         -> BoxFuture<'static, Result<usize, String>> {
            let ids = match erase {
                Erase::Sessions(ids) => ids,
                Erase::Unnamed {
                    named,
                    before,
                    leaving,
                } => {
                    if c.kind != ConnectorKind::ChatgptAccount {
                        return Box::pin(async { Ok(0) });
                    }
                    let cli = CodexCli::new(cli_config(c, paths));
                    return Box::pin(async move {
                        let gone = cli.delete_unnamed_threads(&named, before).await;
                        // Once a pass, its app server gone: the room Codex keeps for what it
                        // deleted goes back to the disk, whether this deletion went or not.
                        cli.reclaim_space(move || leaving()).await;
                        gone.map_err(|e| e.to_string())
                    });
                }
            };
            match c.kind {
                ConnectorKind::AnthropicAccount => {
                    // Owned: the folders go to the blocking task.
                    let mut stores: Vec<PathBuf> = super::default_account_dir(c.kind, paths)
                        .map(|user| user.join("projects"))
                        .into_iter()
                        .collect();
                    let own = super::account_dir(c, paths).join("projects");
                    if std::fs::symlink_metadata(&own).is_ok_and(|m| m.is_dir()) {
                        stores.push(own);
                    }
                    Box::pin(async move {
                        tokio::task::spawn_blocking(move || {
                            let mut gone = 0;
                            for store in &stores {
                                gone += alpaa_connectors::erase_claude_sessions(store, &ids)
                                    .map_err(|e| e.to_string())?;
                            }
                            Ok(gone)
                        })
                        .await
                        .map_err(|e| e.to_string())?
                    })
                }
                ConnectorKind::ChatgptAccount => {
                    let cli = CodexCli::new(cli_config(c, paths));
                    Box::pin(
                        async move { cli.delete_threads(ids).await.map_err(|e| e.to_string()) },
                    )
                }
                ConnectorKind::GoogleAccount => {
                    let dir = super::account_dir(c, paths);
                    Box::pin(async move {
                        tokio::task::spawn_blocking(move || {
                            ids.iter()
                                .filter(|id| alpaa_connectors::antigravity::erase(&dir, id))
                                .count()
                        })
                        .await
                        .map_err(|e| e.to_string())
                    })
                }
                _ => Box::pin(async { Ok(0) }),
            }
        },
    )
}

/// Has a ChatGPT account's Codex make an image (`CodexCli::make_image`, docs/CONNECTORS.md
/// §6.19).
pub type ImageMaker = Arc<
    dyn Fn(
            &ConnectorConfig,
            &Paths,
            alpaa_connectors::image_gen::CodexImage,
        ) -> BoxFuture<
            'static,
            Result<alpaa_connectors::image_gen::Made, alpaa_connectors::image_gen::Unmade>,
        > + Send
        + Sync,
>;

/// The account's own Codex making an image, with its own image tool.
pub fn image_maker() -> ImageMaker {
    Arc::new(|c: &ConnectorConfig, paths: &Paths, ask| {
        let cli = CodexCli::new(cli_config(c, paths));
        Box::pin(async move { cli.make_image(&ask).await })
    })
}

/// Builds every kind of connector. The demo one exists only for a demo run (`demo`: a scenario
/// for screenshots): a demo connector left in the user's settings never answers. On a demo run,
/// the accounts and agents answer as the demo connector does: no program of the user's starts.
pub fn factory(demo: bool) -> Factory {
    let real: Factory = Arc::new(
        |c: &ConnectorConfig, paths: &Build| -> Option<Arc<dyn Provider>> {
            let api = |key: &String| {
                // Anthropic's hour only: OpenAI's twelve hours, measured, cost more than its
                // thirty minutes for background calls (docs/CONNECTORS.md §6.20).
                let long = c.kind == ConnectorKind::AnthropicApi && paths.long_cache;
                let cfg = ApiConfig::new(key.clone()).with_long_cache(long);
                match &c.base_url {
                    Some(url) => cfg.with_base_url(url.clone()),
                    None => cfg,
                }
            };
            match c.kind {
                ConnectorKind::AnthropicApi => c
                    .key
                    .as_ref()
                    .map(|k| Arc::new(AnthropicApi::new(api(k))) as Arc<dyn Provider>),
                ConnectorKind::OpenaiApi => c
                    .key
                    .as_ref()
                    .map(|k| Arc::new(OpenAiApi::new(api(k))) as Arc<dyn Provider>),
                // Its coding agent in the shell the settings say (docs/CONNECTORS.md §6.10).
                ConnectorKind::AnthropicAccount => Some(Arc::new(ClaudeCodeCli::new(
                    cli_config(c, paths).with_shell(crate::shell::for_cli()),
                )) as Arc<dyn Provider>),
                // An account in a folder of its own shares the user's Codex setup (its MCP
                // servers, instructions, rules), its login aside (`cli_config`).
                ConnectorKind::ChatgptAccount => {
                    Some(Arc::new(CodexCli::new(cli_config(c, paths))) as Arc<dyn Provider>)
                }
                ConnectorKind::Server => {
                    Some(Arc::new(ServerApi::new(crate::servers::config(c))) as Arc<dyn Provider>)
                }
                // Pi and OpenCode's server speak their own protocols; any other agent the
                // Agent Client Protocol.
                ConnectorKind::Agent => {
                    let config = crate::agents::config(c);
                    Some(match c.agent.as_ref().and_then(|a| a.protocol) {
                        Some(crate::config::AgentProtocol::Pi) => {
                            Arc::new(alpaa_connectors::PiAgent::new(config)) as Arc<dyn Provider>
                        }
                        Some(crate::config::AgentProtocol::OpenCode) => {
                            Arc::new(alpaa_connectors::OpenCodeAgent::new(config))
                        }
                        None => Arc::new(alpaa_connectors::AcpAgent::new(config)),
                    })
                }
                // agy over the protocol, in the account's own Gemini folder. Shared: the engine
                // and each call's task hold the provider.
                ConnectorKind::GoogleAccount => Some(Arc::new(alpaa_connectors::AcpAgent::new(
                    crate::google::config(c, paths),
                )) as Arc<dyn Provider>),
                ConnectorKind::Demo => None,
            }
        },
    );
    if !demo {
        return real;
    }
    let demo = demo::factory(Duration::from_millis(18), Some(real));
    // Built once: what every account and agent of a scenario answers through.
    let stand_in = demo::connector();
    Arc::new(move |c: &ConnectorConfig, paths: &Build| {
        // A scenario never starts the user's CLIs or agents: they answer as the demo does.
        let runs_a_program = c.kind.is_account() || c.kind == ConnectorKind::Agent;
        demo(if runs_a_program { &stand_in } else { c }, paths)
    })
}

/// A request's cost in micro-USD (0 for what has no public price: accounts, demo). The web
/// searches a key's API ran cost their fixed price even on a model whose tokens have none.
pub fn pricer() -> Pricer {
    Arc::new(|pick: &Pick, usage| {
        alpaa_connectors::cost(
            &pick.model,
            pick.speed.as_deref(),
            usage,
            alpaa_connectors::Day::today(),
        )
        .unwrap_or_else(|| alpaa_connectors::searches_cost(usage))
    })
}
