//! A server of the user's own (docs/CONNECTORS.md §1.3): any endpoint that speaks OpenAI's Chat
//! Completions, OpenAI's Responses or Anthropic's Messages, set up entirely by the user: where it
//! is, its key (a server on the machine often takes none), its protocol, headers of its own, how
//! long it may stay silent, and what each of its models can do. Nothing here goes by the
//! server's name (AGENTS.md §6): what a model can do comes from its settings, which a preset or
//! the server's model list filled, or from safe values.
//!
//! - `chat`: the Chat Completions wire, written for servers of every kind;
//! - `tune`: the Responses and Messages wires as a server of this kind takes them;
//! - `list`: the server's model list (`/models`);
//! - `key`: a key checked when the user gives it, by that list.

pub(crate) mod chat;
mod key;
pub(crate) mod list;
mod parts;
mod think;
mod tune;

use std::sync::Arc;
use std::time::Duration;

use alpaa_core::{Ask, BoxFuture, CacheCaps, Caps, End, Event, ImageCaps, Provider};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender};
use tokio_util::sync::CancellationToken;

pub(crate) use key::{BAD_KEY, listed};
pub use key::{KeyCheck, check_key};
pub use list::{ListedModel, list_models};

use crate::agent::Api;
use crate::anthropic::Anthropic;
use crate::openai::OpenAi;
use crate::{ApiConfig, Flights};
use tune::{Tuned, Tuning};

/// What a server speaks.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Protocol {
    /// OpenAI's Chat Completions (`/chat/completions`): what most servers speak.
    #[default]
    Chat,
    /// OpenAI's Responses (`/responses`).
    Responses,
    /// Anthropic's Messages (`/messages`).
    Messages,
}

/// How a model's prompt cache works on its server.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CacheStyle {
    /// The server reuses a prefix it saw on its own: nothing to mark.
    #[default]
    Implicit,
    /// Marks end cache entries (`cache_control`, as Anthropic's models take them behind a
    /// server that passes them on).
    Explicit,
}

/// A model of a server and what it can do; what nobody told is `None`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ServerModel {
    pub id: String,
    /// Its context window, in tokens.
    pub context: Option<u64>,
    /// The most tokens it writes in one response.
    pub max_output: Option<u64>,
    pub vision: bool,
    pub tools: bool,
    pub reasoning: bool,
    /// The efforts it takes, least first, as its server names them (none: it takes none).
    pub efforts: Vec<String>,
    /// The speeds it runs at beyond its normal one, as its server names them: what the request
    /// asks for in the protocol's own field (none: normal only).
    pub speeds: Vec<String>,
    pub cache: CacheStyle,
}

/// What a model can do, as a request needs it: its settings, or safe values for a model nobody
/// described (typed by hand, or since gone from the server's list): tools on (the memory's zoom
/// needs them, and today's chat models take them), nothing else assumed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Facts {
    pub context: Option<u64>,
    pub max_output: Option<u64>,
    pub vision: bool,
    pub tools: bool,
    pub reasoning: bool,
    pub cache: CacheStyle,
}

/// The context assumed for a model nobody described: the floor of today's chat models (a model
/// that holds less is set by hand, and a model given less than it holds gets a coarser view of
/// the same memory, never an error: docs/MEMORY.md §7).
pub const UNKNOWN_CONTEXT: u64 = 32_768;

/// The most tokens a Messages response is asked for when nobody told the model's own: the
/// protocol requires a number, every chat model of today writes at least this many, and a reply
/// that needs more goes on in the next request (`agent::cut`): a low guess costs a request,
/// never a reply.
pub(crate) const UNKNOWN_MAX_OUTPUT: u64 = 8192;

/// A cache entry's life assumed when nobody told it: the shortest of the services this was
/// written for (a shorter guess only makes single flight wait less).
const UNKNOWN_TTL: Duration = Duration::from_secs(300);

/// How long a server may stay silent by default: as long as a reasoning model that streams
/// nothing while it thinks (OpenAI's, the longest of the connectors), which also covers a
/// server on the machine loading its model before the first word.
const IDLE: Duration = Duration::from_secs(1200);

/// A server's settings, as the user entered them.
// Clone: the engine builds a connector from its settings and keeps them.
#[derive(Clone, Debug)]
pub struct ServerConfig {
    /// The key (may be empty) and the base URL, up to and including its version.
    pub api: ApiConfig,
    pub protocol: Protocol,
    /// Headers of the user's own, sent with every request (a name the protocol already sends
    /// replaces it).
    pub headers: Vec<(String, String)>,
    /// Silent this long, a response is dead; None: the default.
    pub idle: Option<Duration>,
    pub models: Vec<ServerModel>,
    /// Chat Completions: asks for the usage at the end of a stream (`stream_options`). Off for
    /// a server that refuses a field it lacks and sends its usage anyway.
    pub usage_option: bool,
    /// How many calls may run on it at once.
    pub jobs: u32,
}

/// What every request of a server shares.
pub(crate) struct Server {
    pub(crate) headers: Vec<(String, String)>,
    pub(crate) idle: Duration,
    pub(crate) models: Vec<ServerModel>,
    usage_option: bool,
    jobs: u32,
    /// What the server refused and is no longer sent (`repair`): the models that take no tools,
    /// and whether `stream_options` goes. Learned once per run of the app, at the price of one
    /// refused request.
    no_tools: std::sync::Mutex<Vec<String>>,
    no_usage_option: std::sync::atomic::AtomicBool,
}

impl Server {
    /// What `id` can do (`Facts`), less what the server refused.
    pub(crate) fn model(&self, id: &str) -> Facts {
        let refused = self
            .no_tools
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .iter()
            .any(|m| m == id);
        let facts = match self.models.iter().find(|m| m.id == id) {
            Some(m) => Facts {
                context: m.context,
                max_output: m.max_output,
                vision: m.vision,
                tools: m.tools,
                reasoning: m.reasoning,
                cache: m.cache,
            },
            None => Facts {
                context: None,
                max_output: None,
                vision: false,
                tools: true,
                reasoning: false,
                cache: CacheStyle::Implicit,
            },
        };
        Facts {
            tools: facts.tools && !refused,
            ..facts
        }
    }

    /// The speed to ask `id` for: the one picked, when its settings declare it (else none: a
    /// speed it was not described with is left out, never refused).
    pub(crate) fn speed<'a>(&self, id: &str, picked: Option<&'a str>) -> Option<&'a str> {
        let picked = picked?;
        self.models
            .iter()
            .any(|m| m.id == id && m.speeds.iter().any(|s| s == picked))
            .then_some(picked)
    }

    /// Whether a Chat Completions stream asks for its usage.
    pub(crate) fn usage_option(&self) -> bool {
        self.usage_option
            && !self
                .no_usage_option
                .load(std::sync::atomic::Ordering::Relaxed)
    }

    /// A request refused for a field the server lacks (tools for a model that takes none,
    /// `stream_options`): it is no longer sent, and the request goes again at once (principle
    /// zero: the user has nothing to switch off). True if something was taken out.
    pub(crate) fn repair(&self, model: &str, why: &str) -> bool {
        let lower = why.to_ascii_lowercase();
        if lower.contains("stream_options") && self.usage_option() {
            self.no_usage_option
                .store(true, std::sync::atomic::Ordering::Relaxed);
            tracing::info!("{model}: the server refuses stream_options: no longer sent");
            return true;
        }
        let tools = lower.contains("tool")
            && [
                "support",
                "not allowed",
                "unsupported",
                "not enabled",
                "does not",
            ]
            .iter()
            .any(|w| lower.contains(w));
        if tools && self.model(model).tools {
            // Owned: the model's name outlives the request that taught it.
            self.no_tools
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .push(model.to_string());
            tracing::info!("{model}: the server says it takes no tools: sent without them");
            return true;
        }
        false
    }

    pub(crate) fn caps(&self, id: &str) -> Caps {
        let m = self.model(id);
        let explicit = m.cache == CacheStyle::Explicit;
        Caps {
            vision: m.vision,
            tools: m.tools,
            reasoning: m.reasoning,
            context: m.context.unwrap_or(UNKNOWN_CONTEXT),
            cache: CacheCaps {
                explicit,
                // Anthropic's models, the ones that take marks behind such a server: four.
                marks: if explicit { 4 } else { 0 },
                lookback: if explicit { 20 } else { 0 },
                ttl_ms: UNKNOWN_TTL.as_millis() as u64,
            },
            concurrency: self.jobs,
            // Nobody told its limits: images go as the memory made them (docs/MEMORY.md §2.5).
            images: ImageCaps::ANY,
            pdf_bytes: 0,
        }
    }

    /// Whether the user's headers replace one the protocol sends.
    pub(crate) fn replaces(&self, name: &str) -> bool {
        self.headers
            .iter()
            .any(|(n, _)| n.eq_ignore_ascii_case(name))
    }
}

enum Wired {
    Chat(Arc<Api<chat::Chat>>),
    Responses(Arc<Api<Tuned<OpenAi>>>),
    Messages(Arc<Api<Tuned<Anthropic>>>),
}

/// A server of the user's own, through the protocol it speaks.
pub struct ServerApi {
    server: Arc<Server>,
    wired: Wired,
}

impl ServerApi {
    pub fn new(config: ServerConfig) -> ServerApi {
        ServerApi::with_flights(config, Flights::shared())
    }

    /// With its own single-flight cache (tests).
    pub fn with_flights(config: ServerConfig, flights: Arc<Flights>) -> ServerApi {
        let server = Arc::new(Server {
            headers: config.headers,
            // A silence of no time would fail every request at once: it reads as unset.
            idle: config.idle.filter(|d| !d.is_zero()).unwrap_or(IDLE),
            models: config.models,
            usage_option: config.usage_option,
            jobs: config.jobs.max(1),
            no_tools: Default::default(),
            no_usage_option: Default::default(),
        });
        // Each wire shares the server's settings with the provider, which answers `caps`.
        let wired = match config.protocol {
            Protocol::Chat => Wired::Chat(Arc::new(Api::new(
                chat::Chat::new(Arc::clone(&server)),
                config.api,
                flights,
            ))),
            Protocol::Responses => Wired::Responses(Arc::new(Api::new(
                Tuned::new(OpenAi::default(), Tuning::Responses, Arc::clone(&server)),
                config.api,
                flights,
            ))),
            Protocol::Messages => Wired::Messages(Arc::new(Api::new(
                Tuned::new(Anthropic::default(), Tuning::Messages, Arc::clone(&server)),
                config.api,
                flights,
            ))),
        };
        ServerApi { server, wired }
    }
}

impl Provider for ServerApi {
    fn caps(&self, model: &str) -> Caps {
        self.server.caps(model)
    }

    fn call(
        &self,
        ask: Ask,
        events: UnboundedSender<Event>,
        inbox: UnboundedReceiver<alpaa_core::Input>,
        stop: CancellationToken,
    ) -> BoxFuture<'static, End> {
        // Each call owns a share of the connector, which outlives the borrow of `self`.
        match &self.wired {
            Wired::Chat(api) => Box::pin(Arc::clone(api).run(ask, events, inbox, stop)),
            Wired::Responses(api) => Box::pin(Arc::clone(api).run(ask, events, inbox, stop)),
            Wired::Messages(api) => Box::pin(Arc::clone(api).run(ask, events, inbox, stop)),
        }
    }
}
