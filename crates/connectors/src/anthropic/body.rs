//! The Messages API request: cache marks on the system prompt, the marked blocks and (when the
//! end is marked) the top-level field; thinking adaptive and summarized; images in base64.

use alpaa_core::{Ask, Img, PDF, ToolSpec};
use base64::Engine;
use serde_json::{Map, Value, json};

use crate::agent::wire::Item;

/// Cache marks a request may carry, the top-level one included.
const MARKS: usize = 4;

fn mark() -> Value {
    json!({"type": "ephemeral"})
}

/// An image block, or a document block for a PDF (platform.claude.com, PDF support: a `document`
/// whose `source` is base64 under `application/pdf`).
pub(crate) fn image(img: &Img) -> Value {
    let data = base64::engine::general_purpose::STANDARD.encode(&img.data);
    let kind = if img.mime == PDF { "document" } else { "image" };
    json!({"type": kind, "source": {"type": "base64", "media_type": img.mime, "data": data}})
}

/// Content blocks: the texts (none empty), then the images.
pub(crate) fn content(texts: &[&str], imgs: &[Img]) -> Vec<Value> {
    let texts = texts
        .iter()
        .filter(|t| !t.is_empty())
        .map(|t| json!({"type": "text", "text": t}));
    texts.chain(imgs.iter().map(image)).collect()
}

/// An item as a message; `skip`: how many marked blocks to leave unmarked still (the earliest go when a
/// call carries more than a request takes).
fn message(item: &Item, skip: &mut usize) -> (&'static str, Vec<Value>) {
    match item {
        Item::User { parts, imgs } => {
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
            ("user", content)
        }
        Item::Turn(out) => ("assistant", out.clone()),
        Item::Back(backs) => {
            let content = backs
                .iter()
                .map(|b| {
                    json!({
                        "type": "tool_result",
                        "tool_use_id": b.id,
                        "content": content(&[&b.text], &b.imgs),
                        "is_error": b.fail,
                    })
                })
                .collect();
            ("user", content)
        }
    }
}

pub(super) fn body(
    ask: &Ask,
    items: &[Item],
    tools: &[ToolSpec],
    max: u64,
) -> Result<Value, String> {
    let defs: Vec<Value> = tools
        .iter()
        .map(|t| json!({"name": t.name, "description": t.description, "input_schema": t.schema, "eager_input_streaming": true}))
        .collect();
    let end_marked = ask.blocks.last().is_some_and(|b| b.mark);
    let system = !ask.system.is_empty();
    let room = MARKS - usize::from(system) - usize::from(end_marked);
    let marked: usize = items
        .iter()
        .map(|i| {
            if let Item::User { parts, .. } = i {
                parts.iter().filter(|p| p.mark).count()
            } else {
                0
            }
        })
        .sum();
    let mut skip = marked.saturating_sub(room);
    let mut messages: Vec<Value> = Vec::new();
    for item in items {
        let (role, content) = message(item, &mut skip);
        match messages.last_mut() {
            Some(top) if top["role"] == role => {
                if let Some(list) = top["content"].as_array_mut() {
                    list.extend(content);
                }
            }
            _ => messages.push(json!({"role": role, "content": content})),
        }
    }
    let mut body = Map::new();
    body.insert("model".into(), json!(ask.pick.model));
    body.insert("max_tokens".into(), json!(max));
    body.insert("stream".into(), json!(true));
    if system {
        body.insert(
            "system".into(),
            json!([{"type": "text", "text": &*ask.system, "cache_control": mark()}]),
        );
    }
    body.insert(
        "thinking".into(),
        json!({"type": "adaptive", "display": "summarized"}),
    );
    if let Some(effort) = &ask.pick.effort {
        body.insert("output_config".into(), json!({"effort": effort}));
    }
    if end_marked {
        body.insert("cache_control".into(), mark());
    }
    if !defs.is_empty() {
        body.insert("tools".into(), Value::Array(defs));
    }
    if ask.pick.speed.as_deref() == Some("fast") {
        body.insert("speed".into(), json!("fast"));
    }
    body.insert("messages".into(), Value::Array(messages));
    Ok(Value::Object(body))
}

#[cfg(test)]
mod tests {
    use super::*;
    use alpaa_core::{Block, Pick};

    fn ask(blocks: Vec<Block>) -> Ask {
        Ask {
            pick: Pick {
                connector: "c".into(),
                model: "claude-haiku-5-5".into(),
                effort: Some("high".into()),
                speed: None,
            },
            system: "sys".into(),
            blocks,
            imgs: Vec::new(),
            tools: None,
            foreground: false,
        }
    }

    #[test]
    fn marks_map_to_cache_control() {
        let a = ask(vec![
            Block::new("view", true),
            Block::new("state", false),
            Block::new("turn", true),
        ]);
        let items = [Item::User {
            parts: a.blocks.clone(),
            imgs: Vec::new(),
        }];
        let body = super::body(&a, &items, &[], 1000).unwrap();
        assert_eq!(body["system"][0]["cache_control"], mark());
        assert_eq!(body["cache_control"], mark());
        let content = &body["messages"][0]["content"];
        assert_eq!(content[0]["cache_control"], mark());
        assert!(content[1].get("cache_control").is_none());
        assert_eq!(content[2]["cache_control"], mark());
        assert_eq!(body["output_config"]["effort"], "high");
        assert_eq!(
            body["thinking"],
            json!({"type": "adaptive", "display": "summarized"})
        );
        assert!(body.get("tools").is_none());
        // Kept an hour: every mark asks for it, nothing added where none was.
        let mut long = body.clone();
        super::super::kept_an_hour(&mut long);
        let hour = json!({"type": "ephemeral", "ttl": "1h"});
        assert_eq!(long["system"][0]["cache_control"], hour);
        assert_eq!(long["cache_control"], hour);
        assert_eq!(long["messages"][0]["content"][2]["cache_control"], hour);
        assert!(
            long["messages"][0]["content"][1]
                .get("cache_control")
                .is_none()
        );
        let mut bare = json!({"messages": []});
        super::super::kept_an_hour(&mut bare);
        assert_eq!(bare, json!({"messages": []}));
    }

    #[test]
    fn an_unmarked_end_and_too_many_marks() {
        let a = ask(vec![
            Block::new("a", true),
            Block::new("b", true),
            Block::new("c", true),
            Block::new("task", false),
        ]);
        let items = [Item::User {
            parts: a.blocks.clone(),
            imgs: Vec::new(),
        }];
        let body = super::body(&a, &items, &[], 1000).unwrap();
        assert!(body.get("cache_control").is_none());
        let content = body["messages"][0]["content"].as_array().unwrap();
        let marked: Vec<bool> = content
            .iter()
            .map(|c| c.get("cache_control").is_some())
            .collect();
        assert_eq!(marked, vec![true, true, true, false]);
        let a = ask(vec![
            Block::new("a", true),
            Block::new("b", true),
            Block::new("c", true),
            Block::new("end", true),
        ]);
        let items = [Item::User {
            parts: a.blocks.clone(),
            imgs: Vec::new(),
        }];
        let body = super::body(&a, &items, &[], 1000).unwrap();
        let content = body["messages"][0]["content"].as_array().unwrap();
        let marked: Vec<bool> = content
            .iter()
            .map(|c| c.get("cache_control").is_some())
            .collect();
        assert_eq!(
            marked,
            vec![false, false, true, true],
            "system + 2 blocks + top-level = 4"
        );
    }

    #[test]
    fn a_pdf_goes_as_a_document_after_the_text() {
        let a = ask(vec![Block::new("read this", true)]);
        let pdf = Img {
            mime: PDF.into(),
            data: b"%PDF-1.7".as_slice().into(),
        };
        let items = [Item::User {
            parts: a.blocks.clone(),
            imgs: vec![pdf],
        }];
        let body = super::body(&a, &items, &[], 1000).unwrap();
        let content = &body["messages"][0]["content"];
        assert_eq!(content[0]["text"], "read this");
        assert_eq!(
            content[1],
            json!({"type": "document", "source": {"type": "base64", "media_type": "application/pdf", "data": "JVBERi0xLjc="}})
        );
    }
}
