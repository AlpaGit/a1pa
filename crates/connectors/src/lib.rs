//! Connectors: one `Provider` per way of reaching a model (docs/CONNECTORS.md).
//!
//! - [`AnthropicApi`] and [`OpenAiApi`] run our own agent loop over the Messages and Responses
//!   APIs: streamed, tools run
//!   through [`alpaa_core::ToolHost::call`], messages sent mid-call follow the next tool results,
//!   passing failures asked again `TRIES` times, cache marks mapped per provider, and single
//!   flight per cached prefix ([`Flights`], docs/MEMORY.md §6). Each reads its key's model list
//!   at rest (`read_models`), which then tells what a model the catalog does not know can do.
//! - [`ServerApi`] runs the same loop against a server of the user's own: Chat Completions,
//!   Responses or Messages, at its own base URL, with its own headers and model settings.
//! - [`ClaudeCodeCli`] and [`CodexCli`] drive the official, unmodified CLIs of a signed-in
//!   account: a native session per conversation, our tools through the local MCP
//!   server, an environment stripped of API keys, one config dir per account, and a single
//!   flight of authentication per account ([`AuthGate`], docs/CONNECTORS.md §5.1).
//!
//! Failures are sorted into [`alpaa_core::Stop`]: `Auth` (never retried like an outage),
//! `Limit` (a usage limit or exhausted credit), `Down` (the provider or network, after
//! retries), `Fail` (the model's answer failed: its input's doing), `Lost` (stopped). A request
//! the provider rejects for good fails a turn or another foreground call (`classify`).
//!
//! No GPUI, no storage. Everything runs on the engine's tokio runtime.

mod acp;
mod agent;
mod anthropic;
pub mod bench;
mod classify;
mod cli;
mod fetch;
mod flight;
mod gate;
pub mod google;
pub mod image_gen;
mod images;
mod limits;
mod listed;
pub mod mcp_client;
mod models;
mod openai;
mod opencode;
mod pi;
mod platform;
mod price;
mod reset;
mod server;
mod sse;

pub use acp::antigravity;
pub use acp::{
    AcpAgent, AcpConfig, AgentFacts, AgentModel, AgentProfile, DEFAULT as AGENT_DEFAULT_MODEL,
    ReadFailure, read_agent, sign_in as sign_in_agent,
};
pub use anthropic::AnthropicApi;
pub use classify::{signed_out, too_long};
pub use cli::answer::{Answer, version_answer};
pub use cli::claude::ClaudeCodeCli;
pub use cli::codex::CodexCli;
pub use cli::codex_limits::{ResetOutcome, ResetSpent};
pub use cli::manifest;
pub use cli::manifest::{Cli, Manifest, Update, Version};
pub use cli::offer::{Offer, OfferedCommand, OfferedModel, OfferedSpeed};
pub use cli::plan::PlanLimits;
pub use cli::{
    AccountStatus, CliConfig, HOOK_ARG, HOOK_DIR, INSIDE, LoginCommand, OUTSIDE, Shell as CliShell,
    plain_output, scratch_settled, tidy_scratch,
};
pub use cli::{Joined, erase_claude_sessions, join_claude_sessions};
pub use fetch::{Conditional, fetch, fetch_each, get_bearer, get_if_changed, put_json_bearer};
pub use flight::Flights;
pub use gate::AuthGate;
pub use listed::ListFailure;
pub use models::{ANTHROPIC, CLAUDE_CODE, CODEX, EFFORTS, Model, OPENAI};
pub use openai::OpenAiApi;
pub use opencode::{OpenCodeAgent, is_local as opencode_is_local, read_opencode};
pub use pi::{PiAgent, read_pi};
pub use platform::hold::{Apart, Finished, Hold, end_held, start_apart};
pub use platform::machine;
pub use platform::program as find_program;
pub use platform::{
    GUARD_ARG, a1pa_env, add_deep_root, adopt_process_group, bench_held, bench_holds, bench_let_go,
    deep_env, end_guarded_process, end_tree, env_var, guard_process, guard_process_for,
    guard_watchdog, login_env, release_process, serve_guard, set_login_env, vars_os as env_vars,
};
pub use price::{
    Day, Rate, UnitRate, cost, price_day, rate, resolve_model, searches_cost, speed_times,
    speed_times_for,
};
pub use server::{
    CacheStyle, KeyCheck, ListedModel, Protocol, ServerApi, ServerConfig, ServerModel,
    UNKNOWN_CONTEXT, check_key, list_models,
};

/// An API connector's settings, as the user entered them.
#[derive(Clone)]
pub struct ApiConfig {
    /// The API key, used only for this connector (never read from the environment).
    pub key: String,
    /// The API's root, up to and including its version (`https://api.anthropic.com/v1`);
    /// `None`: the provider's own. Lets a compatible endpoint, or a test server, stand in.
    pub base_url: Option<String>,
    /// The cache kept longer where the provider offers it, at a dearer write (docs/CONNECTORS.md
    /// §6.20): an hour on Anthropic's API, twelve hours on OpenAI's. Off by default.
    pub long_cache: bool,
}

impl ApiConfig {
    pub fn new(key: impl Into<String>) -> ApiConfig {
        ApiConfig {
            key: key.into(),
            base_url: None,
            long_cache: false,
        }
    }

    pub fn with_base_url(mut self, url: impl Into<String>) -> ApiConfig {
        self.base_url = Some(url.into());
        self
    }

    pub fn with_long_cache(mut self, long: bool) -> ApiConfig {
        self.long_cache = long;
        self
    }
}

/// The key never reaches a log.
impl std::fmt::Debug for ApiConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ApiConfig")
            .field("key", &"<hidden>")
            .field("base_url", &self.base_url)
            .field("long_cache", &self.long_cache)
            .finish()
    }
}

/// What a connector could not even set up.
#[derive(Debug, thiserror::Error)]
pub enum ConnectorError {
    #[error("{0} was not found: install it, or set its path in this connector's settings")]
    Missing(&'static str),
}
