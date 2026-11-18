//! The API OpenAI connector: the Responses API, streamed, `store` off.
//!
//! Reasoning keeps all turns (else a message handed mid-run drops it and misses the cache); the
//! speed is a service tier. A marked block is an explicit cache breakpoint; the end is cached
//! implicitly only if marked. A `server_error` is passing; a response cut by the output limit
//! goes on in the next request; a failed, otherwise incomplete or refused response fails.
//! Silent while it reasons, a stream is dead after 20 minutes.

use std::sync::Arc;
use std::time::Duration;

use alpaa_core::{
    Ask, BoxFuture, Caps, End, Event, ImageCaps, Img, Kind, Provider, ToolSpec, Usage,
};
use base64::Engine;
use serde_json::{Map, Value, json};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender};
use tokio_util::sync::CancellationToken;

use crate::agent::Api;
use crate::agent::wire::{Halt, Item, Live, Step, Use, Wire, parse};
use crate::listed::{self, ListFailure, Said, Told};
use crate::server::{ListedModel, Protocol};
use crate::{ApiConfig, Flights, models};

/// An OpenAI API key's connector (or any endpoint speaking the Responses API).
pub struct OpenAiApi {
    api: Arc<Api<OpenAi>>,
    /// What the key's provider listed: a model the catalog does not know goes by it.
    said: Arc<Said>,
    /// The cache kept twelve hours (`ApiConfig::long_cache`): the capabilities say so.
    long: bool,
}

impl OpenAiApi {
    pub fn new(config: ApiConfig) -> OpenAiApi {
        OpenAiApi::with_flights(config, Flights::shared())
    }

    /// With its own single-flight cache (tests).
    pub fn with_flights(config: ApiConfig, flights: Arc<Flights>) -> OpenAiApi {
        let said = Said::of(listed::base(&config, OpenAi::BASE), &config.key);
        // Shared: the wire reads the list for its requests, the connector for `caps`.
        let wire = OpenAi {
            said: Some(Arc::clone(&said)),
            long: config.long_cache,
        };
        OpenAiApi {
            long: config.long_cache,
            api: Arc::new(Api::new(wire, config, flights)),
            said,
        }
    }

    /// The models the key's provider lists (`GET /v1/models`: an id, a date, an owner, and a
    /// shutdown date once one is announced), kept for every connector on the key. Nothing
    /// generated, nothing billed. An error says why, in the provider's or the network's words, and
    /// whether it refused.
    pub async fn read_models(config: &ApiConfig) -> Result<Arc<[ListedModel]>, ListFailure> {
        listed::read(config, OpenAi::BASE, Protocol::Responses).await
    }

    /// Hands the key's connectors the list an earlier run read, until this run reads one.
    pub fn keep_models(config: &ApiConfig, list: Arc<[ListedModel]>) {
        listed::keep(config, OpenAi::BASE, list);
    }
}

impl Provider for OpenAiApi {
    fn caps(&self, model: &str) -> Caps {
        let mut caps = models::openai(model, self.said.told(model));
        if self.long && models::known(models::OPENAI, model) {
            caps.cache.ttl_ms = LONG_TTL.as_millis() as u64;
        }
        caps
    }

    fn call(
        &self,
        ask: Ask,
        events: UnboundedSender<Event>,
        inbox: UnboundedReceiver<alpaa_core::Input>,
        stop: CancellationToken,
    ) -> BoxFuture<'static, End> {
        Box::pin(self.api.clone().run(ask, events, inbox, stop))
    }
}

/// The Responses wire.
#[derive(Default)]
pub(crate) struct OpenAi {
    /// An API key's list: a model the catalog does not know is asked for as it says, else as the
    /// servers' safe values (no reasoning settings, no output cap of ours). None: a server's
    /// wire, whose settings say it (`server::tune`).
    said: Option<Arc<Said>>,
    /// The cache kept twelve hours rather than thirty minutes (`ApiConfig::long_cache`).
    long: bool,
}

/// How long a long cache lives: OpenAI's `"12h"` (developers.openai.com, prompt caching, read
/// 2026-11-12), offered in the Responses API from GPT-5.6 on.
const LONG_TTL: Duration = Duration::from_secs(12 * 3600);

impl OpenAi {
    /// Whether `model`'s requests ask for the long cache: on, and a model of a1pa's catalog (all
    /// past GPT-5.6); a model only the key's list names may be older, and would refuse the value.
    fn long_for(&self, model: &str) -> bool {
        self.long && models::known(models::OPENAI, model)
    }
}

/// A stream read so far: the final response, or an error event; its usage.
#[derive(Default)]
pub(crate) struct State {
    res: Option<Value>,
    error: Option<Value>,
    usage: Usage,
    /// The tier the response says it ran on (`service_tier`), kept past the response, which the
    /// step takes.
    tier: Option<String>,
}

/// A speed's service tier. Normal asks `default` in so many words: a project whose own default
/// tier is faster would bill more than the conversation shows.
fn tier(speed: Option<&str>) -> Result<&'static str, String> {
    match speed {
        None => Ok("default"),
        Some("fast") => Ok("fast"),
        Some("ultrafast") => Ok("ultrafast"),
        Some(other) => Err(format!("OpenAI has no speed {other}")),
    }
}

/// An image input, or a file input for a PDF (developers.openai.com, File inputs: `input_file`
/// with a name and the file as a data URL; the name is the message's to say, in its text).
fn image(img: &Img) -> Value {
    let data = base64::engine::general_purpose::STANDARD.encode(&img.data);
    let url = format!("data:{};base64,{data}", img.mime);
    if img.mime == alpaa_core::PDF {
        return json!({"type": "input_file", "filename": "document.pdf", "file_data": url});
    }
    json!({"type": "input_image", "image_url": url})
}

fn input(item: &Item) -> Vec<Value> {
    match item {
        Item::User { parts, imgs } => {
            let mut content: Vec<Value> = parts
                .iter()
                .map(|p| {
                    let mut block = json!({"type": "input_text", "text": p.text});
                    if p.mark {
                        block["prompt_cache_breakpoint"] = json!({"mode": "explicit"});
                    }
                    block
                })
                .collect();
            content.extend(imgs.iter().map(image));
            vec![json!({"role": "user", "content": content})]
        }
        // A web search the API ran stays out of what goes back: with nothing stored (`store`
        // false), its id names nothing there; the reply that read it goes back whole. So does the
        // thought right before it, which the API refuses without the item that followed it.
        // Cloned: the next request owns its input (what the step left, once per request).
        Item::Turn(out) => out
            .iter()
            .enumerate()
            .filter(|(k, o)| {
                let search = |o: Option<&Value>| o.is_some_and(|o| o["type"] == "web_search_call");
                let before_one = o["type"] == "reasoning" && search(out.get(k + 1));
                !search(Some(o)) && !before_one
            })
            .map(|(_, o)| o.clone())
            .collect(),
        Item::Back(backs) => backs
            .iter()
            .map(|b| {
                let mut output = vec![json!({"type": "input_text", "text": b.text})];
                output.extend(b.imgs.iter().map(image));
                json!({"type": "function_call_output", "call_id": b.id, "output": output})
            })
            .collect(),
    }
}

fn set_usage(usage: &mut Usage, res: &Value) {
    let u = &res["usage"];
    let get = |v: &Value| v.as_u64().unwrap_or(0);
    usage.cache_read = get(&u["input_tokens_details"]["cached_tokens"]);
    usage.cache_write = get(&u["input_tokens_details"]["cache_write_tokens"]);
    // The part of it written for twelve hours, which costs more (`cache_write_tokens_details`,
    // a part of the total: developers.openai.com, prompt caching, read 2026-11-12).
    usage.cache_write_long =
        get(&u["input_tokens_details"]["cache_write_tokens_details"]["ttl_12h_tokens"]);
    usage.input = get(&u["input_tokens"]).saturating_sub(usage.cache_read + usage.cache_write);
    usage.output = get(&u["output_tokens"]);
    // The searches its own web search ran: only a search action is billed, not a page opened
    // or searched (developers.openai.com, web search guide and pricing, read 2026-11-12), and a
    // call that failed ran none.
    usage.web_searches = res["output"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|o| o["type"] == "web_search_call" && o["status"] != "failed")
        .filter(|o| o["action"]["type"].as_str().is_none_or(|t| t == "search"))
        .count() as u64;
}

/// The titles the replies of an output give the pages they cite (`url_citation`), by address:
/// the pages its searches read are logged with them.
fn cited(out: &[Value]) -> std::collections::HashMap<&str, &str> {
    out.iter()
        .filter(|o| o["type"] == "message")
        .filter_map(|o| o["content"].as_array())
        .flatten()
        .filter_map(|c| c["annotations"].as_array())
        .flatten()
        .filter(|a| a["type"] == "url_citation")
        .filter_map(|a| Some((a["url"].as_str()?, a["title"].as_str()?)))
        .filter(|(_, title)| !title.trim().is_empty())
        .collect()
}

/// The messages of an output item: a reply, or a web search and the pages it read (each its
/// address, then its title where a reply cited it, `titles`). Thoughts are never logged; tool
/// calls are logged from the step's uses.
fn entries(o: &Value, titles: &std::collections::HashMap<&str, &str>) -> Vec<(Kind, String)> {
    // A web search the API ran: logged as a tool call, with the pages it read as its result.
    if o["type"] == "web_search_call" {
        let action = &o["action"];
        // What it did: a search names its query; a page it opened, or searched within, its
        // address (the guide's `open_page` and `find_in_page`).
        let input = match (action["query"].as_str(), action["pattern"].as_str()) {
            (Some(_), _) => json!({"query": action["query"]}),
            (None, Some(_)) => json!({"url": action["url"], "pattern": action["pattern"]}),
            (None, None) => json!({"url": action["url"]}),
        };
        // Allocated: the call's line and its result's, once per search logged.
        let mut out = vec![(Kind::Tool, format!("web_search {input}"))];
        // The pages a search read; the page itself for one opened or searched within.
        let pages: Vec<&str> = match action["sources"].as_array() {
            Some(s) => s.iter().filter_map(|x| x["url"].as_str()).collect(),
            None => action["url"].as_str().into_iter().collect(),
        };
        // Allocated: the result's text, once per search logged; a title's line break a space.
        let mut text = String::new();
        for url in &pages {
            if !text.is_empty() {
                text.push('\n');
            }
            text.push_str(url);
            if let Some(title) = titles.get(url) {
                text.push(' ');
                text.extend(
                    title
                        .chars()
                        .map(|ch| if ch.is_control() { ' ' } else { ch }),
                );
            }
        }
        out.push((
            Kind::Echo,
            if o["status"] == "failed" {
                "error: the search failed".to_string()
            } else if text.is_empty() {
                "(no output)".to_string()
            } else {
                text
            },
        ));
        return out;
    }
    if o["type"] != "message" {
        return Vec::new();
    }
    let content = o["content"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default();
    let text: String = content
        .iter()
        .map(|c| c["text"].as_str().unwrap_or_default())
        .collect();
    // Its citations (`url_citation`) name pages its search already logged: a result of no call
    // would answer the next call in every reading of the steps, so they stay out.
    let mut out = Vec::new();
    if !text.trim().is_empty() {
        out.push((Kind::Agent, text.trim().to_string()));
    }
    out
}

impl Wire for OpenAi {
    /// A request refused for the provider's own web search (a model that lacks it: OpenAI's list
    /// says nothing of it): sent again at once without it.
    fn repair(&self, model: &str, why: &str) -> bool {
        self.said
            .as_ref()
            .is_some_and(|s| s.refused_web(model, why))
    }

    fn said(&self, text: &str) -> Option<Vec<Value>> {
        Some(vec![json!({
            "type": "message",
            "role": "assistant",
            "content": [{"type": "output_text", "text": text}],
        })])
    }

    type State = State;

    const IDLE: Duration = Duration::from_secs(1200);
    const TTL: Duration = Duration::from_secs(1800);
    const PATH: &'static str = "/responses";
    const BASE: &'static str = "https://api.openai.com/v1";

    fn ttl(&self, model: &str) -> Duration {
        if self.long_for(model) {
            LONG_TTL
        } else {
            Self::TTL
        }
    }

    fn headers(&self, key: &str, _ask: &Ask) -> Vec<(&'static str, String)> {
        vec![
            ("authorization", format!("Bearer {key}")),
            ("content-type", "application/json".to_string()),
        ]
    }

    fn body(
        &self,
        ask: &Ask,
        items: &[Item],
        tools: &[ToolSpec],
        max: u64,
    ) -> Result<Value, String> {
        let tier = tier(ask.pick.speed.as_deref())?;
        let defs: Vec<Value> =
            tools.iter().map(|t| json!({"type": "function", "name": t.name, "description": t.description, "parameters": t.schema})).collect();
        let system =
            json!({"role": "developer", "content": [{"type": "input_text", "text": &*ask.system}]});
        let mut reasoning = Map::new();
        if let Some(effort) = &ask.pick.effort {
            reasoning.insert("effort".into(), json!(effort));
        }
        reasoning.insert("summary".into(), json!("auto"));
        reasoning.insert("context".into(), json!("all_turns"));
        let mut all = vec![system];
        all.extend(items.iter().flat_map(input));
        let mut body = Map::new();
        body.insert("model".into(), json!(ask.pick.model));
        body.insert("stream".into(), json!(true));
        body.insert("store".into(), json!(false));
        body.insert("tools".into(), Value::Array(defs));
        body.insert("reasoning".into(), Value::Object(reasoning));
        body.insert("max_output_tokens".into(), json!(max));
        body.insert("service_tier".into(), json!(tier));
        // The request's own lifetime for its marks and the implicit one (a mark of its own would
        // override it), when the long cache is on.
        let explicit = !ask.blocks.last().is_some_and(|b| b.mark);
        // Allocated: the options' small object, once per request.
        match (explicit, self.long_for(&ask.pick.model)) {
            (true, true) => {
                body.insert(
                    "prompt_cache_options".into(),
                    json!({"mode": "explicit", "ttl": "12h"}),
                );
            }
            (true, false) => {
                body.insert("prompt_cache_options".into(), json!({"mode": "explicit"}));
            }
            (false, true) => {
                body.insert("prompt_cache_options".into(), json!({"ttl": "12h"}));
            }
            (false, false) => {}
        }
        body.insert("input".into(), Value::Array(all));
        if let Some(said) = &self.said {
            let model = ask.pick.model.as_str();
            let told = said.told(model);
            // The provider's own web search, when the conversation offers it and the list does
            // not say the model lacks it, with the pages each search read
            // (developers.openai.com, web search, read 2026-11-12).
            let offered = ask.tools.as_ref().is_some_and(|t| t.web_search());
            if offered && told.web_search != Some(false) {
                // Allocated: the tool's definition and the pages asked for, once per request.
                if let Some(list) = body.get_mut("tools").and_then(Value::as_array_mut) {
                    list.push(json!({"type": "web_search"}));
                }
                body.insert("include".into(), json!(["web_search_call.action.sources"]));
            }
            if !models::openai(model, told).reasoning {
                body.remove("reasoning");
            }
            // Its own most output, as its provider says it; a model nobody describes writes up
            // to its own (the field left out, as for a server's).
            match told.max_output {
                Some(own) => drop(body.insert("max_output_tokens".into(), json!(max.min(own)))),
                None if models::known(models::OPENAI, model) => {}
                None => drop(body.remove("max_output_tokens")),
            }
        }
        Ok(Value::Object(body))
    }

    fn start(&self, _ask: &Ask) -> State {
        State::default()
    }

    fn read(&self, st: &mut State, ev: &Value, live: &mut Live) -> bool {
        let text = |k: &str| ev[k].as_str().unwrap_or_default();
        match ev["type"].as_str().unwrap_or_default() {
            "response.output_text.delta" => live.text(text("delta")),
            "response.output_item.added" => match ev["item"]["type"].as_str() {
                Some("function_call") => live.tool(
                    &format!("{} ", ev["item"]["name"].as_str().unwrap_or_default()),
                    true,
                ),
                Some("web_search_call") => live.tool("web_search ", true),
                _ => {}
            },
            "response.function_call_arguments.delta" => live.tool(text("delta"), false),
            "response.reasoning_summary_text.delta" => live.thought(text("delta")),
            "response.reasoning_summary_part.added"
                if ev["summary_index"].as_u64().unwrap_or(0) > 0 =>
            {
                live.thought("\n\n");
            }
            "response.completed" | "response.incomplete" | "response.failed" => {
                st.res = Some(ev["response"].clone());
                set_usage(&mut st.usage, &ev["response"]);
                // Owned: one short word, read after the step took the response.
                st.tier = ev["response"]["service_tier"].as_str().map(str::to_string);
                return true;
            }
            "error" => {
                st.error = Some(ev.clone());
                return true;
            }
            _ => {}
        }
        false
    }

    fn begun(&self, ev: &Value) -> bool {
        ev["type"] == "response.output_item.added"
    }

    fn step(&self, st: &mut State) -> Step {
        let res = st
            .res
            .take()
            .unwrap_or_else(|| json!({"status": "failed", "error": st.error.take(), "output": []}));
        let out: Vec<Value> = res["output"].as_array().cloned().unwrap_or_default();
        let uses: Vec<Use> = out
            .iter()
            .filter(|o| o["type"] == "function_call")
            .map(|o| {
                let name = o["name"].as_str().unwrap_or_default().to_string();
                let args = o["arguments"].as_str().unwrap_or_default();
                Use {
                    id: o["call_id"].as_str().unwrap_or_default().to_string(),
                    input: parse(args),
                    text: format!("{name} {args}"),
                    name,
                }
            })
            .collect();
        let refusals: Vec<&str> = out
            .iter()
            .filter(|o| o["type"] == "message")
            .filter_map(|o| o["content"].as_array())
            .flatten()
            .filter(|c| c["type"] == "refusal")
            .map(|c| c["refusal"].as_str().unwrap_or_default())
            .collect();
        let refused = (!refusals.is_empty()).then(|| format!("refused: {}", refusals.join(" ")));
        // Allocated: the cited pages' titles by address, borrowed from the output, once per
        // response.
        let titles = cited(&out);
        let entries = out.iter().flat_map(|o| entries(o, &titles)).collect();
        let step = Step::answered(out, uses, entries);
        match res["status"].as_str().unwrap_or_default() {
            "failed" => {
                let error = &res["error"];
                let why = error["message"].as_str().unwrap_or("failed").to_string();
                // Exhausted quota is the key's: nothing resets it, only its owner can act; a
                // prompt or an image the API will not take is the input's doing, it fails alike
                // asked again; anything else (a server error, a rate limit, a code this does not
                // know) passes, so a summary is never cut for what may be an outage
                // (docs/MEMORY.md §4.4).
                let code = error["code"].as_str().unwrap_or_default();
                let halt = if code == "insufficient_quota" {
                    Halt::Credit
                } else if code == "invalid_prompt" || code.contains("image") {
                    Halt::Fail
                } else {
                    Halt::Busy
                };
                step.halted(halt, why)
            }
            "incomplete" => {
                let reason = res["incomplete_details"]["reason"]
                    .as_str()
                    .unwrap_or("unknown");
                let halt = if reason == "max_output_tokens" {
                    Halt::Cut
                } else {
                    Halt::Fail
                };
                step.halted(halt, format!("incomplete: {reason}"))
            }
            _ => match refused {
                Some(why) => step.halted(Halt::Fail, why),
                None => step,
            },
        }
    }

    fn images(&self, model: &str) -> ImageCaps {
        models::openai(model, Told::default()).images
    }

    fn usage(&self, st: &State) -> Usage {
        st.usage
    }

    /// The tier the response ran on (`service_tier`: `priority` or `fast` for Fast, `ultrafast`,
    /// `default` when a Fast request was served at the standard speed, developers.openai.com,
    /// Fast mode, read 2026-11-09).
    fn speed(&self, st: &State) -> Option<Option<String>> {
        Some(match st.tier.as_deref()? {
            "priority" | alpaa_core::FAST => Some(alpaa_core::FAST.to_string()),
            alpaa_core::ULTRAFAST => Some(alpaa_core::ULTRAFAST.to_string()),
            _ => None,
        })
    }
}

#[cfg(test)]
mod tests;
