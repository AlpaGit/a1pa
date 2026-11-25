//! Each connector's models and what they can do (AGENTS.md §6). An API key's provider lists its
//! own models (`listed`): this catalog then gives only what the list does not say (efforts,
//! default efforts, speeds, tiers, and the facts of a model the list says nothing of), and a
//! model neither knows takes the servers' safe values (`api_caps`).
//!
//! Context windows: Anthropic's model table (2026-10: 1M for the 5.5 family); OpenAI's as
//! Codex's model catalog lists them. Cache: Anthropic takes explicit marks, 4 per request,
//! found up to 20 blocks back, kept 5 minutes (MEMORY.md §6.1); OpenAI takes explicit
//! breakpoints on marked blocks, kept 30 minutes; the CLIs cache on
//! their own, so marks do not apply.
//!
//! Google's models, with the pages they were read in and when, are in `google`.
//!
//! Speeds, as each provider's documentation lists them (read 2026-11-09, docs/CONNECTORS.md §7):
//! Anthropic's fast mode on Opus 5.5 (also on Opus 5 and 4.8, which these catalogs do not list),
//! Claude Code's on the Opus it runs; OpenAI's Fast on every model here and Ultrafast on GPT-6
//! Astra and GPT-6.1 Sol; Codex's Fast with a ChatGPT sign-in. Codex's Ultrafast depends on the
//! plan: only what its own model list tells (`codex_limits`) offers it.
//!
//! Default efforts, the level a model runs at when none is asked (read 2026-11-09): Anthropic's
//! effort page (platform.claude.com, "Effort": Opus 5.5 and Haiku 5.5 default to medium, Sonnet
//! 5.5 to high), Claude Code's model configuration (code.claude.com: medium for Opus 5.5, Sonnet
//! 5.5 and Haiku 5.5, which its aliases stand for), OpenAI's reasoning guide
//! (developers.openai.com: medium for GPT-6.1 Sol, GPT-6 Sol and GPT-6 Luna; none said for the
//! others, left `None`). Codex's own model list says each one's (`codex_limits`).

use alpaa_core::{CacheCaps, Caps, ImageCaps};

use crate::listed::Told;
use crate::server::UNKNOWN_CONTEXT;

/// A model as its provider names it, and the speeds it runs at beyond its normal one
/// (`alpaa_core::FAST`, `ULTRAFAST`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Model {
    pub id: &'static str,
    /// The light tier of its family: cheap and fast, the compactor's (docs/MEMORY.md §4.4).
    pub light: bool,
    /// The middle tier of its family, below the best and above the light one: what writes a
    /// title or a commit message, and reviews a conversation's goal (`goal`).
    pub middle: bool,
    /// Offered only where its provider's list names it (a model not every key has): a key not
    /// read yet neither shows it nor takes it, for a tier or a switch.
    pub listed_only: bool,
    pub speeds: &'static [&'static str],
    /// The effort it runs at when none is asked, as its provider documents it; None: the
    /// documentation says none (`connect::Offering::default_effort` then picks one).
    pub default_effort: Option<&'static str>,
    /// Its context window, in tokens.
    pub context: u64,
    /// The least effort at which it was seen to look into a conversation's memory on its own (a
    /// zoom, docs/MEMORY.md §5) where a lower one was seen not to: below it, the model's panel
    /// says so. None: never seen to need one.
    pub recalls_from: Option<&'static str>,
}

/// The efforts every model here takes, least first.
pub const EFFORTS: [&str; 5] = ["low", "medium", "high", "xhigh", "max"];

/// Normal only.
const NORMAL: &[&str] = &[];
/// Fast too (docs/CONNECTORS.md §7).
const FAST: &[&str] = &[alpaa_core::FAST];
/// Fast and ultrafast.
const FASTEST: &[&str] = &[alpaa_core::FAST, alpaa_core::ULTRAFAST];

pub const ANTHROPIC: &[Model] = &[
    Model {
        id: "claude-opus-5-5",
        light: false,
        middle: false,
        listed_only: false,
        speeds: FAST,
        default_effort: Some("medium"),
        context: 1_000_000,
        recalls_from: None,
    },
    Model {
        id: "claude-sonnet-5-5",
        light: false,
        middle: true,
        listed_only: false,
        speeds: NORMAL,
        default_effort: Some("high"),
        context: 1_000_000,
        recalls_from: None,
    },
    Model {
        id: "claude-haiku-5-5",
        light: true,
        middle: false,
        listed_only: false,
        speeds: NORMAL,
        default_effort: Some("medium"),
        context: 1_000_000,
        recalls_from: None,
    },
];

/// Best first: a key shows these in this order and a new conversation takes the first. Terra,
/// the middle tier (titles, commit messages), only where the key's list names it: not every key
/// has it; its window is Codex's catalog's, its speeds as for every model here but Sol and Astra.
pub const OPENAI: &[Model] = &[
    Model {
        id: "gpt-6.1-sol",
        light: false,
        middle: false,
        listed_only: false,
        speeds: FASTEST,
        default_effort: Some("medium"),
        context: 500_000,
        recalls_from: None,
    },
    Model {
        id: "gpt-6.1-terra",
        light: false,
        middle: true,
        listed_only: true,
        speeds: FAST,
        default_effort: None,
        context: 500_000,
        recalls_from: None,
    },
    Model {
        id: "gpt-6-astra",
        light: false,
        middle: false,
        listed_only: false,
        speeds: FASTEST,
        default_effort: None,
        context: 272_000,
        recalls_from: None,
    },
    Model {
        id: "gpt-6-luna",
        light: true,
        middle: false,
        listed_only: false,
        speeds: FAST,
        default_effort: Some("medium"),
        context: 272_000,
        recalls_from: None,
    },
];

/// Claude Code takes aliases for the latest of each family.
pub const CLAUDE_CODE: &[Model] = &[
    Model {
        id: "opus",
        light: false,
        middle: false,
        listed_only: false,
        speeds: FAST,
        default_effort: Some("medium"),
        context: 1_000_000,
        recalls_from: None,
    },
    Model {
        id: "sonnet",
        light: false,
        middle: true,
        listed_only: false,
        speeds: NORMAL,
        default_effort: Some("medium"),
        context: 1_000_000,
        recalls_from: None,
    },
    Model {
        id: "haiku",
        light: true,
        middle: false,
        listed_only: false,
        speeds: NORMAL,
        default_effort: Some("medium"),
        context: 1_000_000,
        recalls_from: None,
    },
];

/// Codex's models for a ChatGPT account, as its model catalog lists them. GPT-6 Luna looks into
/// a chat's memory on its own from the high effort only (live chats of 322 messages whose first
/// one ended past what its view line keeps, 2026-11-12: never at medium, three times out of
/// three, always at high, two out of two); GPT-6.1 Terra did at its default, low (2026-11-13,
/// three out of three).
pub const CODEX: &[Model] = &[
    Model {
        id: "gpt-6.1-sol",
        light: false,
        middle: false,
        listed_only: false,
        speeds: FAST,
        default_effort: Some("medium"),
        context: 500_000,
        recalls_from: None,
    },
    Model {
        id: "gpt-6.1-terra",
        light: false,
        middle: true,
        listed_only: false,
        speeds: FAST,
        default_effort: None,
        context: 500_000,
        recalls_from: None,
    },
    Model {
        id: "gpt-6-astra",
        light: false,
        middle: false,
        listed_only: false,
        speeds: FAST,
        default_effort: None,
        context: 272_000,
        recalls_from: None,
    },
    Model {
        id: "gpt-6-sol",
        light: false,
        middle: false,
        listed_only: false,
        speeds: FAST,
        default_effort: Some("medium"),
        context: 272_000,
        recalls_from: None,
    },
    Model {
        id: "gpt-6-luna",
        light: true,
        middle: false,
        listed_only: false,
        speeds: FAST,
        default_effort: Some("medium"),
        context: 272_000,
        recalls_from: Some("high"),
    },
];

/// How many calls may run at once: the API connectors take `JOBS` (docs/MEMORY.md §1); a CLI call is a
/// process of a few hundred MB, so an account runs fewer summaries, all its conversations together
/// (`cli::account`). The user's own work (turns) is never held by it.
pub(crate) const API_JOBS: u32 = 64;
pub(crate) const CLI_JOBS: usize = 12;

/// Anthropic's image limits (platform.claude.com, Vision, "Image limits and costs", read
/// 2026-11-08): 8000 px a side; 10 MB an image once in base64 (so 7.5 MB of bytes); past 20
/// images in a request a stricter side: "resize each image so that neither dimension exceeds
/// 3,000 px" keeps under it "on all platforms". A request may hold 128 MB: past 20 images,
/// 3000 px sides keep each far under the per-image bytes.
const ANTHROPIC_IMAGES: ImageCaps = ImageCaps {
    side: 8000,
    pixels: 8000 * 8000,
    bytes: 7_500_000,
    many: 20,
    many_side: 3000,
};

/// OpenAI's (developers.openai.com, Images and vision, read 2026-11-08): no size per image but
/// 512 MB a request, and at most 30 000 patches of 32 px an image, refused past that rather
/// than resized; the side is a resize target, not a limit, so only the pixels bind. 50 MB an
/// image keeps a request with a few of them far from 512 MB.
const OPENAI_IMAGES: ImageCaps = ImageCaps {
    side: u32::MAX,
    pixels: 30_000_000,
    bytes: 50_000_000,
    many: 0,
    many_side: u32::MAX,
};

fn context(list: &[Model], model: &str, default: u64) -> u64 {
    list.iter()
        .find(|m| m.id == model)
        .map_or(default, |m| m.context)
}

/// Whether `model` is one of `list`'s, a catalog written in a1pa.
pub(crate) fn known(list: &[Model], model: &str) -> bool {
    list.iter().any(|m| m.id == model)
}

/// What a model of an API key can do: what its provider's list said of it (`told`), else what
/// the catalog `list` writes, else the servers' safe values for a model neither knows (tools on,
/// no images, no reasoning, no PDF, `UNKNOWN_CONTEXT`: docs/CONNECTORS.md §1.3). What the API
/// sets for every model it serves (`cache`, `images`, how many calls at once) stays the API's.
fn api_caps(
    list: &[Model],
    model: &str,
    told: Told,
    cache: CacheCaps,
    images: ImageCaps,
    pdf_bytes: u64,
) -> Caps {
    let entry = list.iter().find(|m| m.id == model);
    let known = entry.is_some();
    Caps {
        vision: told.vision.unwrap_or(known),
        tools: true,
        reasoning: told.reasoning.unwrap_or(known),
        context: told
            .context
            .or(entry.map(|m| m.context))
            .unwrap_or(UNKNOWN_CONTEXT),
        cache,
        concurrency: API_JOBS,
        images,
        pdf_bytes: if told.pdf.unwrap_or(known) {
            pdf_bytes
        } else {
            0
        },
    }
}

/// The bytes of PDFs a Messages API request carries whole: under its 32 MB request, once in
/// base64 (a third more), with room for the rest of the request (platform.claude.com, PDF
/// support, read 2026-11-09: 32 MB a request, 600 pages, 100 for a 200k-token model).
const ANTHROPIC_PDF_BYTES: u64 = 20_000_000;

/// The same for a Responses API request: each file under 50 MB, and 50 MB for the files of a
/// request together, once in base64 (developers.openai.com, File inputs, read 2026-11-09).
const OPENAI_PDF_BYTES: u64 = 32_000_000;

pub(crate) fn anthropic(model: &str, told: Told) -> Caps {
    let cache = CacheCaps {
        explicit: true,
        marks: 4,
        lookback: 20,
        ttl_ms: 300_000,
    };
    api_caps(
        ANTHROPIC,
        model,
        told,
        cache,
        ANTHROPIC_IMAGES,
        ANTHROPIC_PDF_BYTES,
    )
}

pub(crate) fn openai(model: &str, told: Told) -> Caps {
    let cache = CacheCaps {
        explicit: true,
        marks: 4,
        lookback: 20,
        ttl_ms: 1_800_000,
    };
    api_caps(OPENAI, model, told, cache, OPENAI_IMAGES, OPENAI_PDF_BYTES)
}

pub(crate) fn claude_code(model: &str) -> Caps {
    Caps {
        vision: true,
        tools: true,
        reasoning: true,
        context: context(CLAUDE_CODE, model, context(ANTHROPIC, model, 200_000)),
        cache: CacheCaps {
            explicit: false,
            marks: 0,
            lookback: 0,
            ttl_ms: 300_000,
        },
        concurrency: CLI_JOBS as u32,
        images: ANTHROPIC_IMAGES,
        // It opens a PDF itself, page by page, from where a1pa keeps it (`Read`).
        pdf_bytes: 0,
    }
}

pub(crate) fn codex(model: &str) -> Caps {
    Caps {
        vision: true,
        tools: true,
        reasoning: true,
        context: context(CODEX, model, 272_000),
        cache: CacheCaps {
            explicit: false,
            marks: 0,
            lookback: 0,
            ttl_ms: 1_800_000,
        },
        concurrency: CLI_JOBS as u32,
        images: OPENAI_IMAGES,
        // Its app server takes no file but images: it opens a PDF itself, from where a1pa
        // keeps it.
        pdf_bytes: 0,
    }
}
