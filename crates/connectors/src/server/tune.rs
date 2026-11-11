//! The Responses and Messages wires as a server of the user's own takes them: its base URL,
//! its key or none, its headers, how long it may stay silent, and only what the model's settings
//! ask for. The provider's own fields a model was not described with (thinking, efforts, cache
//! marks, a speed, tools) are left out of the request rather than refused by the server; a speed it
//! was declared with goes in the protocol's own field (`service_tier`, `speed`).

use std::sync::Arc;
use std::time::Duration;

use alpaa_core::{Ask, ImageCaps, ToolSpec, Usage};
use serde_json::{Value, json};

use super::{CacheStyle, Server, UNKNOWN_MAX_OUTPUT};
use crate::agent::wire::{Item, Live, Step, Wire};

/// The protocol a wire is tuned for (Chat Completions has a wire of its own, `chat`).
#[derive(Clone, Copy)]
pub(crate) enum Tuning {
    Responses,
    Messages,
}

pub(crate) struct Tuned<W> {
    inner: W,
    tuning: Tuning,
    server: Arc<Server>,
}

impl<W> Tuned<W> {
    pub(crate) fn new(inner: W, tuning: Tuning, server: Arc<Server>) -> Tuned<W> {
        Tuned {
            inner,
            tuning,
            server,
        }
    }
}

/// Every `cache_control` taken out, however deep.
fn unmark(v: &mut Value) {
    match v {
        Value::Object(map) => {
            map.remove("cache_control");
            map.remove("prompt_cache_breakpoint");
            map.values_mut().for_each(unmark);
        }
        Value::Array(list) => list.iter_mut().for_each(unmark),
        _ => {}
    }
}

impl<W: Wire> Wire for Tuned<W> {
    type State = W::State;

    const IDLE: Duration = super::IDLE;
    const TTL: Duration = super::UNKNOWN_TTL;
    const PATH: &'static str = W::PATH;
    /// None of its own: a server's settings always give one.
    const BASE: &'static str = "";

    fn idle(&self) -> Duration {
        self.server.idle
    }

    fn needs_key(&self) -> bool {
        false
    }

    fn repair(&self, model: &str, why: &str) -> bool {
        self.server.repair(model, why)
    }

    fn headers(&self, key: &str, ask: &Ask) -> Vec<(&'static str, String)> {
        let mut out = self.inner.headers(key, ask);
        // A speed the model was not declared with: not even its beta header.
        let speed = self
            .server
            .speed(&ask.pick.model, ask.pick.speed.as_deref());
        // No key, no auth header; a header the user set replaces the protocol's own.
        out.retain(|(name, value)| {
            let unkeyed = key.is_empty() && matches!(*name, "authorization" | "x-api-key");
            let undeclared = speed.is_none() && *name == "anthropic-beta" && value.contains("fast");
            !unkeyed && !undeclared && !self.server.replaces(name)
        });
        out
    }

    fn extra(&self) -> &[(String, String)] {
        &self.server.headers
    }

    fn body(
        &self,
        ask: &Ask,
        items: &[Item],
        tools: &[ToolSpec],
        max: u64,
    ) -> Result<Value, String> {
        let model = self.server.model(&ask.pick.model);
        let speed = self
            .server
            .speed(&ask.pick.model, ask.pick.speed.as_deref());
        let known = matches!(speed, Some(alpaa_core::FAST | alpaa_core::ULTRAFAST));
        let mut body = if ask.pick.speed.is_some() && !known {
            // Cloned without its speed, for a speed of the server's own word (or none declared),
            // which the provider's own wire would refuse: rare, and once per request.
            let mut plain = ask.clone();
            plain.pick.speed = None;
            self.inner.body(&plain, items, tools, max)?
        } else {
            self.inner.body(ask, items, tools, max)?
        };
        let Some(map) = body.as_object_mut() else {
            return Ok(body);
        };
        if !model.tools {
            map.remove("tools");
        }
        match self.tuning {
            Tuning::Messages => {
                let max = model.max_output.unwrap_or(UNKNOWN_MAX_OUTPUT);
                map.insert("max_tokens".into(), json!(max));
                // Anthropic's own streaming of tool inputs, which no other server knows.
                if let Some(Value::Array(defs)) = map.get_mut("tools") {
                    defs.iter_mut()
                        .filter_map(Value::as_object_mut)
                        .for_each(|d| drop(d.remove("eager_input_streaming")));
                }
                if !model.reasoning {
                    map.remove("thinking");
                    map.remove("output_config");
                }
                match speed {
                    Some(s) => map.insert("speed".into(), json!(s)),
                    None => map.remove("speed"),
                };
            }
            Tuning::Responses => {
                match speed {
                    Some(s) => map.insert("service_tier".into(), json!(s)),
                    None => map.remove("service_tier"),
                };
                // As for Chat Completions: not when it fills the whole window.
                match model
                    .max_output
                    .filter(|&max| model.context.is_none_or(|c| max < c))
                {
                    Some(max) => map.insert("max_output_tokens".into(), json!(max)),
                    None => map.remove("max_output_tokens"),
                };
                if !model.reasoning {
                    map.remove("reasoning");
                }
                if model.cache != CacheStyle::Explicit {
                    map.remove("prompt_cache_options");
                }
            }
        }
        if model.cache != CacheStyle::Explicit {
            unmark(&mut body);
        }
        Ok(body)
    }

    fn start(&self, ask: &Ask) -> Self::State {
        self.inner.start(ask)
    }

    fn read(&self, st: &mut Self::State, ev: &Value, live: &mut Live) -> bool {
        self.inner.read(st, ev, live)
    }

    fn ended(&self, st: &Self::State, sentinel: bool) -> bool {
        self.inner.ended(st, sentinel)
    }

    fn begun(&self, ev: &Value) -> bool {
        self.inner.begun(ev)
    }

    fn step(&self, st: &mut Self::State) -> Step {
        self.inner.step(st)
    }

    fn usage(&self, st: &Self::State) -> Usage {
        self.inner.usage(st)
    }

    fn speed(&self, st: &Self::State) -> Option<Option<String>> {
        self.inner.speed(st)
    }

    fn images(&self, _model: &str) -> ImageCaps {
        ImageCaps::ANY
    }

    fn said(&self, text: &str) -> Option<Vec<Value>> {
        self.inner.said(text)
    }
}
