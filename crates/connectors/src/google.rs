//! Google's Gemini models, written once from Google's own documentation, for every route that
//! reaches them: a Gemini API key through the Google Gemini server preset today, a Google
//! account's CLI tomorrow (its slugs name the effort after the model: it finds the facts by the
//! base id, `gemini_model`).
//!
//! Read on 2026-11-21 in aistudio.google.com: "Models" (`/docs/models`, and each model's page
//! under it: a 1,048,576-token window, 65,536 tokens out by default, text, image, video, audio
//! and PDF in, function calling; 2.5 Flash and 2.5 Pro deprecated, routed to 3.5 Flash-Lite and
//! 3.8 Flash on 2026-12-01; Hydrogen and 3.5 Flash-Lite recommended for new projects),
//! "Thinking" (`/docs/thinking`: each model's levels and its default), "OpenAI compatibility"
//! (`/docs/openai`: `reasoning_effort` takes the level by its name, `none` turns thinking off on
//! 2.5 only), "Pricing" (`/docs/pricing`, Standard, paid tier) and "Context caching"
//! (`/docs/caching`: implicit caching on by default from 2.5 on, nothing to mark, no write
//! billed; Gemini 4 takes no explicit cache).

use crate::models::Model;

/// A Gemini model as Google documents it: its tier and default effort (`model`), and what a
/// route needs beyond them.
#[derive(Debug, PartialEq, Eq)]
pub struct Gemini {
    pub model: Model,
    /// The most tokens it writes in one response, by default.
    pub max_output: u64,
    pub vision: bool,
    /// It reads PDF documents whole.
    pub pdf: bool,
    /// Its thinking levels, least first, as `reasoning_effort` names them.
    pub efforts: &'static [&'static str],
}

/// The window of every model here: 1,048,576 tokens, input and output together.
const WINDOW: u64 = 1_048_576;
/// What each writes in one response by default (Gemini 4 writes more with long decode, which a
/// chat request does not ask for).
const OUT: u64 = 65_536;

/// Gemini 4 and 3.8 Flash: no `minimal` (3.8 Flash refuses it).
const LOW_HIGH: &[&str] = &["low", "medium", "high"];
/// Neon and Hydrogen, the only ones with `xhigh`.
const LOW_XHIGH: &[&str] = &["low", "medium", "high", "xhigh"];
/// The other 3.x models.
const MINIMAL_HIGH: &[&str] = &["minimal", "low", "medium", "high"];
/// 2.5 Flash-Lite: thinking off by default, `none` on the compatible endpoint.
const NONE_HIGH: &[&str] = &["none", "low", "medium", "high"];

const fn gemini(
    id: &'static str,
    light: bool,
    middle: bool,
    default_effort: &'static str,
    efforts: &'static [&'static str],
) -> Gemini {
    Gemini {
        model: Model {
            id,
            light,
            middle,
            listed_only: false,
            // Flex and Priority (`service_tier`) are tiers of their own, not wired.
            speeds: &[],
            default_effort: Some(default_effort),
            context: WINDOW,
            recalls_from: None,
        },
        max_output: OUT,
        vision: true,
        pdf: true,
        efforts,
    }
}

/// Google's text models, in the order a key shows them: Hydrogen first, the model a new
/// conversation takes (Google's recommendation for new projects, everyday coding and agentic
/// work); the middle tier 3.8 Flash (Google's newest Flash, for software engineering and
/// agents); the light tier 3.5 Flash-Lite (its fastest and most cost-effective 3.5 model,
/// recommended for new projects). The deprecated ones (`RETIRED`) are left out.
const LIST: [Gemini; 11] = [
    gemini("gemini-4-hydrogen", false, false, "high", LOW_XHIGH),
    gemini("gemini-4-carbon", false, false, "medium", LOW_HIGH),
    gemini("gemini-4-neon", false, false, "high", LOW_XHIGH),
    gemini("gemini-4-argon", false, false, "medium", LOW_HIGH),
    gemini("gemini-3.8-flash", false, true, "medium", LOW_HIGH),
    gemini("gemini-3.6-flash", false, false, "medium", MINIMAL_HIGH),
    gemini(
        "gemini-3.5-flash-lite",
        true,
        false,
        "minimal",
        MINIMAL_HIGH,
    ),
    gemini(
        "gemini-3.1-flash-lite",
        false,
        false,
        "minimal",
        MINIMAL_HIGH,
    ),
    gemini("gemini-3.1-pro-preview", false, false, "high", LOW_HIGH),
    gemini("gemini-3-flash-preview", false, false, "high", MINIMAL_HIGH),
    gemini("gemini-2.5-flash-lite", false, false, "none", NONE_HIGH),
];

pub const GEMINI: &[Gemini] = &LIST;

/// The tiers alone, as the other catalogs are written: drawn from `LIST` when compiled, so each
/// fact is written once.
const TIERS: [Model; LIST.len()] = {
    let mut out = [LIST[0].model; LIST.len()];
    let mut k = 1;
    while k < LIST.len() {
        out[k] = LIST[k].model;
        k += 1;
    }
    out
};

pub const GOOGLE: &[Model] = &TIERS;

/// Deprecated by Google (routed to another model from 2026-12-01): left out of what a key shows.
pub const RETIRED: &[&str] = &["gemini-2.5-flash", "gemini-2.5-pro"];

/// A Gemini model by its id, bare or as a model list may name it (`models/gemini-4-hydrogen`).
pub fn gemini_model(id: &str) -> Option<&'static Gemini> {
    let id = id.strip_prefix("models/").unwrap_or(id);
    GEMINI.iter().find(|g| g.model.id == id)
}
