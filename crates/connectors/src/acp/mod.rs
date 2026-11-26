//! Other coding agents, driven through the Agent Client Protocol (JSON-RPC on the agent's
//! stdio, docs/CONNECTORS.md §1.4): the user's own CLI, set up by them, signed in its own way.
//!
//! Each call starts the agent in the conversation's first folder (a chat: a steady empty one)
//! and opens a session: a new one each call with Smart-Compact on, our system prompt word for
//! word in its opening when the agent takes one (else at the head of the prompt), before the
//! view, the turn and its messages; with Smart-Compact off, the conversation's own session,
//! gone on with (docs/MEMORY.md §9 bis). Our memory's tools reach it through the local MCP
//! server, when it takes one over HTTP. It works with its own tools; its permission requests go
//! to the mode or the user (`ask`). Its process is one per call, guarded as the other CLIs' are.

pub mod antigravity;
pub(crate) mod ask;
mod call;
mod caps;
mod close;
mod kept;
mod ledger;
mod prompt;
mod quota;
mod read;
mod run;
mod sign;
mod summaries;
pub(crate) mod update;

use std::path::PathBuf;
use std::sync::Arc;

use alpaa_core::{Ask, BoxFuture, CacheCaps, Caps, End, Event, ImageCaps, Mode, Provider, Stop};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender};
use tokio_util::sync::CancellationToken;

pub use call::DEFAULT;
pub use read::{AgentFacts, AgentModel, AgentProfile, ReadFailure, read_agent};
pub use sign::sign_in;

use crate::platform;

/// The context window of an agent's models, in tokens, which the protocol does not tell: a
/// coding agent runs a model of its own choosing, each of them with at least this much today,
/// and keeps its own context besides. The view (64 to 128 KB) fits well within it.
pub(crate) const CONTEXT: u64 = 128_000;

/// How long an agent's provider keeps an unused cache entry, which the protocol does not tell:
/// the shortest of the providers' (a shorter one only waits less in the single flight).
pub(crate) const TTL_MS: u64 = 5 * 60 * 1000;

/// Calls at once on one agent: each is a process of its own.
pub(crate) const JOBS: u32 = 8;

/// The modes an agent works in: the user's answers apply to what it asks, and no review of
/// the agent's own approves routine actions for the user (no Auto).
pub(crate) const MODES: [Mode; 4] = [Mode::Plan, Mode::Supervised, Mode::Edits, Mode::Full];

/// An agent and how it starts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AcpConfig {
    /// Its name, in what the user reads of it ("Gemini CLI").
    pub name: String,
    /// The program, as the user typed it: a name found on the PATH, or a path.
    pub command: String,
    pub args: Vec<String>,
    /// Variables of the user's own, added to the app's environment.
    pub env: Vec<(String, String)>,
    /// Whether it takes images, as it told when read.
    pub images: bool,
    /// A Google account: Antigravity's CLI in the account's own Gemini folder, sharing the user's
    /// setup (`antigravity`); None: an agent as the user set it up.
    pub antigravity: Option<antigravity::Antigravity>,
}

impl AcpConfig {
    /// The program to start; None: not found.
    pub fn program(&self) -> Option<PathBuf> {
        platform::program(&self.command)
    }
}

/// An agent through the Agent Client Protocol.
pub struct AcpAgent {
    config: Arc<AcpConfig>,
}

impl AcpAgent {
    pub fn new(config: AcpConfig) -> AcpAgent {
        AcpAgent {
            config: Arc::new(config),
        }
    }
}

impl Provider for AcpAgent {
    fn caps(&self, model: &str) -> Caps {
        // A Google account's models are documented by their makers; an agent's are not told.
        let context = self
            .config
            .antigravity
            .as_ref()
            .and_then(|_| antigravity::context(model))
            .unwrap_or(CONTEXT);
        Caps {
            vision: self.config.images,
            // Our memory's tools, through the local MCP server.
            tools: true,
            reasoning: false,
            context,
            cache: CacheCaps {
                explicit: false,
                marks: 0,
                lookback: 0,
                ttl_ms: TTL_MS,
            },
            concurrency: JOBS,
            images: ImageCaps::ANY,
            pdf_bytes: 0,
        }
    }

    fn modes(&self, _model: &str) -> &'static [Mode] {
        &MODES
    }

    // A session per conversation while Smart-Compact is off: loaded again when the agent can,
    // else a new one handed what it should know.
    fn sessions(&self) -> bool {
        true
    }

    fn call(
        &self,
        ask: Ask,
        events: UnboundedSender<Event>,
        mut inbox: UnboundedReceiver<alpaa_core::Input>,
        stop: CancellationToken,
    ) -> BoxFuture<'static, End> {
        // Shared: the call outlives this borrow.
        let config = Arc::clone(&self.config);
        Box::pin(async move {
            let mut end = run::turn(&config, &ask, &events, &mut inbox, &stop).await;
            if stop.is_cancelled() && end.stop != Some(Stop::Lost) {
                let left = std::mem::take(&mut end.left);
                end = End::failed(Stop::Lost, "Stopped.");
                end.left = left;
            }
            end
        })
    }
}
