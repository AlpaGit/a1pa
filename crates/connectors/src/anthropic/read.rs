//! The Messages API stream: blocks built from pieces, tool inputs from JSON pieces, the stop
//! reason and its details, usage; the step it gave.

use alpaa_core::{Kind, Usage};
use serde_json::{Value, json};

use crate::agent::wire::{Halt, Live, Step, Use, parse};

/// A stream read so far: the content blocks, the JSON of each tool input that came in pieces,
/// how it stopped and why, its usage, an error.
#[derive(Default)]
pub(crate) struct State {
    blocks: Vec<Value>,
    json: Vec<Option<String>>,
    stop: String,
    why: Value,
    pub(super) usage: Usage,
    /// The speed its usage says it ran at (`usage.speed`: `fast`, `standard`).
    pub(super) speed: Option<String>,
    error: Option<Value>,
}

/// Appends `text` to a block's string field.
fn append(block: &mut Value, field: &str, text: &str) {
    match block.get_mut(field) {
        Some(Value::String(s)) => s.push_str(text),
        _ => block[field] = Value::String(text.to_string()),
    }
}

fn set_usage(usage: &mut Usage, u: &Value) {
    let get = |k: &str| u.get(k).and_then(Value::as_u64);
    usage.input = get("input_tokens").unwrap_or(usage.input);
    usage.cache_write = get("cache_creation_input_tokens").unwrap_or(usage.cache_write);
    // The part of it written for an hour (`cache_creation`, a part of the total:
    // platform.claude.com, prompt caching, read 2026-11-12), which costs more.
    if let Some(hour) = u["cache_creation"]["ephemeral_1h_input_tokens"].as_u64() {
        usage.cache_write_long = hour;
    }
    usage.cache_read = get("cache_read_input_tokens").unwrap_or(usage.cache_read);
    usage.output = get("output_tokens").unwrap_or(usage.output);
    // The searches its own web search ran, each billed, a failed one not (platform.claude.com,
    // pricing and web search tool, read 2026-11-12).
    usage.web_searches = u["server_tool_use"]["web_search_requests"]
        .as_u64()
        .unwrap_or(usage.web_searches);
}

/// The speed a response ran at, as its usage says (platform.claude.com, fast mode, read
/// 2026-11-09: `"fast"` or `"standard"`).
fn set_speed(speed: &mut Option<String>, u: &Value) {
    if let Some(said) = u["speed"].as_str() {
        // Owned: kept past the event (one short word, once a response).
        *speed = Some(said.to_string());
    }
}

/// What an event shows live: thoughts, replies, a tool call as it forms.
pub(crate) fn live(ev: &Value, live: &mut Live, name: impl Fn(&str) -> String) {
    let block = &ev["content_block"];
    let delta = &ev["delta"];
    if ev["type"] == "content_block_start"
        && block["type"]
            .as_str()
            .is_some_and(|t| t.ends_with("tool_use"))
    {
        live.tool(
            &format!("{} ", name(block["name"].as_str().unwrap_or_default())),
            true,
        );
    }
    match delta["type"].as_str() {
        Some("thinking_delta") => live.thought(delta["thinking"].as_str().unwrap_or_default()),
        Some("text_delta") => live.text(delta["text"].as_str().unwrap_or_default()),
        Some("input_json_delta") => {
            live.tool(delta["partial_json"].as_str().unwrap_or_default(), false)
        }
        _ => {}
    }
}

/// The text of a server tool's result: a search's pages one a line, each its address then its
/// title (a page whose title starts with "error:" never reads as a failed search, and a line
/// break in a title never splits its page).
fn result(c: &Value) -> String {
    if let Some(list) = c.as_array() {
        // Allocated: the result's text, written once for the pages it lists.
        let mut text = String::new();
        for r in list {
            if !text.is_empty() {
                text.push('\n');
            }
            text.push_str(r["url"].as_str().unwrap_or_default());
            let title = r["title"].as_str().unwrap_or_default();
            if !title.trim().is_empty() {
                text.push(' ');
                text.extend(
                    title
                        .chars()
                        .map(|ch| if ch.is_control() { ' ' } else { ch }),
                );
            }
        }
        return text;
    }
    // A search that failed (`web_search_tool_result_error`): its code, read as a failed call.
    if c["type"].as_str().is_some_and(|t| t.ends_with("_error")) {
        return format!("error: {}", c["error_code"].as_str().unwrap_or("unknown"));
    }
    if c["type"]
        .as_str()
        .is_some_and(|t| t.starts_with("encrypted"))
    {
        return format!(
            "(output encrypted by the API)\n{}",
            c["stderr"].as_str().unwrap_or_default()
        )
        .trim()
        .to_string();
    }
    if let Some(out) = c["stdout"].as_str() {
        return format!("{out}{}", c["stderr"].as_str().unwrap_or_default())
            .trim()
            .to_string();
    }
    c.to_string()
}

/// The messages of an output, in order: a run of text blocks (split where citations go) is one
/// reply; a server tool's result is logged. Thoughts are never logged; tool calls are logged
/// from the step's uses.
pub(crate) fn entries(out: &[Value]) -> Vec<(Kind, String)> {
    let mut entries: Vec<(Kind, String)> = Vec::new();
    let mut joined = false;
    for b in out {
        let ty = b["type"].as_str().unwrap_or_default();
        if ty == "text" {
            let text = b["text"].as_str().unwrap_or_default();
            match entries.last_mut() {
                Some((Kind::Agent, t)) if joined => t.push_str(text),
                _ => entries.push((Kind::Agent, text.to_string())),
            }
            joined = true;
            continue;
        }
        joined = false;
        // A call of a tool the API runs itself (its web search): logged as a tool call, as
        // the step's own uses are, its result right after it.
        if ty == "server_tool_use" {
            // Allocated: the call's line, once per entry logged.
            entries.push((
                Kind::Tool,
                format!("{} {}", b["name"].as_str().unwrap_or_default(), b["input"]),
            ));
            continue;
        }
        if ty.ends_with("_tool_result") {
            let text = result(&b["content"]);
            entries.push((
                Kind::Echo,
                if text.is_empty() {
                    "(no output)".into()
                } else {
                    text
                },
            ));
        }
    }
    entries
        .into_iter()
        .map(|(k, t)| (k, t.trim().to_string()))
        .filter(|(_, t)| !t.is_empty())
        .collect()
}

pub(super) fn read(st: &mut State, ev: &Value, out: &mut Live) -> bool {
    let index = ev["index"].as_u64().map(|i| i as usize);
    match ev["type"].as_str().unwrap_or_default() {
        "message_start" => {
            set_usage(&mut st.usage, &ev["message"]["usage"]);
            set_speed(&mut st.speed, &ev["message"]["usage"]);
        }
        "content_block_start" => {
            if let Some(i) = index {
                if st.blocks.len() <= i {
                    st.blocks.resize(i + 1, Value::Null);
                }
                st.blocks[i] = ev["content_block"].clone();
            }
            live(ev, out, str::to_string);
        }
        "content_block_delta" => {
            if let Some(i) = index.filter(|&i| i < st.blocks.len()) {
                let delta = &ev["delta"];
                let block = &mut st.blocks[i];
                match delta["type"].as_str().unwrap_or_default() {
                    "thinking_delta" => append(
                        block,
                        "thinking",
                        delta["thinking"].as_str().unwrap_or_default(),
                    ),
                    "text_delta" => {
                        append(block, "text", delta["text"].as_str().unwrap_or_default())
                    }
                    "signature_delta" => block["signature"] = delta["signature"].clone(),
                    "input_json_delta" => {
                        if st.json.len() <= i {
                            st.json.resize(i + 1, None);
                        }
                        st.json[i]
                            .get_or_insert_with(String::new)
                            .push_str(delta["partial_json"].as_str().unwrap_or_default());
                    }
                    "citations_delta" => {
                        match block.get_mut("citations").and_then(Value::as_array_mut) {
                            Some(list) => list.push(delta["citation"].clone()),
                            None => block["citations"] = json!([delta["citation"].clone()]),
                        }
                    }
                    _ => {}
                }
            }
            live(ev, out, str::to_string);
        }
        "message_delta" => {
            if let Some(stop) = ev["delta"]["stop_reason"].as_str() {
                st.stop = stop.to_string();
            }
            if !ev["delta"]["stop_details"].is_null() {
                st.why = ev["delta"]["stop_details"].clone();
            }
            set_usage(&mut st.usage, &ev["usage"]);
            set_speed(&mut st.speed, &ev["usage"]);
        }
        "error" => {
            st.error = Some(ev["error"].clone());
            return true;
        }
        "message_stop" => return true,
        _ => {}
    }
    false
}

pub(super) fn step(st: &mut State) -> Step {
    let mut uses = Vec::new();
    for (k, b) in st.blocks.iter_mut().enumerate() {
        if b.is_null() {
            continue;
        }
        if let Some(Some(json)) = st.json.get(k) {
            b["input"] = parse(json).unwrap_or(Value::Null);
        }
        let input = b.get("input").filter(|i| !i.is_null()).cloned();
        if b.get("input").is_some_and(Value::is_null) {
            b["input"] = json!({});
        }
        if b["type"] == "tool_use" {
            let name = b["name"].as_str().unwrap_or_default().to_string();
            let text = format!("{name} {}", b["input"]);
            uses.push(Use {
                id: b["id"].as_str().unwrap_or_default().to_string(),
                name,
                input,
                text,
            });
        }
    }
    let out: Vec<Value> = std::mem::take(&mut st.blocks)
        .into_iter()
        .filter(|b| {
            !b.is_null()
                && (b["type"] != "text" || b["text"].as_str().is_some_and(|t| !t.is_empty()))
        })
        .collect();
    let entries = entries(&out);
    let step = Step::answered(out, uses, entries);
    if let Some(e) = &st.error {
        let why = format!(
            "{}: {}",
            e["type"].as_str().unwrap_or("error"),
            e["message"].as_str().unwrap_or_default()
        );
        return step.halted(Halt::Busy, why);
    }
    match st.stop.as_str() {
        "end_turn" | "tool_use" => step,
        "pause_turn" => step.halted(Halt::Again, ""),
        "max_tokens" => step.halted(Halt::Cut, "stopped: max_tokens"),
        stop => {
            let why = st.why["explanation"]
                .as_str()
                .map(|w| format!(" ({w})"))
                .unwrap_or_default();
            step.halted(Halt::Fail, format!("stopped: {stop}{why}"))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_runs_are_one_reply() {
        let out = vec![
            json!({"type": "thinking", "thinking": "hm", "signature": "s"}),
            json!({"type": "text", "text": "Hello "}),
            json!({"type": "text", "text": "world"}),
            json!({"type": "tool_use", "id": "t", "name": "recall", "input": {}}),
            json!({"type": "text", "text": "after"}),
        ];
        assert_eq!(
            entries(&out),
            vec![
                (Kind::Agent, "Hello world".into()),
                (Kind::Agent, "after".into())
            ]
        );
    }
}
