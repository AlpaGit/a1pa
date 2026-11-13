//! An API key's models, as its provider lists them (`GET /v1/models`, docs/CONNECTORS.md §1.1):
//! read at rest by the engine (`AnthropicApi::read_models`, `OpenAiApi::read_models`), nothing
//! generated, nothing billed, and kept by key for the whole process (`Said`), so every connector
//! built on that key tells a model a1pa's catalog does not know by what its provider said of it
//! (`models::anthropic`, `models::openai`, the wires' bodies), else by the servers' safe values.
//! The engine hands back what an earlier run read (`keep`), until its first read of this run.

use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::{Arc, LazyLock, Mutex};

use serde_json::Value;

use crate::ApiConfig;
use crate::classify::Class;
use crate::server::list;
use crate::server::{ListedModel, Protocol};

/// What a provider said of one model, as a request needs it; `None` where it said nothing.
// Copy: a handful of small values, read per request and per `caps`, never borrowed past them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Told {
    pub context: Option<u64>,
    pub max_output: Option<u64>,
    pub vision: Option<bool>,
    pub reasoning: Option<bool>,
    pub pdf: Option<bool>,
    /// Its API runs the provider's own web search for it.
    pub web_search: Option<bool>,
    /// It takes effort levels (`Some(false)`: the list says it takes none).
    pub efforts: Option<bool>,
}

/// The last list a key's provider gave, shared by the key's connectors.
#[derive(Default)]
pub(crate) struct Said {
    list: Mutex<Option<Arc<[ListedModel]>>>,
    /// The models whose requests the provider refused for its own web search (an organization
    /// that has it off, a model that lacks it): sent without it for the rest of the process.
    no_web: Mutex<Vec<String>>,
}

/// Every key's list, for the whole process, as an account's windows are kept by its folder
/// (`cli::account`): the connectors of a key are built anew at each change of the settings and
/// find it here. One entry per key and address used, a few at most.
static KEYS: LazyLock<Mutex<HashMap<u64, Arc<Said>>>> = LazyLock::new(Default::default);

/// One key at one address: the same key at another address (a compatible endpoint, a test
/// server) may list other models. Hashed: the map never holds the key itself.
fn key_of(base: &str, key: &str) -> u64 {
    let mut h = DefaultHasher::new();
    base.trim().trim_end_matches('/').hash(&mut h);
    key.trim().hash(&mut h);
    h.finish()
}

impl Said {
    /// What the provider at `base` said to `key`, shared by every connector on that key.
    pub(crate) fn of(base: &str, key: &str) -> Arc<Said> {
        let mut keys = KEYS.lock().unwrap_or_else(|p| p.into_inner());
        // Shared: the key's connectors read what its reads keep.
        Arc::clone(keys.entry(key_of(base, key)).or_default())
    }

    /// What it said of `model`: nothing when the model is not listed, or no read worked yet.
    pub(crate) fn told(&self, model: &str) -> Told {
        let refused = self
            .no_web
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .iter()
            .any(|m| m == model);
        let list = self.list.lock().unwrap_or_else(|p| p.into_inner());
        let told = list
            .iter()
            .flat_map(|l| l.iter())
            .find(|m| m.id == model)
            .map(|m| Told {
                context: m.context,
                max_output: m.max_output,
                vision: m.vision,
                reasoning: m.reasoning,
                pdf: m.pdf,
                web_search: m.web_search,
                efforts: m.efforts.as_ref().map(|e| !e.is_empty()),
            })
            .unwrap_or_default();
        Told {
            web_search: if refused {
                Some(false)
            } else {
                told.web_search
            },
            ..told
        }
    }

    /// A request on `model` refused for the provider's own web search (`why`, the provider's
    /// words): whether the search is now left out of its requests, so the request can go again
    /// at once without it (principle zero). False when the words name no web search, or it was
    /// left out already.
    pub(crate) fn refused_web(&self, model: &str, why: &str) -> bool {
        let lower = why.to_ascii_lowercase();
        if !(lower.contains("web_search") || lower.contains("web search")) {
            return false;
        }
        let mut no = self.no_web.lock().unwrap_or_else(|p| p.into_inner());
        if no.iter().any(|m| m == model) {
            return false;
        }
        tracing::info!("{model}: the provider refuses its web search here: sent without it");
        // Owned: the model's name outlives the request that taught it.
        no.push(model.to_string());
        true
    }

    fn keep(&self, list: Arc<[ListedModel]>) {
        *self.list.lock().unwrap_or_else(|p| p.into_inner()) = Some(list);
    }
}

/// Where `api` sends: its own address, or `own`, the provider's, when it sets none (as
/// `agent::Api` reads it).
pub(crate) fn base<'a>(api: &'a ApiConfig, own: &'a str) -> &'a str {
    api.base_url
        .as_deref()
        .filter(|b| !b.trim().is_empty())
        .unwrap_or(own)
}

/// Hands the key's connectors a list an earlier run read (the engine keeps the last one), as
/// if it had just been read; a read of this run replaces it.
pub(crate) fn keep(api: &ApiConfig, own: &str, list: Arc<[ListedModel]>) {
    Said::of(base(api, own), &api.key).keep(list);
}

/// Words that name a model for other work than chat: embeddings, voices, transcripts, images,
/// video, moderation, the web search and computer use models that take no other tool. Read in
/// the name only of a model whose entry says nothing of what it does (OpenAI's list: its id, its
/// date, its owner); a list that says it is read instead (`list::read`).
const OTHER_WORK: [&str; 14] = [
    "embedding",
    "embeddings",
    "whisper",
    "tts",
    "transcribe",
    "audio",
    "realtime",
    "image",
    "dall",
    "moderation",
    "sora",
    "search",
    "research",
    "computer",
];

/// Whether an entry says what its model does: a type of its own (beyond "model"), its
/// capabilities, its modalities or the parameters it takes (a field set to null says nothing).
fn says_its_use(entry: &Value) -> bool {
    let typed = entry["type"].as_str().is_some_and(|t| t != "model");
    typed
        || [
            "/capabilities",
            "/architecture",
            "/input_modalities",
            "/output_modalities",
            "/supported_parameters",
        ]
        .iter()
        .any(|p| entry.pointer(p).is_some_and(|v| !v.is_null()))
}

/// Whether a model's name holds one of `OTHER_WORK`'s words (`gpt-image-1`, `whisper-1`).
fn named_for_other_work(id: &str) -> bool {
    id.split(['-', '_', '.', ':', '/'])
        .any(|w| OTHER_WORK.iter().any(|o| o.eq_ignore_ascii_case(w)))
}

/// Why a key's model list could not be read.
// Clone: the engine's tests script one answer per read and hand each out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ListFailure {
    /// The provider answered and said no in its own words (a key without the right to list
    /// its models, without credit, an address that has no list), or with no list at all: asked
    /// again soon, it says the same. False: no answer (the network), a provider busy or
    /// failing, a limit, a page that is not JSON (a portal, a proxy): it passes.
    pub refused: bool,
    /// In the provider's or the network's words, the key masked.
    pub why: String,
}

impl std::fmt::Display for ListFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.why)
    }
}

/// The chat models the provider lists for `api`'s key, each once, in its order, with what it
/// says of each (at `base`, the provider's own address, unless `api` sets another); kept for the
/// key's connectors. An error says why and whether the provider refused; an answer that holds no
/// list at all is a refusal (it says nothing of the models).
pub(crate) async fn read(
    api: &ApiConfig,
    base: &str,
    protocol: Protocol,
) -> Result<Arc<[ListedModel]>, ListFailure> {
    let base = self::base(api, base);
    // Owned: the request's settings, with the address the connector itself sends to (one short
    // key and address, once per read).
    let asked = ApiConfig::new(api.key.as_str()).with_base_url(base);
    let body = list::fetch_classed(&asked, protocol, &[])
        .await
        .map_err(|(class, why)| ListFailure {
            refused: matches!(class, Some(Class::Auth | Class::Reject | Class::Credit)),
            why,
        })?;
    if !["/data", "/models"]
        .iter()
        .any(|p| body.pointer(p).is_some_and(Value::is_array))
        && !body.is_array()
    {
        return Err(ListFailure {
            refused: true,
            // Owned: the failure says why past this call.
            why: "the provider's answer holds no model list".to_string(),
        });
    }
    let entries = list::entries(&body);
    // Owned: the models read, one per entry at most, moved into the list kept below.
    let mut out: Vec<ListedModel> = Vec::with_capacity(entries.len());
    for entry in entries {
        let Some(m) = list::read(entry) else {
            continue;
        };
        let other_work = !says_its_use(entry) && named_for_other_work(&m.id);
        if !other_work && !out.iter().any(|o| o.id == m.id) {
            out.push(m);
        }
    }
    // Shared: the key's connectors keep one, the engine reads the other.
    let list: Arc<[ListedModel]> = out.into();
    Said::of(base, &api.key).keep(Arc::clone(&list));
    Ok(list)
}
