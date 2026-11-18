//! Our own agent loop for the API connectors.
//!
//! Each step sends every item and streams one output. Tool calls run in order, each logged
//! before its result; a message handed to the call mid-run follows the next tool results; the
//! call ends at a step with no tools and nothing handed to it. A reply cut by the output limit
//! goes on in the next request, as one reply (`cut`). A call ends answered, or failed
//! as `Fail` (the model's answer failed: a refusal or a stop reason), `Down`, `Auth`, `Limit`,
//! or `Lost` (stopped: what it streamed is logged, marked where it was cut). A request the
//! provider rejects for good, or a base URL that is none, is not sent again by this call
//! (`classify::rejected`: a call someone waits on fails with it, a compaction is an outage the
//! memory engine asks again later).

pub(crate) mod cut;
pub(crate) mod send;
pub(crate) mod wire;

use std::sync::{Arc, Mutex};
use std::time::Duration;

use alpaa_core::{Ask, Block, End, Event, Kind, Stop, ToolSpec, repair_input};
use serde_json::Value;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender};
use tokio_util::sync::CancellationToken;

use crate::flight::{self, Flights};
use crate::{ApiConfig, classify};
use wire::{Back, Halt, Item, Use, Wire};

/// A request's most output tokens: the models' own cap.
pub(crate) const MAX: u64 = 128_000;

/// Why a key cannot be sent at all.
pub(crate) const BAD_KEY: &str =
    "This API key holds a character no key has (a line break?): paste it again.";

/// One API connector: its wire, its key, where it sends.
pub(crate) struct Api<W: Wire> {
    pub(crate) wire: W,
    /// Built at the first request, and again after it could not be (`Api::client`).
    http: Mutex<Option<reqwest::Client>>,
    /// The endpoint; an error: why the base URL is none.
    url: Result<reqwest::Url, String>,
    /// As pasted, less the blanks around it (a copied key often brings a space or a newline).
    key: String,
    flights: Arc<Flights>,
}

/// The endpoint under `base`: an `http` or `https` URL, else why not.
pub(crate) fn endpoint(base: &str, path: &str) -> Result<reqwest::Url, String> {
    let text = format!("{}{path}", base.trim().trim_end_matches('/'));
    let bad = |why: String| {
        format!(
            "This connector's base URL ({}) is not valid: {why}",
            base.trim()
        )
    };
    let url = reqwest::Url::parse(&text).map_err(|e| bad(e.to_string()))?;
    match url.scheme() {
        "http" | "https" if url.has_host() => Ok(url),
        _ => Err(bad("it must start with https:// or http://".into())),
    }
}

impl<W: Wire> Api<W> {
    pub(crate) fn new(wire: W, config: ApiConfig, flights: Arc<Flights>) -> Api<W> {
        // A base URL left blank is the provider's own.
        let base = config
            .base_url
            .filter(|b| !b.trim().is_empty())
            .unwrap_or_else(|| W::BASE.to_string());
        Api {
            wire,
            http: Mutex::new(None),
            url: endpoint(&base, W::PATH),
            key: config.key.trim().to_string(),
            flights,
        }
    }

    /// The HTTP client; `None` if it cannot be built now (the system's TLS or proxy setup):
    /// the next request tries again, so a fixed setup works with no restart.
    pub(crate) fn client(&self) -> Option<reqwest::Client> {
        let mut http = self.http.lock().unwrap_or_else(|p| p.into_inner());
        if http.is_none() {
            match reqwest::Client::builder()
                .connect_timeout(Duration::from_secs(30))
                .build()
            {
                Ok(client) => *http = Some(client),
                Err(e) => tracing::warn!("connectors: no HTTP client: {e}"),
            }
        }
        http.clone()
    }

    /// One call: the loop, then what it was handed and never took.
    pub(crate) async fn run(
        self: Arc<Self>,
        ask: Ask,
        events: UnboundedSender<Event>,
        mut inbox: UnboundedReceiver<alpaa_core::Input>,
        stop: CancellationToken,
    ) -> End {
        // Owned: admitted inputs remain returnable until the HTTP future is first polled.
        let mut unsubmitted = Vec::new();
        let mut end = self
            .go(&ask, &events, &mut inbox, &stop, &mut unsubmitted)
            .await;
        end.left.extend(unsubmitted);
        if stop.is_cancelled() {
            end.ok = false;
            end.stop = Some(Stop::Lost);
            end.text = "Stopped.".to_string();
        }
        inbox.close();
        while let Ok(say) = inbox.try_recv() {
            end.left.extend(say.returned());
        }
        end
    }

    async fn go(
        &self,
        ask: &Ask,
        events: &UnboundedSender<Event>,
        inbox: &mut UnboundedReceiver<alpaa_core::Input>,
        stop: &CancellationToken,
        unsubmitted: &mut Vec<alpaa_core::Say>,
    ) -> End {
        if self.key.is_empty() && self.wire.needs_key() {
            return End::failed(Stop::Auth, "No API key: add one to this connector.");
        }
        if !self.key.is_empty() && reqwest::header::HeaderValue::from_str(&self.key).is_err() {
            return End::failed(Stop::Auth, BAD_KEY);
        }
        if let Err(why) = &self.url {
            return End::failed(classify::rejected(ask), why.clone());
        }
        // Shared: the host's list, read by every request and tool step of the call.
        let tools: Arc<[ToolSpec]> = ask.tools.as_ref().map(|t| t.specs()).unwrap_or_default();
        // Allocated: the prefix's keys, made once per call and entered before each request.
        let prefix = flight::Prefix::of(ask, &tools);
        let parts: Vec<Block> = ask
            .blocks
            .iter()
            .filter(|b| !b.text.is_empty())
            .cloned()
            .collect();
        // Smart-Compact off, the chat so far goes first, as messages (none otherwise).
        let mut items = past(&self.wire, ask);
        items.push(Item::User {
            parts,
            imgs: ask.imgs.clone(),
        });
        let entry = |kind: Kind, text: String| {
            let _ = events.send(Event::Entry { kind, text });
        };
        // A reply cut by the output limit, waiting for the rest (`cut`), and how many cuts in a
        // row wrote nothing but thoughts.
        let mut held: Option<String> = None;
        let (mut dry, mut cuts) = (0, 0);
        let mut flight = None;
        let flush = |held: &mut Option<String>| {
            if let Some(text) = held.take() {
                entry(Kind::Agent, text.trim_end().to_string());
            }
        };
        loop {
            if stop.is_cancelled() {
                flush(&mut held);
                return End::failed(Stop::Lost, "Stopped.");
            }
            // Every image within the model's limits for a request holding them all.
            items = crate::images::fit_items(items, self.wire.images(&ask.pick.model)).await;
            let body = match self.wire.body(ask, &items, &tools, MAX) {
                Ok(body) => send::Body::new(body.to_string(), &items),
                // The pick cannot run here (a speed the API has not): asking again cannot help.
                Err(why) => {
                    flush(&mut held);
                    return End::failed(classify::rejected(ask), why);
                }
            };
            let mut step = self
                .step(
                    ask,
                    &body,
                    (&prefix, flight.take(), unsubmitted),
                    events,
                    stop,
                    &mut held,
                )
                .await;
            cut::join(&mut step.entries, held.take(), &step.out);
            // Refused for something the model lacks: sent again without it.
            if step.halt == Halt::Reject && self.wire.repair(&ask.pick.model, &step.why) {
                step.entries.into_iter().for_each(|(k, t)| entry(k, t));
                continue;
            }
            let failed = match step.halt {
                Halt::Down => Some(Stop::Down),
                Halt::Lost => Some(Stop::Lost),
                Halt::Fail => Some(Stop::Fail),
                Halt::Auth => Some(Stop::Auth),
                Halt::Limit => Some(Stop::Limit),
                Halt::Credit => Some(Stop::Credit),
                Halt::Reject => Some(classify::rejected(ask)),
                Halt::Unknown => Some(Stop::Unknown),
                Halt::Done | Halt::Tools | Halt::Again | Halt::Cut | Halt::Busy => None,
            };
            if let Some(halt) = failed {
                step.entries.into_iter().for_each(|(k, t)| entry(k, t));
                return End::failed(halt, step.why);
            }
            // A compaction asks for one line: cut, it ends as before. A reply someone waits on
            // goes on.
            if step.halt == Halt::Cut && ask.foreground {
                held = cut::hold(&mut step);
                dry = if cut::dry(&step, &held) { dry + 1 } else { 0 };
                cuts += 1;
                step.entries.drain(..).for_each(|(k, t)| entry(k, t));
                if dry >= cut::DRY || cuts >= cut::CUTS {
                    flush(&mut held);
                    return End::failed(Stop::Cut, step.why);
                }
                let backs = cut::not_run(&step);
                items.push(Item::Turn(cut::sent_back(step.out)));
                if !backs.is_empty() {
                    items.push(Item::Back(backs));
                }
                items.push(Item::User {
                    parts: vec![Block::new(cut::GO_ON, false)],
                    imgs: Vec::new(),
                });
                continue;
            }
            (dry, cuts) = (0, 0);
            if step.halt == Halt::Cut {
                step.entries.into_iter().for_each(|(k, t)| entry(k, t));
                return End::failed(Stop::Fail, step.why);
            }
            let replies: Vec<&str> = step
                .entries
                .iter()
                .filter(|(k, _)| *k == Kind::Agent)
                .map(|(_, t)| t.as_str())
                .collect();
            let text = replies.join("\n\n");
            step.entries.iter().for_each(|(k, t)| entry(*k, t.clone()));
            items.push(Item::Turn(step.out));
            if step.halt == Halt::Again {
                continue;
            }
            let mut backs = Vec::new();
            for (i, u) in step.uses.iter().enumerate() {
                entry(Kind::Tool, u.text.clone());
                let Some(back) = self.use_tool(ask, &tools, u, stop).await else {
                    // Stopped: the calls left are logged as they are, without a result.
                    step.uses[i + 1..]
                        .iter()
                        .for_each(|u| entry(Kind::Tool, u.text.clone()));
                    return End::failed(Stop::Lost, "Stopped.");
                };
                entry(
                    Kind::Echo,
                    if back.fail && !back.text.starts_with("error:") {
                        format!("error: {}", back.text)
                    } else {
                        back.text.clone()
                    },
                );
                backs.push(back);
            }
            if stop.is_cancelled() {
                return End::failed(Stop::Lost, "Stopped.");
            }
            if backs.is_empty() && inbox.is_empty() {
                return End::ok(text);
            }
            // Keep cancellable tickets in the inbox throughout single-flight waiting.
            flight = Some(tokio::select! {
                f = self.flights.enter(&prefix, self.wire.ttl(&ask.pick.model)) => f,
                _ = stop.cancelled() => return End::failed(Stop::Lost, "Stopped."),
            });
            // Owned batch: protocol serialization needs the admitted inputs together.
            let mut says = Vec::new();
            while let Ok(say) = inbox.try_recv() {
                says.push(say);
            }
            let says = alpaa_core::Input::claim_all(says).await;
            unsubmitted.extend(says);
            if stop.is_cancelled() {
                return End::failed(Stop::Lost, "Stopped.");
            }
            if backs.is_empty() && unsubmitted.is_empty() {
                return End::ok(text);
            }
            if !backs.is_empty() {
                items.push(Item::Back(backs));
            }
            let parts: Vec<Block> = unsubmitted
                .iter()
                .filter(|s| !s.text.is_empty())
                .map(|s| Block::new(s.text.clone(), false))
                .collect();
            // Shared image bytes: accounting stays available until HTTP submission.
            let imgs: Vec<_> = unsubmitted
                .iter()
                .flat_map(|s| s.imgs.iter().cloned())
                .collect();
            if !parts.is_empty() || !imgs.is_empty() {
                items.push(Item::User { parts, imgs });
            }
        }
    }

    /// A tool's result; `None`: stopped while it ran.
    async fn use_tool(
        &self,
        ask: &Ask,
        tools: &[ToolSpec],
        u: &Use,
        stop: &CancellationToken,
    ) -> Option<Back> {
        let fail = |text: String| {
            Some(Back {
                id: u.id.clone(),
                text,
                fail: true,
                imgs: Vec::new(),
            })
        };
        if stop.is_cancelled() {
            return None;
        }
        let (host, spec) = match (&ask.tools, tools.iter().find(|t| t.name == u.name)) {
            (Some(host), Some(spec)) => (host, spec),
            _ => return fail(format!("No tool {}.", u.name)),
        };
        // A small model's call in the wrong shape is mended where its schema leaves no doubt.
        let input = match u.input.clone().map(|i| repair_input(i, &spec.schema)) {
            Some(input @ Value::Object(_)) => input,
            _ => return fail("The input is not a JSON object.".to_string()),
        };
        let say = tokio::select! {
            say = host.call(u.name.clone(), input) => say,
            _ = stop.cancelled() => return None,
        };
        let text = if say.text.is_empty() {
            "(no output)".to_string()
        } else {
            say.text
        };
        // An answer that says it failed (`error:`, a1pa's word for it) is a failed result in the
        // provider's protocol too; its words keep the prefix, for a protocol without the flag.
        let fail = text.starts_with("error:");
        Some(Back {
            id: u.id.clone(),
            text,
            fail,
            imgs: say.imgs,
        })
    }
}

/// The chat so far a call replays before its own blocks (`ToolHost::past`), as the API's
/// messages: the user's as theirs, the agent's as its own output, or, where the wire has no
/// such shape, as the user's text saying whose it was.
fn past<W: Wire>(wire: &W, ask: &Ask) -> Vec<Item> {
    let Some(tools) = &ask.tools else {
        // Allocated: the call's items, its blocks pushed next.
        return Vec::new();
    };
    tools
        .past()
        .into_iter()
        .map(|p| {
            if p.user {
                return Item::User {
                    parts: vec![Block::new(p.text, p.mark)],
                    imgs: Vec::new(),
                };
            }
            match wire.said(&p.text) {
                Some(out) => Item::Turn(out),
                None => Item::User {
                    // Allocated: the reply's words, said as the agent's.
                    parts: vec![Block::new(
                        format!("(your earlier reply)\n{}", p.text),
                        p.mark,
                    )],
                    imgs: Vec::new(),
                },
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn endpoints() {
        assert_eq!(
            endpoint(" https://api.example.com/v1/ ", "/responses").map(|u| u.to_string()),
            Ok("https://api.example.com/v1/responses".to_string())
        );
        assert!(endpoint("http://127.0.0.1:8080/v1", "/messages").is_ok());
        for bad in ["not a url", "ftp://x/v1", "localhost:8080/v1"] {
            let why = endpoint(bad, "/messages").unwrap_err();
            assert!(why.contains("base URL"), "{bad}: {why}");
        }
    }

    #[test]
    fn a_blank_base_url_is_the_providers_own_and_a_key_is_trimmed() {
        let config = ApiConfig::new(" sk-test\n").with_base_url("  ");
        let api = Api::new(
            crate::openai::OpenAi::default(),
            config,
            Flights::new(flight::WAIT),
        );
        assert_eq!(
            api.url.map(|u| u.to_string()),
            Ok("https://api.openai.com/v1/responses".to_string())
        );
        assert_eq!(api.key, "sk-test");
    }
}
