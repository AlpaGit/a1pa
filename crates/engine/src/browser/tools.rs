//! What the agents would read of the browser built in, in English, written once: three tools
//! (fixed, the same bytes in every prefix, docs/MEMORY.md §6) to open a page, read it and act on
//! it, as the user would in the same browser.
//!
//! Offered to no turn yet: the tools of a turn are the prefix of its every request, and three
//! more are a deviation of docs/MEMORY.md §7.1 the user validates first, on its measure (§12, the
//! replay `cache_with_browser_tools`).

use alpaa_core::ToolSpec;
use serde_json::json;

pub const OPEN: &str = "browser_open";
pub const READ: &str = "browser_read";
pub const ACT: &str = "browser_act";

/// Whether `name` is one of these tools.
pub fn is_ours(name: &str) -> bool {
    matches!(name, OPEN | READ | ACT)
}

/// The tools, in a fixed order.
pub fn specs() -> Vec<ToolSpec> {
    let page =
        json!({ "type": "integer", "description": "The page's number, as browser_open gave it." });
    // Allocated: the list, once per call that lists the tools.
    vec![
        ToolSpec {
            name: OPEN.into(),
            description: "Open an address in the browser this chat shares with the user, who sees the page too (a local dev server, a file, a site). Answers the page's number, its title and the start of its text.".into(),
            schema: json!({
                "type": "object",
                "additionalProperties": false,
                "properties": {
                    "url": { "type": "string", "description": "The address to open." },
                    "page": { "type": "integer", "description": "Go there in this page rather than a new one." }
                },
                "required": ["url"]
            }),
        },
        ToolSpec {
            name: READ.into(),
            description: "Read a page: its text, its elements (each with the number browser_act takes), a capture of what it shows, the lines of its console, or the requests it made.".into(),
            schema: json!({
                "type": "object",
                "additionalProperties": false,
                "properties": {
                    "page": page,
                    "what": { "type": "string", "enum": ["text", "elements", "capture", "console", "requests"] }
                },
                "required": ["page", "what"]
            }),
        },
        ToolSpec {
            name: ACT.into(),
            description: "Act on a page as the user would: click an element, type into it (Enter after it with submit), press a key, scroll, go back or forward, reload, or close the page. Elements are numbered by browser_read.".into(),
            schema: json!({
                "type": "object",
                "additionalProperties": false,
                "properties": {
                    "page": page,
                    "action": { "type": "string", "enum": ["click", "type", "key", "scroll", "back", "forward", "reload", "close"] },
                    "element": { "type": "integer" },
                    "text": { "type": "string", "description": "What to type, or the key (Enter, Escape, Tab, ArrowDown...)." },
                    "submit": { "type": "boolean" },
                    "dy": { "type": "integer", "description": "Pixels to scroll, down when positive." }
                },
                "required": ["page", "action"]
            }),
        },
    ]
}
