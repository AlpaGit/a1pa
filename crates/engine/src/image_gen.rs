//! Images the agent asks a1pa to make (`generate_image`, docs/MEMORY.md §7.14,
//! docs/CONNECTORS.md §6.19): the tool exists only while a connector of the user's makes images
//! (decided on the settings, never on what usage is left, so the tools stay fixed), and a1pa,
//! never the agent, picks who makes it, in the order of the "Image model" setting (`order`),
//! past those resting at their limit; a limit or an outage passes to the next one. The image is
//! kept once in the files' store (`files::Store`), its path given back, and it shows in the chat
//! under the turn's steps. The agent hears no budget nor usage: only that an image was made, or
//! why none could be.

use std::sync::Arc;

use alpaa_connectors::image_gen::{self, CodexImage, Made, Route, Unmade};
use alpaa_core::{Say, ToolSpec};
use serde_json::{Value, json};

use crate::Inner;
use crate::config::ConnectorConfig;

mod made;
mod named;
mod order;
pub mod said;

pub(crate) use made::kept_ids;
pub use made::{Image, kept_in};
pub(crate) use named::{Miss, Places};
pub use order::{Way, chosen, maker_of, mine, moved, moved_in, ordered, sort};

/// The tool's name.
pub const TOOL: &str = "generate_image";

/// What the tool's answer starts with when it made an image (`kept_ids`).
const MADE: &str = "Made the image (";

/// The tool, the same for every conversation that began with the same words: `began`, the
/// `Meta::prompt` it began with.
pub fn spec(began: u8) -> ToolSpec {
    use crate::conversations::{IMAGE_FROM, SCOPED_TOOLS};
    // A conversation that began with them (`SCOPED_TOOLS`) reads that a logo or an icon is
    // better written as an SVG; one that began before keeps the words it began with.
    let when = if began >= SCOPED_TOOLS {
        "Use it whenever the user asks for an image, a picture, a drawing or an illustration; a logo or an icon is better written as an SVG."
    } else {
        "Use it whenever the user asks for an image, a picture, a drawing, an illustration or a logo."
    };
    ToolSpec {
        name: TOOL.into(),
        // Allocated: the spec owns its words, once per call that lists the tools.
        description: format!(
            "Make an image from a description, whatever model you are: a1pa has it made by an image model of the user's and keeps it. The image shows in the chat; you get where it is kept. {when}"
        ),
        schema: if began >= IMAGE_FROM {
            // One that began with it (`IMAGE_FROM`) can start from images.
            json!({
                "type": "object",
                "properties": {
                    "prompt": { "type": "string", "description": "What the image shows, in detail: subject, style, colors, text in it." },
                    "size": { "type": "string", "enum": image_gen::SIZES, "description": "Its width and height in pixels; auto lets the model pick." },
                    "images": { "type": "array", "items": { "type": "string" }, "minItems": 1, "maxItems": image_gen::MOST_IMAGES, "description": "Images to start from, to change one or to make one after them (several are combined): each one's path, as this tool's answer or a message names it, or a file on this machine or in the conversation's folder." },
                },
                "required": ["prompt"],
            })
        } else {
            json!({
                "type": "object",
                "properties": {
                    "prompt": { "type": "string", "description": "What the image shows, in detail: subject, style, colors, text in it." },
                    "size": { "type": "string", "enum": image_gen::SIZES, "description": "Its width and height in pixels; auto lets the model pick." },
                },
                "required": ["prompt"],
            })
        },
    }
}

impl crate::Engine {
    /// The order a1pa asks the connectors that make images in, by id (`moved` gives it from the
    /// order now); empty: automatic.
    pub fn set_image_order(&self, order: Vec<String>) {
        self.set_config(|c| c.image_order = order);
    }

    /// Lets the ChatGPT accounts make images through their Codex (the app passes
    /// `connect::image_maker()` once its window shows, as it passes `read_plans`'s reader): an
    /// engine not given it asks none of them. Asked again, it changes nothing.
    pub fn make_images(&self, maker: crate::connect::ImageMaker) {
        let _ = self.inner.imager.set(maker);
    }
}

/// A connector that makes images: its id, its name, how it makes them and how to reach it.
struct Source {
    id: String,
    name: String,
    way: Way,
    how: How,
}

/// How a request reaches a connector that makes images.
enum How {
    /// Its Images API.
    Api(Route),
    /// A ChatGPT account's Codex (boxed: far larger than a route).
    Codex(Box<CodexWay>),
    /// A scenario's picture: no provider is ever reached.
    Stand,
}

/// A ChatGPT account, as its Codex is asked for an image: its settings, the model its turn runs
/// on with its effort, and what starts it (`Inner::imager`).
struct CodexWay {
    config: ConnectorConfig,
    model: String,
    effort: Option<String>,
    imager: crate::connect::ImageMaker,
}

/// The connectors resting at their image limit, until when (ms since the epoch), as the last
/// image asked of them told it: none of them is asked again before (a limit of images of its own,
/// which binds no turn). In memory only.
#[derive(Default)]
pub(crate) struct Resting(parking_lot::Mutex<std::collections::HashMap<String, i64>>);

impl Resting {
    fn until(&self, connector: &str) -> Option<i64> {
        let now = crate::conversations::now_ms();
        self.0.lock().get(connector).copied().filter(|&u| u > now)
    }

    fn rest(&self, connector: &str, until: i64) {
        // Owned: the connector's id is the key past this call.
        self.0.lock().insert(connector.to_string(), until);
    }
}

/// The types of image Codex's tool reads (its own decoders: PNG, JPEG, WebP, GIF).
const CODEX_READS: [&str; 4] = ["image/png", "image/jpeg", "image/webp", "image/gif"];

impl Inner {
    /// The connectors that make images, in the order a1pa asks them for conversation `id`
    /// (`order`): automatic, its own first when it makes them.
    fn image_makers(&self, id: &str) -> Vec<Source> {
        // Owned: the connector's id outlives the list's lock. A conversation that picked none
        // runs on the settings' default.
        let own = self.pick_of(id).map(|p| p.connector);
        // An account's Codex is asked only where something starts it (never a CLI of the user's
        // in a test). Shared: each account's way holds it.
        let imager = self.imager.get().map(Arc::clone);
        let pretend = self.pretend.get().is_some();
        let cfg = self.config.read();
        let usage = self.usage.lock();
        // Owned: the makers outlive the locks (a key and a few names each).
        let mut makers: Vec<Source> = ordered(&cfg)
            .into_iter()
            .filter(|c| makes(c, &usage))
            .filter_map(|c| {
                let way = maker_of(c)?;
                let how = match (way, &imager) {
                    _ if pretend => How::Stand,
                    (Way::Api(maker), _) => How::Api(order::route(c, maker)),
                    (Way::Codex, Some(imager)) => {
                        let offer = usage.offered(&c.id);
                        let (model, effort) = codex_pick(c, offer.as_deref())?;
                        How::Codex(Box::new(CodexWay {
                            // Cloned: the account's settings start its Codex past the lock.
                            config: c.clone(),
                            model,
                            effort,
                            imager: Arc::clone(imager),
                        }))
                    }
                    (Way::Codex, None) => return None,
                };
                Some(Source {
                    id: c.id.clone(),
                    name: c.name.clone(),
                    way,
                    how,
                })
            })
            .collect();
        if !chosen(&cfg)
            && let Some(own) = own
            && let Some(k) = makers.iter().position(|m| m.id == own)
        {
            let first = makers.remove(k);
            makers.insert(0, first);
        }
        makers
    }

    /// Whether a connector of the user's makes images: the tool exists then, and only then.
    pub(crate) fn makes_images(&self) -> bool {
        let cfg = self.config.read();
        let usage = self.usage.lock();
        cfg.connectors.iter().any(|c| makes(c, &usage))
    }

    /// Whether conversation `id`'s turns in a1pa's own loop (an API's) offer `generate_image`:
    /// one that began with it (`Meta::prompt`), while a connector makes images.
    pub(crate) fn image_tool_offered(&self, id: &str) -> bool {
        let began = self
            .convs
            .lock()
            .get(id)
            .is_some_and(|m| m.prompt >= crate::conversations::IMAGE_TOOLS);
        began && self.makes_images()
    }

    /// The tool's answer for conversation `id`: the image made, kept, and said where; or why
    /// none could be. `seen`: the asking model reads images, so the image goes with the answer.
    pub(crate) async fn image_tool(self: &Arc<Self>, id: &str, input: &Value, seen: bool) -> Say {
        let Some(prompt) = input["prompt"]
            .as_str()
            .map(str::trim)
            .filter(|p| !p.is_empty())
        else {
            return Say::text("error: give the image's description in prompt.");
        };
        let size = input["size"].as_str();
        let mut makers = self.image_makers(id);
        if makers.is_empty() {
            return Say::text("error: no connector of the user's makes images now.");
        }
        // The images to start from, by their names (`images`; one as `image` from a schema of
        // before is taken too).
        let named = match named::starts(input) {
            Ok(named) => named,
            Err(why) => return Say::text(why),
        };
        // From images: only the makers that take as many, and none read for nothing.
        if !named.is_empty() {
            makers.retain(|m| m.way.most_images() >= named.len());
            if makers.is_empty() {
                return Say::text(
                    "error: no image model of the user's can start from these images: make it from its description alone, with fewer images, or tell the user.",
                );
            }
        }
        // Read and made ready once for every connector asked: an API takes them as data URLs
        // (shared with each request), an account's Codex reads the files itself (of the types it
        // reads). Allocated: their URLs and paths, a few.
        let mut start: Vec<Arc<str>> = Vec::with_capacity(named.len());
        let mut paths: Vec<std::path::PathBuf> = Vec::with_capacity(named.len());
        for name in named {
            let api = makers.iter().any(|m| !matches!(m.how, How::Codex(_)));
            let (img, path) = match self.image_named(id, name, api).await {
                Ok(found) => found,
                Err(why) => return Say::text(why),
            };
            paths.push(path);
            if !CODEX_READS.contains(&&*img.mime) {
                makers.retain(|m| !matches!(m.how, How::Codex(_)));
            }
            if api {
                match image_gen::prepare(img).await {
                    Some(url) => start.push(url),
                    // An account's Codex may still read it as it is.
                    None => makers.retain(|m| matches!(m.how, How::Codex(_))),
                }
            }
            if makers.is_empty() {
                // Allocated: the error's words, once, for the agent.
                return Say::text(format!(
                    "error: {name} could not be made ready for an image model of the user's."
                ));
            }
        }
        // Why each one could not, said if none could; and the first return of one at its limit.
        let mut why = Vec::new();
        let mut back: Option<i64> = None;
        let mut sooner = |until: i64| back = Some(back.map_or(until, |b: i64| b.min(until)));
        for maker in makers {
            if let Some(until) = self
                .limited(&maker.id)
                .or_else(|| self.image_resting.until(&maker.id))
            {
                sooner(until);
                // Allocated: why, once per connector passed.
                why.push(format!("{} is at its usage limit", maker.name));
                continue;
            }
            // A passing failure (no answer, a busy or failing provider) is asked again on the same
            // connector, 2 then 8 seconds later, before the next one; a Stop drops the wait.
            let mut waits = [2u64, 8].into_iter();
            let made = loop {
                let made = match &maker.how {
                    How::Stand => Ok(stand_in(maker.way.model())),
                    How::Api(route) => image_gen::make(route, prompt, size, &start).await,
                    How::Codex(way) => {
                        // Owned: the request outlives this call's borrows (a call of its own).
                        let ask = CodexImage {
                            prompt: prompt.to_string(),
                            size: size.map(str::to_string),
                            start: paths.clone(),
                            model: way.model.clone(),
                            effort: way.effort.clone(),
                        };
                        self.codex_image(way, ask).await
                    }
                };
                match (&made, waits.next()) {
                    (Err(no), Some(s)) if no.passing() => {
                        // The provider's words may quote the description: only at trace.
                        tracing::info!("{}: no image yet, asked again", maker.id);
                        tracing::trace!("{}: {}", maker.id, no.why);
                        tokio::time::sleep(std::time::Duration::from_secs(s)).await;
                    }
                    _ => break made,
                }
            };
            match made {
                Ok(made) => return self.kept(id, &maker, made, seen).await,
                // The provider's words, as they are: no other connector would take it either.
                Err(no) if no.refused() => {
                    // With images to start from, an image may be what it refused.
                    let what = match paths.is_empty() {
                        false => "this request (its description or its images)",
                        true => "this description",
                    };
                    return Say::text(format!("error: the image model refused {what}: {}", no.why));
                }
                Err(no) => {
                    tracing::info!("{}: no image", maker.id);
                    tracing::trace!("{}: {}", maker.id, no.why);
                    // A limit that said when it lifts: the first return known, and none asked
                    // again before.
                    if let Some(until) = no.back {
                        self.image_resting.rest(&maker.id, until);
                        sooner(until);
                    }
                    // Allocated: why, once per connector tried.
                    why.push(match no.lacking {
                        true => format!("{} has no image model", maker.name),
                        false => format!("{}: {}", maker.name, no.why),
                    });
                }
            }
        }
        // The first return known, in the machine's time.
        let back = back
            .and_then(chrono::DateTime::from_timestamp_millis)
            .map(|t| {
                // Allocated: the time said, once.
                format!(
                    " The first one is back at {}.",
                    t.with_timezone(&chrono::Local).format("%Y-%m-%d %H:%M")
                )
            });
        // An error, as each provider's protocol has a tool fail: the agent tells the user or
        // goes on another way; the interfaces mark the step failed.
        Say::text(format!(
            "error: no image model is available right now ({}).{} Tell the user, or go on another way.",
            why.join("; "),
            back.as_deref().unwrap_or("")
        ))
    }

    /// The image `ask` describes, made by an account's Codex, whose windows are read again once
    /// it made one (they moved).
    async fn codex_image(
        self: &Arc<Self>,
        way: &CodexWay,
        ask: CodexImage,
    ) -> Result<Made, Unmade> {
        let made = (way.imager)(&way.config, &self.paths, ask).await;
        if made.is_ok() && self.plans.get().is_some() {
            // Owned: the read outlives this call (at most one every three minutes).
            let (inner, c) = (Arc::clone(self), way.config.clone());
            self.rt
                .spawn(async move { inner.read_plan(&c, crate::plans::cadence::FLOOR).await });
        }
        made
    }
}

/// Whether connector `c` makes images now: its way (`maker_of`), but a ChatGPT account whose plan,
/// as it told it, is Free (its Codex has no image tool).
pub(crate) fn makes(c: &ConnectorConfig, usage: &crate::usage::UsageBook) -> bool {
    let free = || {
        usage
            .get(&c.id)
            .and_then(|u| u.plan.as_deref())
            .is_some_and(|p| p.eq_ignore_ascii_case("free"))
    };
    match maker_of(c) {
        Some(Way::Codex) => !free(),
        Some(Way::Api(_)) => true,
        None => false,
    }
}

/// The model a ChatGPT account's image turn runs on: its light one (the turn only calls the
/// image tool), else, when the account lists its models without it, its default; at the "low"
/// effort where it takes it. None: it offers none.
fn codex_pick(
    c: &ConnectorConfig,
    offer: Option<&alpaa_connectors::Offer>,
) -> Option<(String, Option<String>)> {
    let o = crate::connect::Offering::with_offer(c, offer);
    let listed = offer.is_some_and(|o| !o.models.is_empty());
    let model = match o.light_model() {
        Some(light) if !listed || o.offers(light) => light,
        _ => o.default_model()?,
    };
    let effort = o.takes_effort(model, "low").then(|| "low".to_string());
    // Owned: the request names its model past the settings' lock.
    Some((model.to_string(), effort))
}

/// The picture a scenario's image tool makes, said made by `model`: a soft gradient, as an image
/// model's would show.
pub(crate) fn stand_in(model: &'static str) -> Made {
    let picture = image::RgbImage::from_fn(256, 256, |x, y| {
        image::Rgb([(120 + x / 4) as u8, (90 + y / 3) as u8, (200 - x / 8) as u8])
    });
    // Allocated: the PNG's bytes, once per stand-in.
    let mut bytes = Vec::new();
    let _ = picture.write_to(
        &mut std::io::Cursor::new(&mut bytes),
        image::ImageFormat::Png,
    );
    Made {
        bytes,
        model,
        text_in: 0,
        image_in: 0,
        out: 0,
        micros: 0,
    }
}

#[cfg(test)]
mod tests;
