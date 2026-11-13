//! Whose Images API a request goes to, and how each one differs from OpenAI's: the same
//! endpoint (`/images/generations`, `/images/edits`) and the same answer (`data[0].b64_json`),
//! with fields of its own. Each read in the provider's own documentation on 2026-11-12:
//!
//! - OpenAI (developers.openai.com, image generation guide and API reference): `size` in pixels,
//!   a GPT image model always answers in base64, `usage` in tokens; an image to start from in
//!   `images: [{"image_url"}]`.
//! - xAI (docs.x.ai, images API reference and models page): `response_format: "b64_json"`,
//!   `aspect_ratio` rather than a size (`1:1`, `3:2`, `2:3`… or `auto`), `usage.cost_in_usd_ticks`
//!   (10,000,000,000 ticks to the dollar); an image to start from in `image: {"url"}`, a base64
//!   data URL taken.
//! - Google Gemini (aistudio.google.com, OpenAI compatibility, image generation guide and pricing
//!   page): `prompt`, `model`, `n`, `size` and `response_format` taken, any other field ignored,
//!   no edits endpoint named; the answer says no tokens, each image priced by the page.

use serde_json::{Value, json};

/// Whose Images API a connector reaches: OpenAI's own (an API key), or a service whose API takes
/// the same endpoint (a server of the user's set up from that service's preset).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Maker {
    OpenAi,
    Xai,
    Google,
}

/// OpenAI's models, in order: the one its guide names for new integrations first, then those a
/// project that lacks it may have (a model the key cannot use is answered 404 or 403, and the
/// next is tried). `gpt-image-1` stopped on 2026-10-23 (its API reference).
const OPENAI: [&str; 5] = [
    "gpt-image-2.6-flare",
    "gpt-image-2.5-flare",
    "gpt-image-2",
    "gpt-image-1.5",
    "gpt-image-1-mini",
];

/// xAI's image models, the newest first (its models page).
const XAI: [&str; 2] = ["grok-imagine-image-2.0", "grok-imagine-image"];

/// Gemini's image models: the one its guide recommends for new projects first, then the others
/// its pricing page lists, the one it says shuts down on 2027-03-15 last.
const GOOGLE: [&str; 5] = [
    "gemini-nano-banana-2.1",
    "gemini-3.1-flash-image",
    "gemini-3.1-flash-lite-image",
    "gemini-3-pro-image",
    "gemini-2.5-flash-image",
];

impl Maker {
    /// The maker a server's preset names (`xai`, `google`): None for a service without an
    /// images API that takes this endpoint, or a server set up from nothing.
    pub fn of_preset(preset: &str) -> Option<Maker> {
        match preset {
            "xai" => Some(Maker::Xai),
            "google" => Some(Maker::Google),
            _ => None,
        }
    }

    /// Its models, asked in this order.
    pub fn models(self) -> &'static [&'static str] {
        match self {
            Maker::OpenAi => &OPENAI,
            Maker::Xai => &XAI,
            Maker::Google => &GOOGLE,
        }
    }

    /// Its address when the connector sets none.
    pub(super) fn base(self) -> &'static str {
        match self {
            Maker::OpenAi => "https://api.openai.com/v1",
            Maker::Xai => "https://api.x.ai/v1",
            Maker::Google => "https://generativelanguage.googleapis.com/v1beta/openai",
        }
    }

    /// How many images it makes one from (an edits endpoint its documentation names): OpenAI's
    /// 16, xAI's 5 ("multi-image editing supports up to 5 source images"), Gemini's none.
    pub fn most_images(self) -> usize {
        match self {
            Maker::OpenAi => 16,
            Maker::Xai => 5,
            Maker::Google => 0,
        }
    }

    /// The request's body: `size` one of `SIZES`, `start` the images to start from as data URLs.
    pub(super) fn body(
        self,
        model: &str,
        prompt: &str,
        size: &str,
        start: &[std::sync::Arc<str>],
    ) -> Value {
        // Allocated: each request owns its body (its text sent once).
        let mut body = json!({"model": model, "prompt": prompt, "n": 1});
        match self {
            Maker::OpenAi => body["size"] = json!(size),
            Maker::Xai => {
                body["response_format"] = json!("b64_json");
                // Its shapes, said as a ratio, `auto` the model's own choice as the tool says.
                let ratio = match size {
                    "1024x1024" => "1:1",
                    "1536x1024" => "3:2",
                    "1024x1536" => "2:3",
                    _ => "auto",
                };
                body["aspect_ratio"] = json!(ratio);
            }
            // `size` is taken, its values named nowhere, and `aspect_ratio` goes in `extra_body`
            // in a shape its page does not show: the model's own choice.
            Maker::Google => body["response_format"] = json!("b64_json"),
        }
        // Allocated: the body owns its copies of the images' URLs, once per request (the API
        // takes them within the JSON body).
        match (self, start) {
            (_, []) | (Maker::Google, _) => {}
            (Maker::OpenAi, _) => {
                let urls: Vec<Value> = start.iter().map(|u| json!({ "image_url": &**u })).collect();
                body["images"] = Value::Array(urls);
            }
            // One in `image`, several as references in `images`.
            (Maker::Xai, [one]) => body["image"] = json!({ "url": &**one }),
            (Maker::Xai, _) => {
                let urls: Vec<Value> = start.iter().map(|u| json!({ "url": &**u })).collect();
                body["images"] = Value::Array(urls);
            }
        }
        body
    }

    /// What an image `model` made cost, in micro-USD, rounded up: the provider's own count when
    /// its answer says one (xAI), else its tokens (OpenAI) or its image (Google, xAI without a
    /// count) at the pricing page's rates (read 2026-11-12, Standard).
    pub(super) fn micros(self, model: &str, answer: &Value, tokens: [u64; 3]) -> u64 {
        match self {
            Maker::OpenAi => {
                // USD per million tokens: text in, image in, image out.
                let rates: [f64; 3] = match model {
                    "gpt-image-1-mini" => [2.0, 2.5, 8.0],
                    "gpt-image-1.5" => [5.0, 8.0, 32.0],
                    _ => [5.0, 8.0, 30.0],
                };
                // Nano-USD per token (USD per million × 1000): the sum is exact integer math.
                let total: u128 = tokens
                    .iter()
                    .zip(rates)
                    .map(|(n, usd)| u128::from(*n) * (usd * 1000.0).round() as u128)
                    .sum();
                u64::try_from(total.div_ceil(1000)).unwrap_or(u64::MAX)
            }
            Maker::Xai => match answer
                .pointer("/usage/cost_in_usd_ticks")
                .and_then(Value::as_u64)
            {
                // 10,000 ticks to the micro-USD.
                Some(ticks) => ticks.div_ceil(10_000),
                None => match model {
                    "grok-imagine-image" => 20_000,
                    _ => 40_000,
                },
            },
            // The page's price of an image at 1K; the prompt's tokens are not told.
            Maker::Google => match model {
                "gemini-3.1-flash-image" => 67_000,
                "gemini-3-pro-image" => 134_000,
                "gemini-2.5-flash-image" => 39_000,
                _ => 33_600,
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each provider's cost: OpenAI's tokens at its rates (1 000 text tokens in and 4 000 out,
    /// $0.005 and $0.12), xAI's own count in ticks, Gemini's image at its price.
    #[test]
    fn an_image_costs_what_its_provider_counts_or_its_page_lists() {
        let none = Value::Null;
        let tokens = [1_000, 0, 4_000];
        assert_eq!(Maker::OpenAi.micros(OPENAI[0], &none, tokens), 125_000);
        assert_eq!(
            Maker::OpenAi.micros("gpt-image-1-mini", &none, tokens),
            34_000
        );
        let counted = json!({"usage": {"cost_in_usd_ticks": 200_000_000}});
        assert_eq!(Maker::Xai.micros(XAI[0], &counted, [0; 3]), 20_000);
        assert_eq!(Maker::Xai.micros(XAI[0], &none, [0; 3]), 40_000);
        assert_eq!(
            Maker::Google.micros("gemini-3-pro-image", &none, [0; 3]),
            134_000
        );
    }
}
