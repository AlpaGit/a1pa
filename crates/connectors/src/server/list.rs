//! A server's model list (`GET {base}/models`), and what each entry tells of its model.
//!
//! Servers share the list's shape (`{"data": [{"id": …}]}`) but not what they add to it: each
//! fact is read from whichever field carries it, never from the server's name (AGENTS.md §6).
//! What no field tells stays unknown, for the preset or the user to fill.

use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::Protocol;
use crate::ApiConfig;
use crate::classify::{self, mask};

/// How long a model list may take: a server that answers no faster is down for this purpose.
const WAIT: Duration = Duration::from_secs(20);

/// A model as its server lists it, with what the list tells of it (`None`: it does not say).
/// Kept as written by an API key's last read (the engine's `models.json`): what is not said is
/// not written.
// Clone: a server's list is merged into its settings, which keep their own copy.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListedModel {
    pub id: String,
    /// The name the list shows people (`display_name`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// When it was released, in seconds since the epoch (`created`, `created_at`); None when
    /// the list does not say, or says the epoch (its way of saying it does not know).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub created: Option<i64>,
    /// The list says it is on its way out: deprecated or retired (`lifecycle`, else a date of
    /// deprecation or shutdown).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub retiring: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_output: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vision: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tools: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reasoning: Option<bool>,
    /// It reads PDF documents whole (`capabilities.pdf_input`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pdf: Option<bool>,
    /// Its API runs the provider's own web search for it
    /// (`capabilities.server_tools.web_search`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub web_search: Option<bool>,
    /// The efforts it takes, least first, as the list names them; None: it does not say, empty:
    /// it says the model takes none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub efforts: Option<Vec<String>>,
    /// Its cache takes marks: the list prices cache writes, which only marked caches bill.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub explicit_cache: Option<bool>,
}

/// The first of these counts the entry has.
fn first_count(entry: &Value, paths: &[&str]) -> Option<u64> {
    paths
        .iter()
        .find_map(|p| entry.pointer(p).and_then(Value::as_u64))
        .filter(|&n| n > 0)
}

/// Whether a list of words in the entry holds one of `words`; None if it has no such list.
fn listed(entry: &Value, path: &str, words: &[&str]) -> Option<bool> {
    let list = entry.pointer(path)?.as_array()?;
    Some(
        list.iter()
            .filter_map(Value::as_str)
            .any(|w| words.contains(&w)),
    )
}

/// Whether a list of words whose values nobody documented holds one of `words`: a yes only,
/// never a no (the word may be spelled otherwise).
fn says(entry: &Value, path: &str, words: &[&str]) -> Option<bool> {
    listed(entry, path, words).filter(|&yes| yes)
}

/// A positive price, as a number or as a decimal in a string.
fn priced(entry: &Value, path: &str) -> Option<bool> {
    let v = entry.pointer(path)?;
    let price = v.as_f64().or_else(|| v.as_str()?.trim().parse().ok())?;
    Some(price > 0.0)
}

/// The first answer one of these gives.
fn first(answers: impl IntoIterator<Item = Option<bool>>) -> Option<bool> {
    answers.into_iter().flatten().next()
}

/// The levels an object of levels says the model takes (Anthropic's `capabilities.effort`:
/// `{"supported": true, "low": {"supported": true}, …}`), least first: the known ladder's order
/// (its keys give no other), then any level of another name, in the list's order. None: no such
/// object; empty: it says the model takes none.
fn levels(entry: &Value, path: &str) -> Option<Vec<String>> {
    let all = entry.pointer(path)?.as_object()?;
    let on = |v: &Value| v.pointer("/supported").and_then(Value::as_bool) == Some(true);
    if all.get("supported").and_then(Value::as_bool) == Some(false) {
        return Some(Vec::new());
    }
    let ladder = crate::models::EFFORTS;
    // Owned: the levels outlive the body they are read from (a handful of short words).
    let mut out: Vec<String> = ladder
        .iter()
        .filter(|l| all.get(**l).is_some_and(on))
        .map(|l| l.to_string())
        .collect();
    out.extend(
        all.iter()
            .filter(|(k, v)| !ladder.contains(&k.as_str()) && on(v))
            .map(|(k, _)| k.clone()),
    );
    Some(out)
}

/// When the entry says its model was released, in seconds since the epoch: `created` (seconds)
/// or `created_at` (RFC 3339). The epoch itself says the list does not know.
fn released(entry: &Value) -> Option<i64> {
    ["created", "created_at"]
        .iter()
        .find_map(|k| {
            let v = &entry[*k];
            v.as_i64().or_else(|| {
                chrono::DateTime::parse_from_rfc3339(v.as_str()?)
                    .ok()
                    .map(|at| at.timestamp())
            })
        })
        .filter(|&at| at > 0)
}

/// Whether the entry says its model is on its way out: its `lifecycle` stage when it has one
/// (the provider's own signal), else a date of deprecation or of shutdown.
fn retiring(entry: &Value) -> bool {
    match entry["lifecycle"].as_str() {
        Some(stage) => stage != "active",
        None => ["deprecated_at", "shutdown_date"]
            .iter()
            .any(|k| entry[*k].as_str().is_some_and(|d| !d.trim().is_empty())),
    }
}

/// Whether the entry says it is no chat model: one that embeds, draws, hears or ranks (its
/// type, a chat capability turned off, or outputs with no text).
fn not_for_chat(entry: &Value) -> bool {
    const OTHERS: [&str; 9] = [
        "embedding",
        "embeddings",
        "image",
        "moderation",
        "rerank",
        "audio",
        "transcription",
        "tts",
        "stt",
    ];
    let typed = entry["type"].as_str().is_some_and(|t| OTHERS.contains(&t));
    let no_chat = entry.pointer("/capabilities/completion_chat") == Some(&Value::Bool(false));
    let no_text = ["/architecture/output_modalities", "/output_modalities"]
        .iter()
        .find_map(|p| entry.pointer(p).and_then(Value::as_array))
        .is_some_and(|out| !out.iter().any(|m| m.as_str() == Some("text")));
    typed || no_chat || no_text
}

/// What one entry of the list tells; None: it names no model, or no chat model.
pub(crate) fn read(entry: &Value) -> Option<ListedModel> {
    if not_for_chat(entry) {
        return None;
    }
    let id = ["id", "name", "model"]
        .iter()
        .find_map(|k| entry[*k].as_str())
        .filter(|id| !id.trim().is_empty())?;
    let flag = |path: &str| entry.pointer(path).and_then(Value::as_bool);
    // Owned: the list outlives the body it is read from (it goes into the settings, or to an API
    // key's connector).
    Some(ListedModel {
        id: id.to_string(),
        name: entry["display_name"]
            .as_str()
            .map(str::trim)
            .filter(|n| !n.is_empty())
            .map(str::to_string),
        created: released(entry),
        retiring: retiring(entry),
        context: first_count(
            entry,
            &[
                "/context_length",
                "/context_window",
                "/max_context_length",
                "/max_model_len",
                "/top_provider/context_length",
                "/max_input_tokens",
            ],
        ),
        max_output: first_count(
            entry,
            &[
                "/top_provider/max_completion_tokens",
                "/max_completion_tokens",
                "/max_output_tokens",
                "/max_output_length",
                "/max_tokens",
            ],
        ),
        vision: first([
            flag("/capabilities/image_input/supported"),
            listed(entry, "/architecture/input_modalities", &["image"]),
            listed(entry, "/input_modalities", &["image"]),
            flag("/capabilities/vision"),
            says(entry, "/capabilities", &["vision"]),
        ]),
        tools: first([
            listed(entry, "/supported_parameters", &["tools"]),
            flag("/capabilities/function_calling"),
            flag("/supports_tools"),
            says(entry, "/capabilities", &["tools"]),
            says(
                entry,
                "/supported_features",
                &["tools", "tool_calling", "function_calling"],
            ),
        ]),
        reasoning: first([
            // The thinking a Messages request asks for: adaptive (one set by a budget alone
            // would refuse it).
            flag("/capabilities/thinking/types/adaptive/supported"),
            listed(
                entry,
                "/supported_parameters",
                &["reasoning", "reasoning_effort", "include_reasoning"],
            ),
            flag("/capabilities/reasoning"),
            flag("/supports_reasoning"),
            says(entry, "/capabilities", &["thinking", "reasoning"]),
            says(entry, "/supported_features", &["reasoning", "thinking"]),
            entry
                .pointer("/reasoning")
                .filter(|r| r.is_object())
                .map(|_| true),
            entry
                .pointer("/effort")
                .filter(|r| r.is_object())
                .map(|_| true),
            entry
                .pointer("/capabilities/reasoning_effort")
                .filter(|r| r.is_array())
                .map(|_| true),
        ]),
        pdf: flag("/capabilities/pdf_input/supported"),
        web_search: flag("/capabilities/server_tools/web_search/supported"),
        efforts: levels(entry, "/capabilities/effort").or_else(|| {
            [
                "/reasoning/supported_efforts",
                "/effort/supported_levels",
                "/capabilities/reasoning_effort",
            ]
            .iter()
            .find_map(|p| entry.pointer(p).and_then(Value::as_array))
            .map(|list| {
                list.iter()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .collect()
            })
        }),
        explicit_cache: priced(entry, "/pricing/input_cache_write"),
    })
}

/// The entries of a model list: under `data` or `models`, or the list itself.
pub(crate) fn entries(body: &Value) -> &[Value] {
    ["data", "models"]
        .iter()
        .find_map(|k| body[*k].as_array())
        .or_else(|| body.as_array())
        .map(Vec::as_slice)
        .unwrap_or_default()
}

/// The models a list holds, in its order, each once.
pub(crate) fn models(body: &Value) -> Vec<ListedModel> {
    let entries = entries(body);
    let mut out: Vec<ListedModel> = Vec::with_capacity(entries.len());
    for m in entries.iter().filter_map(read) {
        if !out.iter().any(|o| o.id == m.id) {
            out.push(m);
        }
    }
    out
}

/// Asks the server for its models. An error says why, in the server's words, keys masked.
pub async fn list_models(
    api: &ApiConfig,
    protocol: Protocol,
    headers: &[(String, String)],
) -> Result<Vec<ListedModel>, String> {
    Ok(models(&fetch(api, protocol, headers).await?))
}

/// The model list asked of the server at `api`, as JSON. An error says why, in the server's
/// words, keys masked.
pub(crate) async fn fetch(
    api: &ApiConfig,
    protocol: Protocol,
    headers: &[(String, String)],
) -> Result<Value, String> {
    fetch_classed(api, protocol, headers)
        .await
        .map_err(|(_, why)| why)
}

/// The same, an error with the class of the provider's answer (None: no answer, or an answer
/// that is not JSON, the provider's or not: a portal, a proxy's page).
pub(crate) async fn fetch_classed(
    api: &ApiConfig,
    protocol: Protocol,
    headers: &[(String, String)],
) -> Result<Value, (Option<classify::Class>, String)> {
    let (status, text) = ask_models(api, protocol, headers, None)
        .await
        .map_err(|why| (None, why))?;
    if !(200..300).contains(&status) {
        let (class, why) = classify::http(status, None, &text);
        let json = serde_json::from_str::<Value>(&text).is_ok();
        return Err((json.then_some(class), classify::scrub(&why, api.key.trim())));
    }
    // Owned: the error says why past this call.
    serde_json::from_str(&text)
        .map_err(|_| (None, "the server's model list is not JSON".to_string()))
}

/// The model list's request, sent: its status and its body. Err: no answer (the network's
/// words, keys masked). The lightest request a provider takes with a key: nothing generated,
/// nothing billed. `path`: another one under the same address, asked the same way.
pub(super) async fn ask_models(
    api: &ApiConfig,
    protocol: Protocol,
    headers: &[(String, String)],
    path: Option<&str>,
) -> Result<(u16, String), String> {
    let base = api.base_url.as_deref().unwrap_or_default().trim();
    // Anthropic's list comes in pages of 20 unless asked for more.
    let path = path.unwrap_or(match protocol {
        Protocol::Messages => "/models?limit=1000",
        Protocol::Chat | Protocol::Responses => "/models",
    });
    let url = crate::agent::endpoint(base, path)?;
    let http = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(10))
        .timeout(WAIT)
        .build()
        .map_err(|e| e.to_string())?;
    let key = api.key.trim();
    let mut req = http.get(url);
    let replaced = |name: &str| headers.iter().any(|(n, _)| n.eq_ignore_ascii_case(name));
    if !key.is_empty() {
        // Owned: the request takes the header's value.
        let (name, value) = match protocol {
            Protocol::Messages => ("x-api-key", key.to_string()),
            Protocol::Chat | Protocol::Responses => ("authorization", format!("Bearer {key}")),
        };
        if !replaced(name) {
            req = req.header(name, value);
        }
    }
    if protocol == Protocol::Messages && !replaced("anthropic-version") {
        req = req.header("anthropic-version", "2023-06-01");
    }
    for (name, value) in headers {
        req = req.header(name.as_str(), value.as_str());
    }
    let res = req.send().await.map_err(|e| mask(&e.to_string()))?;
    let status = res.status().as_u16();
    let text = res.text().await.map_err(|e| mask(&e.to_string()))?;
    Ok((status, text))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn each_fact_is_read_from_the_field_that_carries_it() {
        let body = json!({"data": [
            {"id": "a", "context_length": 131072, "architecture": {"input_modalities": ["text", "image"]},
             "supported_parameters": ["tools", "reasoning"], "top_provider": {"max_completion_tokens": 16384}},
            {"id": "b", "context_window": 8192},
            {"id": "c", "max_context_length": 32768, "capabilities": {"function_calling": true, "vision": false}},
            {"name": "d", "capabilities": ["completion", "tools", "thinking"]},
            {"id": "e", "supported_features": ["streaming"], "effort": {"supported_levels": ["low", "high", "max"]},
             "pricing": {"input_cache_write": "0.00000375"}},
            {"id": "a"},
            {"object": "model"},
            {"id": "embed", "type": "embedding"},
            {"id": "ocr", "capabilities": {"completion_chat": false}},
            {"id": "draw", "architecture": {"output_modalities": ["image"]}},
        ]});
        let got = models(&body);
        assert_eq!(
            got.iter().map(|m| m.id.as_str()).collect::<Vec<_>>(),
            ["a", "b", "c", "d", "e"]
        );
        assert_eq!(
            got[0],
            ListedModel {
                id: "a".into(),
                context: Some(131072),
                max_output: Some(16384),
                vision: Some(true),
                tools: Some(true),
                reasoning: Some(true),
                ..ListedModel::default()
            }
        );
        assert_eq!(
            got[1],
            ListedModel {
                id: "b".into(),
                context: Some(8192),
                ..ListedModel::default()
            },
            "what no field tells stays unknown"
        );
        assert_eq!(
            (got[2].context, got[2].tools, got[2].vision),
            (Some(32768), Some(true), Some(false))
        );
        assert_eq!(
            (got[3].tools, got[3].reasoning, got[3].vision),
            (Some(true), Some(true), None)
        );
        assert_eq!(
            (got[4].tools, got[4].reasoning, got[4].explicit_cache),
            (None, Some(true), Some(true)),
            "a list whose words nobody documented says yes, never no"
        );
        assert_eq!(
            got[4].efforts,
            Some(vec!["low".into(), "high".into(), "max".into()])
        );
    }
}
