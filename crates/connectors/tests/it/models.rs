//! An API key's model list, read on a fake provider that answers what each provider's own
//! documentation shows (`fixtures/anthropic-models.json`: the 200 response of Anthropic's "List
//! Models" reference; `fixtures/openai-models.json`: the three-model response of OpenAI's
//! "List models" reference; both copied as they are, read 2026-11-10). What the list says of a
//! model the catalog does not know is what the key's connector then asks it for.

use std::time::Duration;

use alpaa_connectors::{AnthropicApi, ApiConfig, Flights, OpenAiApi};
use alpaa_core::Provider;
use serde_json::{Value, json};

use crate::common::{Reply, Server, ask, run};

const ANTHROPIC_DOC: &str = include_str!("fixtures/anthropic-models.json");
const OPENAI_DOC: &str = include_str!("fixtures/openai-models.json");

fn doc(text: &str) -> Value {
    serde_json::from_str(text).unwrap()
}

/// A text reply on the Messages API.
fn said(text: &str) -> Reply {
    Reply::sse(&[
        json!({"type": "message_start", "message": {"id": "m", "type": "message", "role": "assistant", "content": [], "stop_reason": null,
            "usage": {"input_tokens": 5, "output_tokens": 1}}}),
        json!({"type": "content_block_start", "index": 0, "content_block": {"type": "text", "text": ""}}),
        json!({"type": "content_block_delta", "index": 0, "delta": {"type": "text_delta", "text": text}}),
        json!({"type": "content_block_stop", "index": 0}),
        json!({"type": "message_delta", "delta": {"stop_reason": "end_turn"}, "usage": {"output_tokens": 2}}),
        json!({"type": "message_stop"}),
    ])
}

/// A text reply on the Responses API.
fn answered(text: &str) -> Reply {
    Reply::sse(&[
        json!({"type": "response.created", "response": {"id": "resp_1", "status": "in_progress"}}),
        json!({"type": "response.output_text.delta", "output_index": 0, "delta": text}),
        json!({"type": "response.completed", "response": {"id": "resp_1", "status": "completed", "service_tier": "default",
            "output": [{"type": "message", "id": "msg_1", "role": "assistant", "status": "completed",
                "content": [{"type": "output_text", "text": text, "annotations": []}]}],
            "usage": {"input_tokens": 5, "output_tokens": 2}}}),
    ])
}

/// Every fact of Anthropic's entry read where it is (its placeholders of zero tokens told as
/// nothing, its `lifecycle` over a date of deprecation); a model the catalog does not know then
/// goes by what the list said of it, one the list does not hold by the servers' safe values; a
/// failed read keeps what was said.
#[tokio::test]
async fn anthropics_list_tells_what_a_new_model_can_do() {
    let list = doc(ANTHROPIC_DOC);
    // The documented entry, as a newer model that takes neither images nor adaptive thinking, and
    // as one on its way out.
    let mut new = list["data"][0].clone();
    new["id"] = json!("claude-opus-6");
    new["display_name"] = json!("Claude Opus 6");
    new["max_input_tokens"] = json!(400_000);
    new["max_tokens"] = json!(64_000);
    new["capabilities"]["image_input"]["supported"] = json!(false);
    new["capabilities"]["pdf_input"]["supported"] = json!(false);
    new["capabilities"]["thinking"]["types"]["adaptive"]["supported"] = json!(false);
    new["capabilities"]["effort"]["xhigh"]["supported"] = json!(false);
    new["capabilities"]["effort"]["max"]["supported"] = json!(false);
    let mut old = list["data"][0].clone();
    old["id"] = json!("claude-sonnet-4-5-20250929");
    old["lifecycle"] = json!("deprecated");
    let mut more = list.clone();
    more["data"] = json!([new, list["data"][0], old]);
    let server = Server::start(vec![
        Reply::error(200, doc(ANTHROPIC_DOC)),
        Reply::error(200, more),
        Reply::error(500, json!({"error": {"message": "Overloaded"}})),
        Reply::error(200, json!({"object": "list"})),
        // A key restricted from listing its models, as OpenAI words it.
        Reply::error(
            403,
            json!({"error": {"message": "You have insufficient permissions for this operation. Missing scopes: api.model.read."}}),
        ),
        said("one"),
        said("two"),
        said("three"),
    ])
    .await;
    let api = ApiConfig::new("sk-ant-doc").with_base_url(&server.url);

    let read = AnthropicApi::read_models(&api).await.unwrap();
    let req = &server.requests()[0];
    assert_eq!(req.path, "/v1/models?limit=1000");
    assert_eq!(req.headers["x-api-key"], "sk-ant-doc");
    let m = &read[0];
    assert_eq!(read.len(), 1);
    assert_eq!(m.id, "claude-opus-5-5");
    assert_eq!(m.name.as_deref(), Some("Claude Opus 5.5"));
    assert_eq!(m.created, Some(1_789_948_800), "2026-09-21");
    assert!(!m.retiring, "active, whatever date it carries");
    assert_eq!(
        (m.context, m.max_output),
        (None, None),
        "zero tells nothing"
    );
    assert_eq!(
        (m.vision, m.reasoning, m.pdf),
        (Some(true), Some(true), Some(true))
    );
    let ladder = ["low", "medium", "high", "xhigh", "max"].map(String::from);
    assert_eq!(m.efforts.as_deref(), Some(&ladder[..]));

    let read = AnthropicApi::read_models(&api).await.unwrap();
    let ids: Vec<&str> = read.iter().map(|m| m.id.as_str()).collect();
    assert_eq!(
        ids,
        [
            "claude-opus-6",
            "claude-opus-5-5",
            "claude-sonnet-4-5-20250929"
        ]
    );
    assert!(read[2].retiring);
    assert_eq!(read[0].efforts.as_deref(), Some(&ladder[..3]));

    let err = AnthropicApi::read_models(&api).await.unwrap_err();
    assert!(err.why.contains("Overloaded"), "{err}");
    assert!(!err.refused, "an outage passes");
    let err = AnthropicApi::read_models(&api).await.unwrap_err();
    assert!(
        err.why.contains("no model list") && err.refused,
        "an answer without a list: {err}"
    );
    let err = AnthropicApi::read_models(&api).await.unwrap_err();
    assert!(err.why.contains("Missing scopes") && err.refused, "{err}");

    // A connector built on the same key, what was said of it kept through the failed read.
    let key = AnthropicApi::with_flights(api, Flights::new(Duration::from_secs(8)));
    let new = key.caps("claude-opus-6");
    assert_eq!(new.context, 400_000);
    assert!(!new.vision && !new.reasoning && new.pdf_bytes == 0);
    let unlisted = key.caps("claude-unlisted");
    assert_eq!(unlisted.context, alpaa_connectors::UNKNOWN_CONTEXT);
    assert!(!unlisted.vision && !unlisted.reasoning && unlisted.tools);
    let known = key.caps("claude-opus-5-5");
    assert_eq!(
        known.context, 1_000_000,
        "the catalog's, the list said nothing"
    );
    assert!(known.vision && known.reasoning);

    for model in ["claude-opus-6", "claude-unlisted", "claude-opus-5-5"] {
        let (end, _) = run(&key, ask(model, None), vec![]).await;
        assert!(end.ok, "{model}: {end:?}");
    }
    let sent = server.requests();
    let body = |i: usize| &sent[i].body;
    assert_eq!(body(5)["max_tokens"], 64_000, "its own most output");
    assert!(body(5).get("thinking").is_none(), "no adaptive thinking");
    assert_eq!(
        body(5)["output_config"]["effort"],
        "high",
        "it told efforts"
    );
    assert_eq!(body(6)["max_tokens"], 8_192, "the servers' guess");
    assert!(body(6).get("thinking").is_none());
    assert!(body(6).get("output_config").is_none(), "no effort untold");
    assert_eq!(body(7)["max_tokens"], 128_000);
    assert_eq!(body(7)["thinking"]["type"], "adaptive");
    assert_eq!(body(7)["output_config"]["effort"], "high");
}

/// OpenAI's entries say an id, a date, an owner and a shutdown once one is announced: the
/// models named for other work are left out, a model the catalog does not know asks for no
/// reasoning and no output cap of ours, a known one as before.
#[tokio::test]
async fn openais_list_names_its_models_and_their_end() {
    let mut list = doc(OPENAI_DOC);
    let entry = |id: &str| json!({"id": id, "object": "model", "created": 1686935002, "owned_by": "openai", "shutdown_date": null});
    let data = list["data"].as_array_mut().unwrap();
    for id in [
        "text-embedding-3-small",
        "gpt-image-1",
        "whisper-1",
        "o3-deep-research",
    ] {
        data.push(entry(id));
    }
    let server = Server::start(vec![
        Reply::error(200, list),
        answered("one"),
        answered("two"),
    ])
    .await;
    let api = ApiConfig::new("sk-proj-doc").with_base_url(&server.url);
    let read = OpenAiApi::read_models(&api).await.unwrap();
    let req = &server.requests()[0];
    assert_eq!(req.path, "/v1/models");
    assert_eq!(req.headers["authorization"], "Bearer sk-proj-doc");
    let ids: Vec<&str> = read.iter().map(|m| m.id.as_str()).collect();
    assert_eq!(ids, ["model-id-0", "model-id-1", "model-id-2"]);
    assert_eq!(read[0].created, Some(1686935002));
    assert!(
        !read[0].retiring && read[2].retiring,
        "a shutdown announced"
    );

    let key = OpenAiApi::with_flights(api, Flights::new(Duration::from_secs(8)));
    let caps = key.caps("model-id-0");
    assert_eq!(caps.context, alpaa_connectors::UNKNOWN_CONTEXT);
    assert!(!caps.vision && !caps.reasoning && caps.tools);
    for model in ["model-id-0", "gpt-6.1-sol"] {
        let (end, _) = run(&key, ask(model, None), vec![]).await;
        assert!(end.ok, "{model}: {end:?}");
    }
    let sent = server.requests();
    assert!(sent[1].body.get("reasoning").is_none());
    assert!(sent[1].body.get("max_output_tokens").is_none());
    assert_eq!(sent[2].body["reasoning"]["effort"], "high");
    assert_eq!(sent[2].body["max_output_tokens"], 128_000);
}
