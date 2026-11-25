//! A model's name as people say it, short, from its id alone (`connect::Offering::label` adds
//! what an account told of it).

use super::catalog;
use crate::config::ConnectorKind;

/// A model's name as people say it, short: `claude-opus-5-5` is "Opus 5.5", `gpt-6.1-sol`
/// "GPT-6.1 Sol", `gemini-4-hydrogen` "Gemini 4 Hydrogen", `opus` "Opus", a larger window of it (`opus[1m]`) "Opus 1M". `demo`: the demo
/// model's name, in the interface's language. Allocated: a short name, made where it is drawn.
pub fn model_label(id: &str, demo: &str) -> String {
    // A variant of a model Claude Code names after its window (`sonnet[1m]`): the model's name,
    // then the window.
    if let Some((base, variant)) = id
        .strip_suffix(']')
        .and_then(|rest| rest.rsplit_once('['))
        .filter(|(base, v)| !base.is_empty() && !v.is_empty())
    {
        return format!("{} {}", model_label(base, demo), variant.to_uppercase());
    }
    // The demo's own models say what they do, in the interface's language.
    if let Some(what) = id.strip_prefix("demo-") {
        let what = match (crate::lang::current(), what) {
            (crate::lang::Lang::Fr, "refuse") => "refus",
            (crate::lang::Lang::Fr, "limit") => "limite",
            (crate::lang::Lang::En, "refuse") => "refusal",
            (_, other) => other,
        };
        return format!("{demo} ({what})");
    }
    // A Gemini model held as a path (`models/gemini-4-hydrogen`) is named as its id.
    let id = match alpaa_connectors::google::gemini_model(id) {
        Some(g) => g.model.id,
        None => id,
    };
    // Only the names of the built-in catalogs (and Anthropic's dated snapshots of them) read
    // better spelled out; any other (a server's `qwen3-30b-a3b`, `gpt-oss:20b`) is the name its
    // owner knows, shown as is.
    let catalogued = [
        ConnectorKind::ChatgptAccount,
        ConnectorKind::OpenaiApi,
        ConnectorKind::AnthropicAccount,
        ConnectorKind::AnthropicApi,
        ConnectorKind::Demo,
    ]
    .into_iter()
    .any(|k| catalog(k).iter().any(|m| m.id == id))
        || alpaa_connectors::google::gemini_model(id).is_some();
    if !catalogued && !id.starts_with("claude-") && !id.starts_with("gpt-") && id != "demo" {
        return id.to_string();
    }
    // Owned: each word as it is shown (a handful), joined below.
    let words: Vec<String> = id
        .strip_prefix("claude-")
        .unwrap_or(id)
        .split(['-', ' '])
        .filter(|w| !w.is_empty())
        // A release date ("20251001") names a snapshot, not a version: left out.
        .filter(|w| !(w.len() == 8 && w.starts_with("20") && w.bytes().all(|b| b.is_ascii_digit())))
        .map(|w| match w {
            "gpt" => "GPT".to_string(),
            "opus" => "Opus".to_string(),
            "sonnet" => "Sonnet".to_string(),
            "haiku" => "Haiku".to_string(),
            "demo" => demo.to_string(),
            w if w.chars().all(|c| c.is_ascii_digit()) => w.to_string(),
            w => {
                let mut c = w.chars();
                c.next()
                    .map(|f| f.to_uppercase().collect::<String>() + c.as_str())
                    .unwrap_or_default()
            }
        })
        .collect();
    // "Opus 5 5" becomes "Opus 5.5", and "GPT 6.1" becomes "GPT-6.1", as OpenAI writes it.
    let mut out = String::new();
    for (k, w) in words.iter().enumerate() {
        let prev_digit = k > 0 && words[k - 1].chars().all(|c| c.is_ascii_digit());
        let digit = w.chars().all(|c| c.is_ascii_digit());
        if k > 0 {
            out.push(if prev_digit && digit {
                '.'
            } else if words[k - 1] == "GPT" {
                '-'
            } else {
                ' '
            });
        }
        out.push_str(w);
    }
    out
}
