//! One step of the agent loop: a request, sent again `TRIES` times at most for a passing
//! reason (no connection, a retry status, a stream error, cut short or silent for `IDLE`).
//!
//! A request goes again after its `retry-after` or a doubling wait, dropping what it streamed
//! (the call is told with `Event::Retry`). It takes its place in single flight right before it
//! is sent; its response beginning frees those waiting on its prefix.

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};
use std::time::Duration;

use alpaa_core::{Ask, Event, Usage};
use futures::StreamExt;
use tokio::sync::mpsc::UnboundedSender;
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

use super::Api;
use super::wire::{Halt, Item, Live, Step, Wire};
use crate::classify::{self, Class, clip, mask};
use crate::flight::{Flight, Prefix};
use crate::limits;
use crate::sse::{self, Events};

/// How many times a request is sent at most.
pub(crate) const TRIES: u32 = 8;

/// What a cut request's entries say the API was, when it was busy.
const BUSY: &str = "the AI service is busy or unavailable right now";

/// The longest wait a `retry-after` may ask for.
const LONGEST: f64 = 3600.0;

/// How many requests ask each model again: logged as it goes from none to some and back,
/// never on each try (an outage would log hundreds of lines a second).
static ASKING: LazyLock<Mutex<HashMap<String, u32>>> = LazyLock::new(Default::default);

struct Asking(String);

impl Asking {
    fn hold(model: &str, why: &str) -> Asking {
        let mut asking = ASKING.lock().unwrap_or_else(|p| p.into_inner());
        let n = asking.entry(model.to_string()).or_insert(0);
        if *n == 0 {
            tracing::warn!("{model}: {}: its requests ask again", clip(why, 300));
        }
        *n += 1;
        Asking(model.to_string())
    }
}

impl Drop for Asking {
    fn drop(&mut self) {
        let mut asking = ASKING.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(n) = asking.get_mut(&self.0) {
            *n -= 1;
            if *n == 0 {
                asking.remove(&self.0);
                tracing::info!("{}: none asks again", self.0);
            }
        }
    }
}

/// What a request gave, and how long its API asked to wait before the next.
struct Sent {
    retry_after: Option<f64>,
    step: Step,
}

/// A failed step: what it streamed, each piece marked where it was cut.
pub(crate) fn fail(why: &str, seen: &[(alpaa_core::Kind, String)], halt: Halt) -> Step {
    let shown = if halt == Halt::Busy { BUSY } else { why };
    let mark = format!("\n[cut off: {}]", clip(shown, 300));
    let entries = seen
        .iter()
        .filter(|(_, t)| !t.trim().is_empty())
        .map(|(k, t)| (*k, format!("{}{mark}", t.trim())))
        .collect();
    Step {
        out: Vec::new(),
        uses: Vec::new(),
        entries,
        halt,
        why: why.to_string(),
    }
}

/// About how many bytes of text make a token, for the providers here: what an estimate goes by
/// when the API never told its count.
const BYTES_PER_TOKEN: u64 = 4;

/// About what an image counts as input, at most, for the providers here (Anthropic's ~1.15
/// megapixel cap at 750 pixels a token; OpenAI's tiles are of the same order).
const IMAGE_TOKENS: u64 = 1600;

fn tokens(bytes: u64) -> u64 {
    bytes.div_ceil(BYTES_PER_TOKEN)
}

/// A request's body, and what its input likely counts if the API never tells it.
pub(crate) struct Body {
    pub(crate) text: String,
    /// Tokens: its text at `BYTES_PER_TOKEN`, each image at `IMAGE_TOKENS` (an image's base64
    /// in the body is no text: a 2 MB picture would count 680 000 tokens).
    pub(crate) input: u64,
}

impl Body {
    pub(crate) fn new(text: String, items: &[Item]) -> Body {
        let (images, base64) = items
            .iter()
            .flat_map(|item| -> Box<dyn Iterator<Item = &alpaa_core::Img> + '_> {
                match item {
                    Item::User { imgs, .. } => Box::new(imgs.iter()),
                    Item::Back(backs) => Box::new(backs.iter().flat_map(|b| b.imgs.iter())),
                    Item::Turn(_) => Box::new(std::iter::empty()),
                }
            })
            .fold((0u64, 0usize), |(n, b), img| {
                (n + 1, b + img.data.len().div_ceil(3) * 4)
            });
        let input = tokens(text.len().saturating_sub(base64) as u64) + images * IMAGE_TOKENS;
        Body { text, input }
    }
}

/// A request's usage: the API's, once its stream ended; else (cut short, its usage not all
/// told) an estimate: the output streamed at `BYTES_PER_TOKEN`, and the body's `input` as
/// written input if the API told no input at all (OpenAI tells it last). `Usage` has no flag
/// to mark an estimate, so the engine shows it like a count.
fn used(usage: Usage, done: bool, bytes: u64, input: u64) -> Usage {
    if done {
        return usage;
    }
    let told = usage.prefix() > 0;
    Usage {
        cache_write: if told { usage.cache_write } else { input },
        output: usage.output.max(tokens(bytes)),
        ..usage
    }
}

fn halt(class: Class) -> Halt {
    match class {
        Class::Busy => Halt::Busy,
        Class::Down => Halt::Down,
        Class::Auth => Halt::Auth,
        Class::Limit => Halt::Limit,
        Class::Credit => Halt::Credit,
        Class::Reject => Halt::Reject,
        Class::Unknown => Halt::Unknown,
    }
}

/// A request reqwest could not even build: our setup's doing, so never asked again. The key is
/// checked before any request (`Api::go`), and so is the URL; what is left is the URL as the
/// HTTP layer reads it.
fn unbuilt(key: &str, e: &reqwest::Error) -> Step {
    if reqwest::header::HeaderValue::from_str(key).is_err() {
        return fail(super::BAD_KEY, &[], Halt::Auth);
    }
    let why = format!("could not build the request: {}", error_chain(e));
    fail(&mask(&why), &[], Halt::Reject)
}

impl<W: Wire> Api<W> {
    /// A step: the request sent until it is answered, fails for good, or `TRIES` passing
    /// failures make it `Down` (its cut entries say the service was busy). `held`: a reply cut
    /// by the output limit, shown and not logged yet; a retry drops what streamed since the
    /// last entry, so it is logged first.
    pub(crate) async fn step(
        &self,
        ask: &Ask,
        body: &Body,
        flight: (&Prefix, Option<Flight>, &mut Vec<alpaa_core::Say>),
        events: &UnboundedSender<Event>,
        stop: &CancellationToken,
        held: &mut Option<String>,
    ) -> Step {
        let (prefix, mut first, unsubmitted) = flight;
        let mut asking = None;
        let mut k = 1;
        loop {
            let sent = self
                .request(ask, body, prefix, events, stop, (first.take(), unsubmitted))
                .await;
            let step = sent.step;
            if matches!(step.halt, Halt::Down | Halt::Reject | Halt::Unknown) {
                tracing::warn!("{}: {}", ask.pick.model, clip(&step.why, 300));
            }
            if step.halt != Halt::Busy || stop.is_cancelled() {
                return step;
            }
            if k >= TRIES {
                let why = format!("busy after {TRIES} tries: {}", step.why);
                tracing::warn!("{}: {}", ask.pick.model, clip(&why, 300));
                return step.halted(Halt::Down, why);
            }
            if asking.is_none() {
                asking = Some(Asking::hold(&ask.pick.model, &step.why));
            }
            let after = sent
                .retry_after
                .filter(|s| s.is_finite() && *s > 0.0)
                .map(|s| s.min(LONGEST));
            let wait = after.map_or(Duration::from_secs(1 << k), Duration::from_secs_f64);
            if let Some(text) = held.take() {
                let _ = events.send(Event::Entry {
                    kind: alpaa_core::Kind::Agent,
                    text: text.trim_end().to_string(),
                });
            }
            let _ = events.send(Event::Retry {
                why: step.why.clone(),
                wait_ms: wait.as_millis() as u64,
            });
            tokio::select! {
                _ = tokio::time::sleep(wait) => {}
                _ = stop.cancelled() => return fail("stopped", &[], Halt::Lost),
            }
            k += 1;
        }
    }

    /// One request, once single flight lets it go.
    async fn request(
        &self,
        ask: &Ask,
        body: &Body,
        prefix: &Prefix,
        events: &UnboundedSender<Event>,
        stop: &CancellationToken,
        pending: (Option<Flight>, &mut Vec<alpaa_core::Say>),
    ) -> Sent {
        let stopped = || Sent {
            retry_after: None,
            step: fail("stopped", &[], Halt::Lost),
        };
        let (first, unsubmitted) = pending;
        let mut flight = match first {
            Some(flight) => flight,
            None => tokio::select! {
                f = self.flights.enter(prefix, self.wire.ttl(&ask.pick.model)) => f,
                _ = stop.cancelled() => return stopped(),
            },
        };
        if stop.is_cancelled() {
            return stopped();
        }
        let mut sent = self
            .send(ask, body, &mut flight, events, stop, unsubmitted)
            .await;
        flight.end();
        // A server that echoes the key in its error: never in a log, a turn or a client.
        sent.step.why = classify::scrub(&sent.step.why, &self.key);
        for (_, text) in &mut sent.step.entries {
            *text = classify::scrub(text, &self.key);
        }
        sent
    }

    async fn send(
        &self,
        ask: &Ask,
        body: &Body,
        flight: &mut Flight,
        events: &UnboundedSender<Event>,
        stop: &CancellationToken,
        unsubmitted: &mut Vec<alpaa_core::Say>,
    ) -> Sent {
        let mut live = Live::new(events.clone());
        let idle = self.wire.idle();
        let silent = || format!("no word from the API in {} s", idle.as_secs());
        let (Some(http), Ok(url)) = (self.client(), &self.url) else {
            return Sent {
                retry_after: None,
                step: fail("could not set up HTTPS", &[], Halt::Down),
            };
        };
        let mut req = http.post(url.clone()).body(body.text.clone());
        for (name, value) in self.wire.headers(&self.key, ask) {
            req = req.header(name, value);
        }
        for (name, value) in self.wire.extra() {
            req = req.header(name.as_str(), value.as_str());
        }
        let res = tokio::select! {
            biased;
            _ = stop.cancelled() => return Sent { retry_after: None, step: fail("stopped", &[], Halt::Lost) },
            r = async {
                unsubmitted.clear();
                req.send().await
            } => r,
            _ = tokio::time::sleep(idle) => return Sent { retry_after: None, step: fail(&silent(), &[], Halt::Busy) },
        };
        let res = match res {
            Ok(res) => res,
            Err(e) => {
                let step = if e.is_builder() {
                    unbuilt(&self.key, &e)
                } else {
                    fail(&mask(&error_chain(&e)), &[], Halt::Busy)
                };
                return Sent {
                    retry_after: None,
                    step,
                };
            }
        };
        let header = |name: &str| {
            res.headers()
                .get(name)
                .and_then(|v| v.to_str().ok())
                .map(str::to_string)
        };
        for window in limits::windows(
            res.headers()
                .iter()
                .filter_map(|(k, v)| Some((k.as_str(), v.to_str().ok()?))),
        ) {
            let _ = events.send(window);
        }
        let retry_after = header("retry-after").and_then(|v| v.trim().parse::<f64>().ok());
        let status = res.status().as_u16();
        if !res.status().is_success() {
            let should = header("x-should-retry");
            let text = tokio::select! {
                t = res.text() => t.unwrap_or_default(),
                _ = tokio::time::sleep(idle) => String::new(),
                _ = stop.cancelled() => return Sent { retry_after, step: fail("stopped", &[], Halt::Lost) },
            };
            let (class, why) = classify::http(status, should.as_deref(), &text);
            return Sent {
                retry_after,
                step: fail(&why, &[], halt(class)),
            };
        }
        let mut st = self.wire.start(ask);
        let mut done = false;
        let mut stream = res.bytes_stream();
        let mut sse = Events::default();
        let mut deadline = Instant::now() + idle;
        let step = 'read: loop {
            let chunk = tokio::select! {
                c = stream.next() => c,
                _ = tokio::time::sleep_until(deadline) => break 'read fail(&silent(), &live.seen, Halt::Busy),
                _ = stop.cancelled() => break 'read fail("stopped", &live.seen, Halt::Lost),
            };
            deadline = Instant::now() + idle;
            let (got, ended) = match chunk {
                Some(Ok(bytes)) => (sse.push(&bytes), false),
                Some(Err(e)) => break 'read fail(&mask(&error_chain(&e)), &live.seen, Halt::Busy),
                None => (sse.finish(), true),
            };
            for data in got {
                let ev = match sse::event(&data) {
                    // `[DONE]`: an API that ends so has said all it had (`Wire::ended`).
                    None if self.wire.ended(&st, true) => {
                        done = true;
                        break 'read self.whole(&mut st, &live);
                    }
                    None => continue,
                    Some(Ok(ev)) => ev,
                    Some(Err(why)) => break 'read fail(&why, &live.seen, Halt::Busy),
                };
                if self.wire.begun(&ev) {
                    flight.begun();
                }
                if self.wire.read(&mut st, &ev, &mut live) {
                    done = true;
                    break 'read self.whole(&mut st, &live);
                }
            }
            if ended && self.wire.ended(&st, false) {
                done = true;
                break 'read self.whole(&mut st, &live);
            }
            if ended {
                break 'read fail("the stream ended early", &live.seen, Halt::Busy);
            }
        };
        let usage = used(self.wire.usage(&st), done, live.bytes, body.input);
        if let Some(ran) = self.wire.speed(&st) {
            let _ = events.send(Event::Speed { ran, why: None });
        }
        let _ = events.send(Event::Usage(usage));
        Sent { retry_after, step }
    }
}

impl<W: Wire> Api<W> {
    /// The step a whole response makes; a failed one keeps what it streamed, marked as cut.
    fn whole(&self, st: &mut W::State, live: &Live) -> Step {
        let step = self.wire.step(st);
        match step.halt {
            Halt::Done | Halt::Tools | Halt::Again | Halt::Cut => step,
            h => fail(&step.why, &live.seen, h),
        }
    }
}

/// An HTTP error with its causes: reqwest's own message rarely says what failed.
fn error_chain(e: &dyn std::error::Error) -> String {
    let mut out = e.to_string();
    let mut cause = e.source();
    while let Some(c) = cause {
        out.push_str(": ");
        out.push_str(&c.to_string());
        cause = c.source();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use alpaa_core::Kind;

    #[test]
    fn a_cut_request_counts_what_it_read() {
        let told = Usage {
            input: 10,
            cache_read: 0,
            cache_write: 0,
            output: 2,
            web_searches: 0,
            cache_write_long: 0,
        };
        assert_eq!(used(told, true, 100, 5000), told);
        assert_eq!(used(told, false, 100, 5000), Usage { output: 25, ..told });
        assert_eq!(
            used(Usage::default(), false, 7, 1250),
            Usage {
                cache_write: 1250,
                output: 2,
                ..Usage::default()
            },
            "bytes are not tokens: about four make one"
        );
        assert_eq!(
            used(Usage { output: 90, ..told }, false, 100, 5000).output,
            90,
            "a count the API told is never lowered"
        );
    }

    #[test]
    fn an_images_base64_is_no_text() {
        let img = alpaa_core::Img {
            mime: "image/png".into(),
            data: vec![0u8; 3_000_000].into(),
        };
        let b64 = "A".repeat(4_000_000);
        let text = format!("{{\"text\":\"{}\",\"image\":\"{b64}\"}}", "x".repeat(4000));
        let items = [Item::User {
            parts: Vec::new(),
            imgs: vec![img],
        }];
        let body = Body::new(text.clone(), &items);
        assert!(
            (1000..1100).contains(&(body.input - IMAGE_TOKENS)),
            "{}",
            body.input
        );
        assert_eq!(
            Body::new(text.clone(), &[]).input,
            tokens(text.len() as u64)
        );
    }

    #[test]
    fn a_key_that_cannot_be_sent_is_auth() {
        let e = match reqwest::Client::new()
            .post("http://127.0.0.1:9/")
            .header("x-api-key", "sk-a\nb")
            .build()
        {
            Err(e) => e,
            Ok(_) => panic!("a line break is no header value"),
        };
        assert!(e.is_builder());
        assert_eq!(unbuilt("sk-a\nb", &e).halt, Halt::Auth);
        assert_eq!(unbuilt("sk-ok", &e).halt, Halt::Reject);
    }

    #[test]
    fn cut_entries_are_marked() {
        let seen = vec![
            (Kind::Agent, "Hello ".to_string()),
            (Kind::Tool, "  ".to_string()),
        ];
        let step = fail("HTTP 500", &seen, Halt::Busy);
        assert_eq!(
            step.entries,
            vec![(Kind::Agent, format!("Hello\n[cut off: {BUSY}]"))]
        );
        let step = fail("stopped", &seen, Halt::Lost);
        assert_eq!(step.entries[0].1, "Hello\n[cut off: stopped]");
    }
}
