//! A call's input as the protocol takes it: content blocks of a `session/prompt`.
//!
//! For an agent that takes no system prompt of the client's in a session's opening (`caps`), our
//! system prompt, word for word, opens the prompt before the view with Smart-Compact on
//! (docs/MEMORY.md §6: the same text every call, so the prefix stays the same); with it off,
//! only the user's instructions open a new session (§9 bis). Each of our blocks is a text block
//! of its own, in its order; the turn's images go last, when the agent takes images.

use alpaa_core::{Ask, Say};
use base64::Engine as _;
use serde_json::{Value, json};

use crate::cli::words::as_words;

fn text(t: &str) -> Value {
    json!({"type": "text", "text": t})
}

fn image(mime: &str, data: &[u8]) -> Value {
    json!({
        "type": "image",
        "mimeType": mime,
        "data": base64::engine::general_purpose::STANDARD.encode(data),
    })
}

/// The first prompt of a call. `system`: whether the system prompt (or, Smart-Compact off, the
/// user's instructions) opens it; `images`: whether the agent takes images.
pub(super) fn first(ask: &Ask, system: bool, images: bool, from: usize) -> Vec<Value> {
    let mut out = Vec::with_capacity(ask.blocks.len() + ask.imgs.len() + 1);
    if system && !ask.system.trim().is_empty() {
        out.push(text(&ask.system));
    }
    let last = ask.blocks.len().saturating_sub(1);
    for (i, b) in ask.blocks.iter().enumerate().skip(from) {
        // The turn's words are the user's: one that starts with `/` would run as one of the
        // agent's commands.
        let t = if i == last {
            as_words(&b.text)
        } else {
            b.text.as_str().into()
        };
        out.push(text(&t));
    }
    if images {
        out.extend(ask.imgs.iter().map(|i| image(&i.mime, &i.data)));
    }
    out
}

/// Messages handed to the call after its prompt ended, as a prompt of their own in the same
/// session.
pub(super) fn more(says: &[Say], images: bool) -> Vec<Value> {
    let joined = says
        .iter()
        .map(|s| s.text.as_str())
        .collect::<Vec<_>>()
        .join("\n\n");
    let mut out = vec![text(&as_words(&joined))];
    if images {
        out.extend(
            says.iter()
                .flat_map(|s| &s.imgs)
                .map(|i| image(&i.mime, &i.data)),
        );
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use alpaa_core::{Block, Img, Pick};
    use std::sync::Arc;

    fn ask() -> Ask {
        Ask {
            pick: Pick {
                connector: "a".into(),
                model: "m".into(),
                effort: None,
                speed: None,
            },
            system: "You are a1pa.".into(),
            blocks: vec![Block::new("view", true), Block::new("/goal ship", true)],
            imgs: vec![Img {
                mime: "image/png".into(),
                data: Arc::from(&b"png"[..]),
            }],
            tools: None,
            foreground: false,
        }
    }

    /// The system prompt opens it word for word, each block apart, the turn's words never a
    /// command; images only for an agent that takes them.
    #[test]
    fn the_first_prompt() {
        let blocks = first(&ask(), true, true, 0);
        assert_eq!(blocks[0], json!({"type": "text", "text": "You are a1pa."}));
        assert_eq!(blocks[1]["text"], "view");
        let turn = blocks[2]["text"].as_str().unwrap();
        assert!(turn.ends_with("/goal ship") && !turn.starts_with('/'));
        assert_eq!(blocks[3]["type"], "image");
        assert_eq!(blocks[3]["data"], "cG5n");
        let plain = first(&ask(), false, false, 0);
        assert_eq!(plain.len(), 2, "no system prompt, no image");
    }

    #[test]
    fn messages_handed_later() {
        let says = [Say::text("one"), Say::text("two")];
        assert_eq!(
            more(&says, false),
            [json!({"type": "text", "text": "one\n\ntwo"})]
        );
    }
}
