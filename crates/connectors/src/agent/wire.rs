//! What an API's wire (Messages, Responses) gives the agent loop, and what it reads.

use std::time::Duration;

use alpaa_core::{Ask, Block, Event, ImageCaps, Img, Kind, ToolSpec, Usage};
use serde_json::Value;
use tokio::sync::mpsc::UnboundedSender;

/// One item of a call's conversation.
#[derive(Clone, Debug)]
pub(crate) enum Item {
    /// The user's text blocks and images.
    User { parts: Vec<Block>, imgs: Vec<Img> },
    /// The model's output, as its API gave it (sent back whole: thoughts and their signatures).
    Turn(Vec<Value>),
    /// Tool results.
    Back(Vec<Back>),
}

/// A tool's result for the call `id`.
#[derive(Clone, Debug)]
pub(crate) struct Back {
    pub id: String,
    pub text: String,
    pub fail: bool,
    pub imgs: Vec<Img>,
}

/// A tool call: its input (`None`: not JSON), and how it is logged (name and JSON input).
#[derive(Clone, Debug)]
pub(crate) struct Use {
    pub id: String,
    pub name: String,
    pub input: Option<Value>,
    pub text: String,
}

/// How a step ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Halt {
    /// Answered, no tools.
    Done,
    /// Answered with tool calls.
    Tools,
    /// Paused by the API: ask again as is.
    Again,
    /// Cut by the output limit: the next request goes on from it (`super::cut`).
    Cut,
    /// A passing failure: asked again.
    Busy,
    Down,
    Lost,
    Fail,
    Auth,
    Limit,
    /// The key has no credit left: only its owner can act.
    Credit,
    /// The provider rejects the request as it is (`classify::Class::Reject`): never asked again.
    Reject,
    /// What failed, nothing tells (`classify::Class::Unknown`).
    Unknown,
}

/// What one request gave: the output to send back, the tool calls, the messages to log (a
/// reply, a web source; tool calls are logged from `uses`, each before its result).
#[derive(Clone, Debug)]
pub(crate) struct Step {
    pub out: Vec<Value>,
    pub uses: Vec<Use>,
    pub entries: Vec<(Kind, String)>,
    pub halt: Halt,
    pub why: String,
}

impl Step {
    pub(crate) fn answered(out: Vec<Value>, uses: Vec<Use>, entries: Vec<(Kind, String)>) -> Step {
        let halt = if uses.is_empty() {
            Halt::Done
        } else {
            Halt::Tools
        };
        Step {
            out,
            uses,
            entries,
            halt,
            why: String::new(),
        }
    }

    pub(crate) fn halted(self, halt: Halt, why: impl Into<String>) -> Step {
        Step {
            halt,
            why: why.into(),
            ..self
        }
    }
}

/// What streams live: replies and thoughts go to the call's events; replies and tool calls as
/// they form are kept (`seen`) so a request cut short logs what it showed.
pub(crate) struct Live {
    events: UnboundedSender<Event>,
    pub seen: Vec<(Kind, String)>,
    /// Bytes of output read: a cut request's usage counts at least these.
    pub bytes: u64,
}

impl Live {
    pub(crate) fn new(events: UnboundedSender<Event>) -> Live {
        Live {
            events,
            seen: Vec::new(),
            bytes: 0,
        }
    }

    fn push(&mut self, kind: Kind, text: &str, fresh: bool) {
        match self.seen.last_mut() {
            Some((k, t)) if *k == kind && !fresh => t.push_str(text),
            _ => self.seen.push((kind, text.to_string())),
        }
    }

    /// Sends an event as is.
    pub(crate) fn send(&self, ev: Event) {
        let _ = self.events.send(ev);
    }

    pub(crate) fn text(&mut self, text: &str) {
        self.bytes += text.len() as u64;
        self.push(Kind::Agent, text, false);
        let _ = self.events.send(Event::Text(text.to_string()));
    }

    pub(crate) fn thought(&mut self, text: &str) {
        self.bytes += text.len() as u64;
        let _ = self.events.send(Event::Thought(text.to_string()));
    }

    /// A tool call as it forms: its name (`fresh`), then its input's JSON in pieces.
    pub(crate) fn tool(&mut self, text: &str, fresh: bool) {
        self.bytes += text.len() as u64;
        self.push(Kind::Tool, text, fresh);
    }
}

/// An API: where it is, how a request looks, how its stream reads into a step.
pub(crate) trait Wire: Send + Sync + 'static {
    type State: Send;

    /// Silent this long, a stream is dead.
    const IDLE: Duration;
    /// How long the provider keeps an unused cache entry.
    const TTL: Duration;
    /// The endpoint, after the base URL.
    const PATH: &'static str;
    /// The provider's own base URL.
    const BASE: &'static str;

    /// Silent this long, a stream is dead: the API's own, unless a connector set its own.
    fn idle(&self) -> Duration {
        Self::IDLE
    }

    /// How long the provider keeps an unused cache entry of `model`.
    fn ttl(&self, model: &str) -> Duration {
        let _ = model;
        Self::TTL
    }

    /// Whether a request needs a key: a server on the machine often takes none.
    fn needs_key(&self) -> bool {
        true
    }

    /// The API's headers; an empty `key` sends none of its own.
    fn headers(&self, key: &str, ask: &Ask) -> Vec<(&'static str, String)>;

    /// Headers the user added to this connector, sent after the API's (`headers` leaves out
    /// those they replace).
    fn extra(&self) -> &[(String, String)] {
        &[]
    }

    /// The body, writing `max` tokens at most; an error: the pick cannot run here.
    fn body(
        &self,
        ask: &Ask,
        items: &[Item],
        tools: &[ToolSpec],
        max: u64,
    ) -> Result<Value, String>;

    fn start(&self, ask: &Ask) -> Self::State;

    /// Reads one event; whether it is the last.
    fn read(&self, st: &mut Self::State, ev: &Value, live: &mut Live) -> bool;

    /// The stream ended before `read` saw a last event, by its `[DONE]` (`sentinel`) or by the
    /// connection closing: whether what it read is a whole response. An API whose stream ends
    /// with an event of its own never is.
    fn ended(&self, st: &Self::State, sentinel: bool) -> bool {
        let _ = (st, sentinel);
        false
    }

    /// A request refused for something it sent that `model` lacks: whether the wire stops
    /// sending it, so the request can go again at once (principle zero).
    fn repair(&self, model: &str, why: &str) -> bool {
        let _ = (model, why);
        false
    }

    /// The event that shows the response began (single flight: the entry is readable).
    fn begun(&self, ev: &Value) -> bool;

    fn step(&self, st: &mut Self::State) -> Step;

    fn usage(&self, st: &Self::State) -> Usage;

    /// The speed the response ran at, as the API tells it (`Some(None)`: normal); None when it
    /// does not say. Told before the usage, which it prices.
    fn speed(&self, st: &Self::State) -> Option<Option<String>> {
        let _ = st;
        None
    }

    /// The images `model` takes (`crate::images`).
    fn images(&self, model: &str) -> ImageCaps;

    /// The agent's earlier reply as the API's own output, to replay a chat with Smart-Compact
    /// off (docs/MEMORY.md §9 bis, `ToolHost::past`); None: replayed as the user's text, saying
    /// whose it was.
    fn said(&self, text: &str) -> Option<Vec<Value>> {
        let _ = text;
        None
    }
}

impl Item {
    /// The images it carries, to fit to the model's limits before a request.
    pub(crate) fn imgs_mut(&mut self) -> Box<dyn Iterator<Item = &mut Img> + '_> {
        match self {
            Item::User { imgs, .. } => Box::new(imgs.iter_mut()),
            Item::Back(backs) => Box::new(backs.iter_mut().flat_map(|b| b.imgs.iter_mut())),
            Item::Turn(_) => Box::new(std::iter::empty()),
        }
    }
}

/// A tool call's input as JSON (`None`: not JSON); an empty one is `{}`.
pub(crate) fn parse(json: &str) -> Option<Value> {
    serde_json::from_str(if json.trim().is_empty() { "{}" } else { json }).ok()
}
