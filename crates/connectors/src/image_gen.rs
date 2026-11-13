//! Images a provider makes (docs/CONNECTORS.md §6.19), through an Images API that takes OpenAI's
//! endpoint: `POST /images/generations`, a JSON body (`model`, `prompt`, `n` 1, and each
//! provider's own fields, `makers`), an answer whose `data[0].b64_json` holds the image. An image
//! to start from goes to `POST /images/edits` instead, within the same JSON body, as a data URL
//! (OpenAI's API reference, read 2026-11-12: up to 16 images for a GPT image model, an
//! `image_url` of 20,971,520 characters at most). Nothing here picks who makes it: the engine
//! does (`image_gen`).

mod makers;

pub use makers::Maker;

use std::time::Duration;

use base64::Engine as _;
use serde_json::Value;

use alpaa_core::{ImageCaps, Img};

use crate::ApiConfig;
use crate::classify::{self, Class};

/// How long an image may take: a large one at high quality takes a minute or two.
pub(crate) const WAIT: Duration = Duration::from_secs(300);

/// The most images a request starts from: OpenAI's GPT image models take 16 (API reference, read
/// 2026-11-12), the most any maker takes.
pub const MOST_IMAGES: usize = 16;

/// The image model a ChatGPT account's Codex asks (its image extension, Codex 0.166's source).
pub const CODEX_MODEL: &str = "gpt-image-2";

/// The most images Codex's image tool starts from (`referenced_image_paths`, its source).
pub const CODEX_MOST_IMAGES: usize = 5;

/// What a ChatGPT account's Codex is asked to make (`CodexCli::make_image`). Owned: the engine
/// hands it to a call that outlives the tool call's borrow.
pub struct CodexImage {
    /// The image's description, as the agent wrote it.
    pub prompt: String,
    /// One of `SIZES`: Codex's tool takes no size, so it is said in the prompt's words.
    pub size: Option<String>,
    /// Images to start from: files on this machine, `CODEX_MOST_IMAGES` at most.
    pub start: Vec<std::path::PathBuf>,
    /// The model the turn runs on (it only calls the tool: the account's light one), and its
    /// effort, if it takes one.
    pub model: String,
    pub effort: Option<String>,
}

/// The sizes the tool offers, as OpenAI's GPT image models take them, `auto` the model's own
/// choice (API reference, read 2026-11-12); another provider gets them in its own words.
pub const SIZES: [&str; 4] = ["auto", "1024x1024", "1536x1024", "1024x1536"];

/// The most bytes of an image to start from: its data URL, base64 and its head, stays within the
/// 20,971,520 characters the API takes for one (`image_url`, API reference, read 2026-11-12).
const REFERENCE_BYTES: usize = 15 * 1024 * 1024 - 1024;

/// Where an image request goes: the key and the address, whose API it is, and the headers of
/// the user's own (a server's: a name already sent is replaced).
pub struct Route {
    pub api: ApiConfig,
    pub maker: Maker,
    pub headers: Vec<(String, String)>,
}

/// An image made.
pub struct Made {
    /// The image itself, as the API sent it (PNG, or JPEG or WebP from some providers).
    pub bytes: Vec<u8>,
    /// The model that made it.
    pub model: &'static str,
    /// Its tokens, when the answer tells them: the prompt's text and images in, the image out.
    pub text_in: u64,
    pub image_in: u64,
    pub out: u64,
    /// What it cost, in micro-USD (`Maker::micros`).
    pub micros: u64,
}

/// Why no image came, in the provider's or the network's words (the key masked), and what kind
/// of failure it was (None: no answer at all, a network's).
#[derive(Debug)]
pub struct Unmade {
    pub(crate) class: Option<Class>,
    pub why: String,
    /// No image model is the key's (each one asked answered that it does not exist or the key
    /// has no access to it): another connector may have one.
    pub lacking: bool,
    /// The provider said its content rules refused the request (`CONTENT`).
    content: bool,
    /// When the limit that stopped it lifts, as the provider said it (ms since the epoch).
    pub back: Option<i64>,
}

/// Words a provider refuses a prompt or an image for its content with (OpenAI's "safety
/// system" and `moderation_blocked`, a "content policy"): only these make a refusal, never
/// another 400 (a bad key, a size it does not take), which another connector may not answer.
const CONTENT: [&str; 4] = ["safety", "moderation", "content policy", "content_policy"];

/// Whether `text` says a provider's content rules refused the request (`CONTENT`).
pub(crate) fn about_content(text: &str) -> bool {
    // Allocated: the words compared without case, once per failure read.
    let lower = text.to_ascii_lowercase();
    CONTENT.iter().any(|w| lower.contains(w))
}

impl Unmade {
    /// A failure with no answer, or one this code made (an answer it could not read).
    pub(crate) fn none(why: String) -> Unmade {
        Unmade {
            class: None,
            why,
            lacking: false,
            content: false,
            back: None,
        }
    }

    /// A failure of kind `class`, said by `why`.
    pub(crate) fn of(class: Class, why: String) -> Unmade {
        Unmade {
            class: Some(class),
            ..Unmade::none(why)
        }
    }

    /// The provider's content rules refused it, in `why`'s words.
    pub(crate) fn refusal(why: String) -> Unmade {
        Unmade {
            content: true,
            ..Unmade::of(Class::Reject, why)
        }
    }

    /// The provider refused this prompt (its content rules): asked again or elsewhere, it fails
    /// alike, and the agent hears its words.
    pub fn refused(&self) -> bool {
        self.content && self.class == Some(Class::Reject) && !self.lacking
    }

    /// A passing failure (no answer, a busy or failing provider): the same key, a moment later,
    /// may make it.
    pub fn passing(&self) -> bool {
        !self.lacking
            && matches!(
                self.class,
                None | Some(Class::Busy | Class::Down | Class::Unknown)
            )
    }
}

/// An image to start from as the edits endpoint takes it: a data URL, the image made smaller
/// only past what the API takes (off the async threads), its media type the one it really is.
/// Made once per tool call, then shared by every connector and model asked (`Arc`: the same
/// bytes for each request, never encoded again). None: it still does not fit (it could not be
/// read, or not made small enough), and no request would take it.
pub async fn prepare(img: Img) -> Option<std::sync::Arc<str>> {
    let caps = ImageCaps {
        bytes: REFERENCE_BYTES,
        ..ImageCaps::ANY
    };
    // Allocated: the list `fit_list` takes, one image.
    let fit = crate::images::fit_list(vec![img], caps, 1).await;
    let img = fit
        .into_iter()
        .next()
        .filter(|i| i.data.len() <= REFERENCE_BYTES)?;
    // Allocated: the data URL, once per tool call.
    let url = format!(
        "data:{};base64,{}",
        img.mime,
        base64::engine::general_purpose::STANDARD.encode(&img.data)
    );
    Some(url.into())
}

/// Asks `route` for the image `prompt` describes, at `size` (one of `SIZES`, else the model's
/// own choice), from `start` (`prepare`: images to change or to take after, none for an image
/// from the description alone), trying its maker's models in order while the key cannot use one.
pub async fn make(
    route: &Route,
    prompt: &str,
    size: Option<&str>,
    start: &[std::sync::Arc<str>],
) -> Result<Made, Unmade> {
    let size = size.filter(|s| SIZES.contains(s)).unwrap_or("auto");
    // One client for every model asked: its connections and TLS roots are kept between them.
    let http = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(10))
        .timeout(WAIT)
        .build()
        // Owned: the failure says why past this call.
        .map_err(|e| Unmade::none(e.to_string()))?;
    let mut last = None;
    for model in route.maker.models() {
        match ask(&http, route, model, prompt, size, start).await {
            Ok(made) => return Ok(made),
            // This model is not the key's (none of its projects has it, 404; or no access to it,
            // 403): the next one may be.
            Err(e)
                if matches!(e.class, Some(Class::Reject | Class::Auth))
                    && not_for_this_key(&e.why) =>
            {
                last = Some(e)
            }
            Err(e) => return Err(e),
        }
    }
    // None of them is the key's: never a refusal of the prompt, another connector may have one.
    Err(Unmade {
        lacking: true,
        // Owned: the failure says why past this call.
        ..last.unwrap_or_else(|| Unmade::none("no image model answered".to_string()))
    })
}

/// Whether a refusal says the model is not one the key can use (a missing or unknown model, no
/// access to it), not that the prompt was refused.
fn not_for_this_key(why: &str) -> bool {
    let lower = why.to_ascii_lowercase();
    [
        "model_not_found",
        "does not exist",
        "do not have access",
        "not have access",
        "is not found",
    ]
    .iter()
    .any(|w| lower.contains(w))
        || lower.starts_with("http 404")
}

async fn ask(
    http: &reqwest::Client,
    route: &Route,
    model: &'static str,
    prompt: &str,
    size: &str,
    start: &[std::sync::Arc<str>],
) -> Result<Made, Unmade> {
    let failed = Unmade::none;
    let base = route
        .api
        .base_url
        .as_deref()
        .filter(|b| !b.trim().is_empty())
        .unwrap_or(route.maker.base());
    let path = match start.is_empty() {
        false => "/images/edits",
        true => "/images/generations",
    };
    let url = crate::agent::endpoint(base, path).map_err(failed)?;
    let key = route.api.key.trim();
    let body = route.maker.body(model, prompt, size, start);
    // A header the user sets in place of one of ours replaces it (the request would send both).
    let theirs = |name: &str| {
        route
            .headers
            .iter()
            .any(|(n, _)| n.eq_ignore_ascii_case(name))
    };
    let mut req = http.post(url);
    if !theirs("content-type") {
        req = req.header("content-type", "application/json");
    }
    if !theirs("authorization") {
        // Owned: the request takes the header's value.
        req = req.header("authorization", format!("Bearer {key}"));
    }
    for (name, value) in &route.headers {
        // Borrowed: the request copies the user's header in.
        req = req.header(name.as_str(), value.as_str());
    }
    // Allocated below: the failures' words (`to_string`), each once, said past this call.
    let res = req
        // Allocated: the body's text, once per request.
        .body(body.to_string())
        .send()
        .await
        .map_err(|e| failed(classify::mask(&e.to_string())))?;
    let status = res.status().as_u16();
    let text = res
        .text()
        .await
        .map_err(|e| failed(classify::mask(&e.to_string())))?;
    if !(200..300).contains(&status) {
        let (mut class, why) = classify::http(status, None, &text);
        // An error given as a list of errors (Gemini's): the first one's message.
        // Allocated: what the agent may hear, once per failed request.
        let why = crate::server::listed(&text).map_or(why, |m| format!("HTTP {status}: {m}"));
        // Allocated: the body's words compared without case, once per failed request.
        let lower = text.to_ascii_lowercase();
        // A bad key answered under another status than 401 (Gemini's 400): the next connector.
        if crate::server::BAD_KEY.iter().any(|w| lower.contains(w)) {
            class = Class::Auth;
        }
        return Err(Unmade {
            class: Some(class),
            why: classify::scrub(&classify::mask(&why), key),
            lacking: false,
            content: CONTENT.iter().any(|w| lower.contains(w)),
            back: None,
        });
    }
    let answer: Value = serde_json::from_str(&text)
        .map_err(|_| failed("the provider's answer is not JSON".to_string()))?;
    let b64 = answer
        .pointer("/data/0/b64_json")
        .and_then(Value::as_str)
        .ok_or_else(|| failed("the provider's answer holds no image".to_string()))?;
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(b64)
        .map_err(|_| failed("the provider's image is not base64".to_string()))?;
    // Tokens the answer does not tell are none: its cost then comes from the page's price.
    let n = |p: &str| answer.pointer(p).and_then(Value::as_u64).unwrap_or(0);
    let tokens = [
        n("/usage/input_tokens_details/text_tokens"),
        n("/usage/input_tokens_details/image_tokens"),
        n("/usage/output_tokens"),
    ];
    Ok(Made {
        bytes,
        model,
        text_in: tokens[0],
        image_in: tokens[1],
        out: tokens[2],
        micros: route.maker.micros(model, &answer, tokens),
    })
}
