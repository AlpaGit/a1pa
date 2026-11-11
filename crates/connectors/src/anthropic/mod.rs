//! The API Anthropic connector: the Messages API, streamed, with adaptive thinking summarized
//! and fast mode as the `fast` speed.
//!
//! Cache: the system prompt carries `cache_control`, and so does each marked block; a marked
//! end also sets the top-level `cache_control`, which then follows the tool loop's growing tail
//! (Anthropic counts it apart: four in all per request). What every call shares (tools, system)
//! stays cached whatever its view does, so a view written anew writes only itself.
//!
//! A stream builds blocks from pieces; `tool_use` and `end_turn` end a step, `pause_turn` asks
//! again, an `error` event is passing. It pings while the model thinks, so 5 silent minutes
//! mean it is dead.

use std::sync::Arc;
use std::time::Duration;

use alpaa_core::{Ask, BoxFuture, Caps, End, Event, ImageCaps, Provider, Say, ToolSpec, Usage};
use serde_json::Value;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender};
use tokio_util::sync::CancellationToken;

mod body;
mod read;

pub(crate) use body::{content, image};
pub(crate) use read::{State, live};

use crate::agent::Api;
use crate::agent::wire::{Item, Live, Step, Wire};
use crate::listed::{self, ListFailure, Said, Told};
use crate::server::{ListedModel, Protocol, UNKNOWN_MAX_OUTPUT};
use crate::{ApiConfig, Flights, models};

const FAST: &str = "fast-mode-2026-02-01";

/// An Anthropic API key's connector.
pub struct AnthropicApi {
    api: Arc<Api<Anthropic>>,
    /// What the key's provider listed: a model the catalog does not know goes by it.
    said: Arc<Said>,
}

impl AnthropicApi {
    pub fn new(config: ApiConfig) -> AnthropicApi {
        AnthropicApi::with_flights(config, Flights::shared())
    }

    /// With its own single-flight cache (tests).
    pub fn with_flights(config: ApiConfig, flights: Arc<Flights>) -> AnthropicApi {
        let said = Said::of(listed::base(&config, Anthropic::BASE), &config.key);
        // Shared: the wire reads the list for its requests, the connector for `caps`.
        let wire = Anthropic {
            said: Some(Arc::clone(&said)),
        };
        AnthropicApi {
            api: Arc::new(Api::new(wire, config, flights)),
            said,
        }
    }

    /// The models the key's provider lists (`GET /v1/models`, every page in one: `limit=1000`),
    /// with what it says of each; kept for every connector on the key. Nothing generated, nothing
    /// billed. An error says why, in the provider's or the network's words, and whether it
    /// refused.
    pub async fn read_models(config: &ApiConfig) -> Result<Arc<[ListedModel]>, ListFailure> {
        listed::read(config, Anthropic::BASE, Protocol::Messages).await
    }

    /// Hands the key's connectors the list an earlier run read, until this run reads one.
    pub fn keep_models(config: &ApiConfig, list: Arc<[ListedModel]>) {
        listed::keep(config, Anthropic::BASE, list);
    }
}

impl Provider for AnthropicApi {
    fn caps(&self, model: &str) -> Caps {
        models::anthropic(model, self.said.told(model))
    }

    fn call(
        &self,
        ask: Ask,
        events: UnboundedSender<Event>,
        inbox: UnboundedReceiver<Say>,
        stop: CancellationToken,
    ) -> BoxFuture<'static, End> {
        Box::pin(self.api.clone().run(ask, events, inbox, stop))
    }
}

/// The Messages wire.
#[derive(Default)]
pub(crate) struct Anthropic {
    /// An API key's list: a model the catalog does not know is asked for as it says (its most
    /// output, thinking only if it takes it), else as the servers' safe values. None: a server's
    /// wire, whose settings say it (`server::tune`).
    said: Option<Arc<Said>>,
}

impl Wire for Anthropic {
    fn said(&self, text: &str) -> Option<Vec<serde_json::Value>> {
        Some(vec![serde_json::json!({"type": "text", "text": text})])
    }

    type State = State;

    const IDLE: Duration = Duration::from_secs(300);
    const TTL: Duration = Duration::from_secs(300);
    const PATH: &'static str = "/messages";
    const BASE: &'static str = "https://api.anthropic.com/v1";

    fn headers(&self, key: &str, ask: &Ask) -> Vec<(&'static str, String)> {
        let mut out = vec![
            ("x-api-key", key.to_string()),
            ("anthropic-version", "2023-06-01".to_string()),
            ("content-type", "application/json".to_string()),
        ];
        if ask.pick.speed.as_deref() == Some("fast") {
            out.push(("anthropic-beta", FAST.to_string()));
        }
        out
    }

    fn body(
        &self,
        ask: &Ask,
        items: &[Item],
        tools: &[ToolSpec],
        max: u64,
    ) -> Result<Value, String> {
        let Some(said) = &self.said else {
            return body::body(ask, items, tools, max);
        };
        let model = ask.pick.model.as_str();
        let told = said.told(model);
        // Its own most output, as its provider says it; a model nobody describes: the servers'
        // guess, which a longer reply goes on past (`agent::cut`).
        let max = match told.max_output {
            Some(own) => max.min(own),
            None if models::known(models::ANTHROPIC, model) => max,
            None => max.min(UNKNOWN_MAX_OUTPUT),
        };
        let mut body = body::body(ask, items, tools, max)?;
        if let Some(map) = body.as_object_mut() {
            if !models::anthropic(model, told).reasoning {
                map.remove("thinking");
            }
            // An effort only for a model the list or the catalog says takes one.
            if !told
                .efforts
                .unwrap_or(models::known(models::ANTHROPIC, model))
            {
                map.remove("output_config");
            }
        }
        Ok(body)
    }

    fn start(&self, _ask: &Ask) -> State {
        State::default()
    }

    fn read(&self, st: &mut State, ev: &Value, out: &mut Live) -> bool {
        read::read(st, ev, out)
    }

    fn begun(&self, ev: &Value) -> bool {
        ev["type"] == "message_start"
    }

    fn step(&self, st: &mut State) -> Step {
        read::step(st)
    }

    fn images(&self, model: &str) -> ImageCaps {
        // The API's own limits, the same for every model it serves.
        models::anthropic(model, Told::default()).images
    }

    fn usage(&self, st: &State) -> Usage {
        st.usage
    }

    fn speed(&self, st: &State) -> Option<Option<String>> {
        let said = st.speed.as_deref()?;
        Some((said == alpaa_core::FAST).then(|| said.to_string()))
    }
}
