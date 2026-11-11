//! The parts of a Chat Completions exchange that are data alone: the messages a call's items
//! make (cache marks for an explicit cache, the blocks end to end otherwise, a tool's images as
//! the user's), the usage as servers count it, and structured thoughts joined from their pieces.

use alpaa_core::{Img, Usage};
use base64::Engine;
use serde_json::{Value, json};

use crate::agent::wire::Item;

pub(super) fn mark() -> Value {
    json!({"type": "ephemeral"})
}

pub(super) fn image(img: &Img) -> Value {
    // The request carries the image as text (a data URL), once per request it goes in.
    let data = base64::engine::general_purpose::STANDARD.encode(&img.data);
    json!({"type": "image_url", "image_url": {"url": format!("data:{};base64,{data}", img.mime)}})
}

/// The messages an item makes. `marks`: how many cache marks are left to place (explicit cache
/// only); the earliest marked blocks go unmarked when a call carries more than a request takes.
pub(super) fn messages(item: &Item, explicit: bool, skip: &mut usize, out: &mut Vec<Value>) {
    match item {
        Item::User { parts, imgs } => {
            if explicit {
                // Copied: each block into the request, its mark beside it.
                let mut content: Vec<Value> = parts
                    .iter()
                    .map(|p| {
                        let mut block = json!({"type": "text", "text": p.text});
                        if p.mark {
                            if *skip > 0 {
                                *skip -= 1;
                            } else {
                                block["cache_control"] = mark();
                            }
                        }
                        block
                    })
                    .collect();
                content.extend(imgs.iter().map(image));
                out.push(json!({"role": "user", "content": content}));
                return;
            }
            // The blocks end to end, as the engine wrote them: one text is what every server
            // takes, and a prefix the server saw is the same text from one call to the next.
            let text: String = parts.iter().map(|p| p.text.as_str()).collect();
            if imgs.is_empty() {
                out.push(json!({"role": "user", "content": text}));
            } else {
                let mut content = vec![json!({"type": "text", "text": text})];
                content.extend(imgs.iter().map(image));
                out.push(json!({"role": "user", "content": content}));
            }
        }
        // Copied: the turn's messages stay in the loop's history for the next request.
        Item::Turn(turn) => out.extend(turn.iter().cloned()),
        Item::Back(backs) => {
            // Copied: each result into the request (the loop keeps it for the next one).
            for b in backs {
                out.push(json!({"role": "tool", "tool_call_id": b.id, "content": b.text}));
            }
            // A tool's message holds text only: its images follow, as the user's.
            let imgs: Vec<Value> = backs
                .iter()
                .flat_map(|b| b.imgs.iter().map(image))
                .collect();
            if !imgs.is_empty() {
                out.push(json!({"role": "user", "content": imgs}));
            }
        }
    }
}

/// A count in a usage object, if it is there.
fn count(v: &Value, path: &str) -> Option<u64> {
    v.pointer(path).and_then(Value::as_u64)
}

pub(super) fn set_usage(usage: &mut Usage, u: &Value) {
    let prompt = count(u, "/prompt_tokens").unwrap_or(0);
    // Servers tell what they read from their cache in one of these ways.
    usage.cache_read = count(u, "/prompt_tokens_details/cached_tokens")
        .or_else(|| count(u, "/prompt_cache_hit_tokens"))
        .or_else(|| count(u, "/cached_tokens"))
        .or_else(|| count(u, "/num_cached_tokens"))
        .unwrap_or(0);
    usage.cache_write = count(u, "/prompt_tokens_details/cache_write_tokens").unwrap_or(0);
    usage.input = prompt.saturating_sub(usage.cache_read + usage.cache_write);
    usage.output = count(u, "/completion_tokens").unwrap_or(0);
}

/// A piece of `reasoning_details` joined to the one of its index: its texts appended, the rest
/// (a type, a signature) as the latest piece says.
pub(super) fn detail(details: &mut Vec<Value>, piece: &Value) {
    let at = piece["index"].as_u64().map(|i| i as usize);
    let same = details
        .iter_mut()
        .find(|d| at.is_some() && d["index"].as_u64().map(|i| i as usize) == at);
    // Owned: the details outlive the event their pieces come in (sent back with the reply).
    let (Some(old), Some(new)) = (same.and_then(Value::as_object_mut), piece.as_object()) else {
        details.push(piece.clone());
        return;
    };
    for (k, v) in new {
        match (old.get_mut(k), v) {
            (Some(Value::String(a)), Value::String(b)) if k != "type" && k != "signature" => {
                a.push_str(b)
            }
            _ => drop(old.insert(k.clone(), v.clone())),
        }
    }
}
