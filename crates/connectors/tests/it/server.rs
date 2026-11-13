//! A server of the user's own against canned streams on a local server: Chat Completions as
//! servers of every kind write it, and the Responses and Messages wires tuned to such a server.

use crate::common;
use std::time::Duration;

use alpaa_connectors::{
    ApiConfig, CacheStyle, Flights, Protocol, ServerApi, ServerConfig, ServerModel, list_models,
};
use alpaa_core::{Kind, Stop, Usage};
use common::{FakeTools, Reply, Server, ask, entries, run, texts, thoughts, usages};
use serde_json::{Value, json};

fn model(id: &str) -> ServerModel {
    ServerModel {
        id: id.into(),
        tools: true,
        ..ServerModel::default()
    }
}

fn connector(
    server: &Server,
    key: &str,
    protocol: Protocol,
    models: Vec<ServerModel>,
) -> ServerApi {
    ServerApi::with_flights(
        ServerConfig {
            api: ApiConfig::new(key).with_base_url(&server.url),
            protocol,
            headers: vec![("X-Title".into(), "a1pa".into())],
            idle: None,
            models,
            usage_option: true,
            jobs: 64,
        },
        Flights::new(Duration::from_secs(8)),
    )
}

/// A Chat Completions stream: each chunk as one event, then `[DONE]`.
fn stream(chunks: &[Value]) -> Reply {
    let mut body: String = chunks.iter().map(|c| format!("data: {c}\n\n")).collect();
    body.push_str("data: [DONE]\n\n");
    Reply {
        body,
        ..Reply::sse(&[])
    }
}

fn delta(d: Value) -> Value {
    json!({"id": "c1", "object": "chat.completion.chunk", "choices": [{"index": 0, "delta": d, "finish_reason": null}]})
}

fn finish(reason: &str) -> Value {
    json!({"id": "c1", "choices": [{"index": 0, "delta": {}, "finish_reason": reason}]})
}

fn usage(prompt: u64, cached: u64, out: u64) -> Value {
    json!({"id": "c1", "choices": [], "usage": {"prompt_tokens": prompt, "completion_tokens": out, "prompt_tokens_details": {"cached_tokens": cached}}})
}

#[tokio::test]
async fn a_chat_server_streams_thoughts_a_reply_and_its_usage() {
    let server = Server::start(vec![stream(&[
        delta(json!({"role": "assistant", "reasoning_content": "Think."})),
        delta(json!({"content": "Hello"})),
        delta(json!({"content": " world."})),
        finish("stop"),
        usage(1000, 900, 5),
    ])])
    .await;
    let mut m = model("m");
    m.max_output = Some(4096);
    m.efforts = vec!["low".into(), "high".into()];
    let c = connector(&server, "sk-or-test", Protocol::Chat, vec![m]);
    let tools = FakeTools::new(None);
    let (end, events) = run(&c, ask("m", Some(tools)), Vec::new()).await;
    assert!(end.ok, "{}", end.text);
    assert_eq!(texts(&events), "Hello world.");
    assert_eq!(thoughts(&events), "Think.");
    assert_eq!(entries(&events), vec![(Kind::Agent, "Hello world.".into())]);
    assert_eq!(
        usages(&events),
        vec![Usage {
            input: 100,
            cache_read: 900,
            cache_write: 0,
            output: 5,
            web_searches: 0,
            cache_write_long: 0,
        }]
    );
    let got = &server.requests()[0];
    assert_eq!(got.path, "/v1/chat/completions");
    assert_eq!(got.headers["authorization"], "Bearer sk-or-test");
    assert_eq!(got.headers["x-title"], "a1pa");
    let body = &got.body;
    assert_eq!(
        body["messages"][0],
        json!({"role": "system", "content": "You are a1pa."})
    );
    assert_eq!(
        body["messages"][1],
        json!({"role": "user", "content": "<chat>view</chat>Turn state.Turn: the user's new message:\n\nHi"}),
        "the blocks end to end, one text"
    );
    assert_eq!(body["stream_options"], json!({"include_usage": true}));
    assert_eq!(body["max_tokens"], 4096);
    assert_eq!(body["reasoning_effort"], "high");
    assert_eq!(body["tools"][0]["function"]["name"], "zoom");
}

#[tokio::test]
async fn tool_calls_are_built_from_their_pieces_and_go_back_with_their_results() {
    let server = Server::start(vec![
        stream(&[
            delta(json!({"tool_calls": [{"index": 0, "id": "call_a", "type": "function", "function": {"name": "zoom", "arguments": ""}}]})),
            delta(json!({"tool_calls": [{"index": 0, "function": {"arguments": "{\"id\": 0,"}}]})),
            delta(json!({"tool_calls": [{"index": 0, "function": {"arguments": " \"n\": 1}"}}]})),
            finish("tool_calls"),
        ]),
        stream(&[delta(json!({"content": "Done."})), finish("stop")]),
    ])
    .await;
    let c = connector(&server, "k", Protocol::Chat, vec![model("m")]);
    let tools = FakeTools::new(None);
    let (end, events) = run(&c, ask("m", Some(tools.clone())), Vec::new()).await;
    assert!(end.ok, "{}", end.text);
    assert_eq!(
        tools.calls.lock().unwrap().clone(),
        vec![("zoom".to_string(), json!({"id": 0, "n": 1}))]
    );
    assert_eq!(
        entries(&events),
        vec![
            (Kind::Tool, "zoom {\"id\": 0, \"n\": 1}".into()),
            (Kind::Echo, "0+1|hello".into()),
            (Kind::Agent, "Done.".into()),
        ]
    );
    let second = &server.requests()[1].body["messages"];
    assert_eq!(
        second[2],
        json!({"role": "assistant", "content": null, "tool_calls": [{"id": "call_a", "type": "function", "function": {"name": "zoom", "arguments": "{\"id\": 0, \"n\": 1}"}}]})
    );
    assert_eq!(
        second[3],
        json!({"role": "tool", "tool_call_id": "call_a", "content": "0+1|hello"})
    );
}

#[tokio::test]
async fn thoughts_go_back_in_their_field_between_tool_calls_and_are_never_logged() {
    let server = Server::start(vec![
        stream(&[
            delta(json!({"reasoning_content": "Look it up."})),
            delta(json!({"reasoning_details": [{"type": "reasoning.text", "index": 0, "text": "Look "}]})),
            delta(json!({"reasoning_details": [{"type": "reasoning.text", "index": 0, "text": "it up.", "signature": "sig"}]})),
            delta(json!({"tool_calls": [{"index": 0, "id": "t1", "function": {"name": "zoom", "arguments": "{\"id\":0,\"n\":1}"}, "extra_content": {"google": {"thought_signature": "s1"}}}]})),
            finish("tool_calls"),
        ]),
        // Thinking chunks in the content, as some servers stream them.
        stream(&[
            delta(json!({"content": [{"type": "thinking", "thinking": [{"type": "text", "text": "Got it."}]}]})),
            delta(json!({"content": "Found."})),
            finish("stop"),
        ]),
    ])
    .await;
    let c = connector(&server, "k", Protocol::Chat, vec![model("m")]);
    let (end, events) = run(&c, ask("m", Some(FakeTools::new(None))), Vec::new()).await;
    assert!(end.ok, "{}", end.text);
    assert_eq!(thoughts(&events), "Look it up.Got it.");
    assert!(
        entries(&events)
            .iter()
            .all(|(_, t)| !t.contains("Look it up"))
    );
    let back = &server.requests()[1].body["messages"][2];
    assert_eq!(back["reasoning_content"], "Look it up.");
    assert_eq!(
        back["tool_calls"][0]["extra_content"],
        json!({"google": {"thought_signature": "s1"}}),
        "what the server hung on a call goes back with it"
    );
    assert!(back.get("reasoning").is_none(), "only the field it came in");
    assert_eq!(
        back["reasoning_details"],
        json!([{"type": "reasoning.text", "index": 0, "text": "Look it up.", "signature": "sig"}])
    );
    assert_eq!(
        entries(&events).last(),
        Some(&(Kind::Agent, "Found.".into()))
    );
}

#[tokio::test]
async fn a_think_block_and_a_server_with_no_key_and_no_stream_end() {
    // A server on the machine: no key, no usage, and it closes after its finish reason.
    let body: String = [
        delta(json!({"content": "<think>Hmm"})),
        delta(json!({"content": ".</think>\n\nYes."})),
        finish("stop"),
    ]
    .iter()
    .map(|c| format!("data: {c}\n\n"))
    .collect();
    let server = Server::start(vec![Reply {
        body,
        ..Reply::sse(&[])
    }])
    .await;
    let c = connector(&server, "", Protocol::Chat, Vec::new());
    let (end, events) = run(&c, ask("llama", None), Vec::new()).await;
    assert!(end.ok, "{}", end.text);
    assert_eq!(thoughts(&events), "Hmm.");
    assert_eq!(entries(&events), vec![(Kind::Agent, "Yes.".into())]);
    let got = &server.requests()[0];
    assert!(!got.headers.contains_key("authorization"));
    assert!(
        got.body.get("max_tokens").is_none(),
        "unknown: the server's own"
    );
}

#[tokio::test]
async fn a_servers_failures_are_sorted_like_any_connectors() {
    let server = Server::start(vec![
        Reply::error(401, json!({"error": {"message": "Invalid API key"}})),
        Reply::error(402, json!({"error": {"message": "Insufficient credits"}})),
        stream(&[
            delta(json!({"content": "Par"})),
            json!({"error": {"code": 402, "message": "Insufficient balance"}}),
        ]),
    ])
    .await;
    let c = connector(&server, "k", Protocol::Chat, vec![model("m")]);
    let (end, _) = run(&c, ask("m", None), Vec::new()).await;
    assert_eq!(end.stop, Some(Stop::Auth), "{}", end.text);
    let (end, _) = run(&c, ask("m", None), Vec::new()).await;
    assert_eq!(end.stop, Some(Stop::Credit), "{}", end.text);
    let (end, events) = run(&c, ask("m", None), Vec::new()).await;
    assert_eq!(end.stop, Some(Stop::Credit), "{}", end.text);
    assert_eq!(
        entries(&events),
        vec![(Kind::Agent, "Par\n[cut off: Insufficient balance]".into())],
        "what it showed is kept, marked where it was cut"
    );
}

#[tokio::test]
async fn a_reply_cut_by_the_length_limit_goes_on_as_one_reply() {
    let server = Server::start(vec![
        stream(&[
            delta(json!({"content": "The quick brown "})),
            finish("length"),
        ]),
        stream(&[delta(json!({"content": "fox."})), finish("stop")]),
    ])
    .await;
    let c = connector(&server, "k", Protocol::Chat, vec![model("m")]);
    let (end, events) = run(&c, ask("m", Some(FakeTools::new(None))), Vec::new()).await;
    assert!(end.ok, "{}", end.text);
    assert_eq!(
        entries(&events),
        vec![(Kind::Agent, "The quick brown fox.".into())]
    );
    let second = &server.requests()[1].body["messages"];
    assert_eq!(
        second[2],
        json!({"role": "assistant", "content": "The quick brown "})
    );
    assert_eq!(second[3]["role"], "user");
}

#[tokio::test]
async fn an_explicit_cache_marks_the_system_prompt_and_the_marked_blocks() {
    let server = Server::start(vec![stream(&[
        delta(json!({"content": "ok"})),
        finish("stop"),
    ])])
    .await;
    let mut m = model("m");
    m.cache = CacheStyle::Explicit;
    let c = connector(&server, "k", Protocol::Chat, vec![m]);
    let (end, _) = run(&c, ask("m", None), Vec::new()).await;
    assert!(end.ok, "{}", end.text);
    let msgs = &server.requests()[0].body["messages"];
    let mark = json!({"type": "ephemeral"});
    assert_eq!(msgs[0]["content"][0]["cache_control"], mark);
    let parts = msgs[1]["content"].as_array().unwrap();
    let marked: Vec<bool> = parts
        .iter()
        .map(|p| p.get("cache_control").is_some())
        .collect();
    assert_eq!(marked, [true, false, true]);
}

#[tokio::test]
async fn messages_and_responses_servers_get_only_what_the_model_takes() {
    let messages = Server::start(vec![Reply::sse(&[
        json!({"type": "message_start", "message": {"id": "m1", "usage": {"input_tokens": 10, "output_tokens": 0}}}),
        json!({"type": "content_block_start", "index": 0, "content_block": {"type": "text", "text": ""}}),
        json!({"type": "content_block_delta", "index": 0, "delta": {"type": "text_delta", "text": "Hi."}}),
        json!({"type": "content_block_stop", "index": 0}),
        json!({"type": "message_delta", "delta": {"stop_reason": "end_turn"}, "usage": {"output_tokens": 2}}),
        json!({"type": "message_stop"}),
    ])])
    .await;
    let c = connector(&messages, "", Protocol::Messages, vec![model("glm")]);
    let (end, events) = run(&c, ask("glm", Some(FakeTools::new(None))), Vec::new()).await;
    assert!(end.ok, "{}", end.text);
    assert_eq!(entries(&events), vec![(Kind::Agent, "Hi.".into())]);
    let got = &messages.requests()[0];
    assert_eq!(got.path, "/v1/messages");
    assert!(!got.headers.contains_key("x-api-key"), "no key, none sent");
    assert_eq!(got.headers["x-title"], "a1pa");
    assert_eq!(got.body["max_tokens"], 8192);
    for gone in ["thinking", "output_config", "cache_control"] {
        assert!(got.body.get(gone).is_none(), "{gone}");
    }
    assert!(!got.body.to_string().contains("cache_control"));
    assert!(got.body["tools"][0].get("eager_input_streaming").is_none());

    let responses = Server::start(vec![Reply::sse(&[
        json!({"type": "response.output_item.added", "output_index": 0, "item": {"type": "message", "id": "msg_1", "role": "assistant", "content": []}}),
        json!({"type": "response.output_text.delta", "delta": "Hi."}),
        json!({"type": "response.completed", "response": {"status": "completed", "output": [{"type": "message", "role": "assistant", "content": [{"type": "output_text", "text": "Hi."}]}], "usage": {"input_tokens": 10, "output_tokens": 2}}}),
    ])])
    .await;
    let c = connector(&responses, "k", Protocol::Responses, vec![model("m")]);
    let (end, _) = run(&c, ask("m", None), Vec::new()).await;
    assert!(end.ok, "{}", end.text);
    let body = &responses.requests()[0].body;
    for gone in [
        "service_tier",
        "reasoning",
        "prompt_cache_options",
        "max_output_tokens",
    ] {
        assert!(body.get(gone).is_none(), "{gone}");
    }
    assert!(!body.to_string().contains("prompt_cache_breakpoint"));
}

#[tokio::test]
async fn a_model_list_is_read_with_the_servers_key_and_headers() {
    let server = Server::start(vec![
        Reply::error(
            200,
            json!({"object": "list", "data": [{"id": "a", "context_length": 65536}, {"id": "b"}]}),
        ),
        Reply::error(401, json!({"error": {"message": "Invalid API key"}})),
    ])
    .await;
    let api = ApiConfig::new("sk-list").with_base_url(&server.url);
    let headers = vec![("X-Title".to_string(), "a1pa".to_string())];
    let got = list_models(&api, Protocol::Chat, &headers).await.unwrap();
    assert_eq!(
        got.iter()
            .map(|m| (m.id.as_str(), m.context))
            .collect::<Vec<_>>(),
        [("a", Some(65536)), ("b", None)]
    );
    let req = &server.requests()[0];
    assert_eq!(req.path, "/v1/models");
    assert_eq!(req.headers["authorization"], "Bearer sk-list");
    assert_eq!(req.headers["x-title"], "a1pa");
    let why = list_models(&api, Protocol::Chat, &headers)
        .await
        .unwrap_err();
    assert!(
        why.contains("401") && why.contains("Invalid API key"),
        "{why}"
    );
}

#[tokio::test]
async fn a_users_header_replaces_the_protocols_own_and_done_ends_a_reply_with_no_finish() {
    // A stream that ends on `[DONE]` alone, with no finish reason (some servers never send one).
    let server = Server::start(vec![stream(&[delta(json!({"content": "ok"}))])]).await;
    let c = ServerApi::with_flights(
        ServerConfig {
            api: ApiConfig::new("sk-config").with_base_url(&server.url),
            protocol: Protocol::Chat,
            headers: vec![("Authorization".into(), "Bearer from-the-user".into())],
            idle: None,
            models: vec![model("m")],
            usage_option: false,
            jobs: 1,
        },
        Flights::new(Duration::from_secs(8)),
    );
    let (end, events) = run(&c, ask("m", None), Vec::new()).await;
    assert!(end.ok, "{}", end.text);
    assert_eq!(entries(&events), vec![(Kind::Agent, "ok".into())]);
    let got = &server.requests()[0];
    assert_eq!(got.headers["authorization"], "Bearer from-the-user");
    assert!(
        got.body.get("stream_options").is_none(),
        "not for this server"
    );
}

#[tokio::test]
async fn a_reply_a_servers_filter_stopped_ends_as_a_failure_with_what_it_showed() {
    let server = Server::start(vec![stream(&[
        delta(json!({"content": "Par"})),
        finish("content_filter"),
    ])])
    .await;
    let c = connector(&server, "k", Protocol::Chat, vec![model("m")]);
    let (end, events) = run(&c, ask("m", None), Vec::new()).await;
    assert_eq!(end.stop, Some(Stop::Fail), "{}", end.text);
    assert!(texts(&events).starts_with("Par"), "{}", texts(&events));
}

#[tokio::test]
async fn a_messages_server_runs_tools_tells_its_usage_and_sorts_its_failures() {
    let server = Server::start(vec![
        Reply::sse(&[
            json!({"type": "message_start", "message": {"id": "m1", "usage": {"input_tokens": 10, "output_tokens": 0}}}),
            json!({"type": "content_block_start", "index": 0, "content_block": {"type": "tool_use", "id": "tu_1", "name": "zoom", "input": {}}}),
            json!({"type": "content_block_delta", "index": 0, "delta": {"type": "input_json_delta", "partial_json": "{\"id\": 0, \"n\": 1}"}}),
            json!({"type": "content_block_stop", "index": 0}),
            json!({"type": "message_delta", "delta": {"stop_reason": "tool_use"}, "usage": {"output_tokens": 7}}),
            json!({"type": "message_stop"}),
        ]),
        Reply::sse(&[
            json!({"type": "message_start", "message": {"id": "m2", "usage": {"input_tokens": 20, "output_tokens": 0}}}),
            json!({"type": "content_block_start", "index": 0, "content_block": {"type": "text", "text": ""}}),
            json!({"type": "content_block_delta", "index": 0, "delta": {"type": "text_delta", "text": "Done."}}),
            json!({"type": "content_block_stop", "index": 0}),
            json!({"type": "message_delta", "delta": {"stop_reason": "end_turn"}, "usage": {"output_tokens": 2}}),
            json!({"type": "message_stop"}),
        ]),
        Reply::error(
            401,
            json!({"type": "error", "error": {"type": "authentication_error", "message": "invalid x-api-key"}}),
        ),
    ])
    .await;
    let c = connector(&server, "k", Protocol::Messages, vec![model("glm")]);
    let tools = FakeTools::new(None);
    let (end, events) = run(&c, ask("glm", Some(tools.clone())), Vec::new()).await;
    assert!(end.ok, "{}", end.text);
    assert_eq!(
        tools.calls.lock().unwrap().clone(),
        vec![("zoom".to_string(), json!({"id": 0, "n": 1}))]
    );
    assert_eq!(texts(&events), "Done.");
    let told: u64 = usages(&events).iter().map(|u| u.output).sum();
    assert_eq!(told, 9, "{:?}", usages(&events));
    assert_eq!(server.requests()[0].headers["x-api-key"], "k");
    let (end, _) = run(&c, ask("glm", None), Vec::new()).await;
    assert_eq!(end.stop, Some(Stop::Auth), "{}", end.text);
}

#[tokio::test]
async fn a_responses_server_says_its_credit_is_spent() {
    let server = Server::start(vec![Reply::error(
        402,
        json!({"error": {"message": "Insufficient credits"}}),
    )])
    .await;
    let c = connector(&server, "k", Protocol::Responses, vec![model("m")]);
    let (end, _) = run(&c, ask("m", None), Vec::new()).await;
    assert_eq!(end.stop, Some(Stop::Credit), "{}", end.text);
    assert_eq!(server.requests()[0].path, "/v1/responses");
}

/// A speed a model was declared with by hand goes in the protocol's own field, by its server's
/// word; one it was not declared with is left out, never refused (Responses: not sent to the
/// provider's own wire, which would refuse a word it does not know).
#[tokio::test]
async fn a_declared_speed_goes_in_the_protocols_field() {
    let chat_reply = || stream(&[delta(json!({"content": "Hi."})), finish("stop")]);
    let chat = Server::start(vec![chat_reply(), chat_reply()]).await;
    let fast = ServerModel {
        speeds: vec!["priority".into()],
        ..model("m")
    };
    let c = connector(&chat, "k", Protocol::Chat, vec![fast.clone()]);
    let mut a = ask("m", None);
    a.pick.speed = Some("priority".into());
    let (end, _) = run(&c, a.clone(), Vec::new()).await;
    assert!(end.ok, "{}", end.text);
    assert_eq!(chat.requests()[0].body["service_tier"], "priority");
    a.pick.speed = Some("turbo".into());
    let (end, _) = run(&c, a.clone(), Vec::new()).await;
    assert!(end.ok, "{}", end.text);
    assert!(chat.requests()[1].body.get("service_tier").is_none());

    let responses = Server::start(vec![Reply::sse(&[
        json!({"type": "response.output_item.added", "output_index": 0, "item": {"type": "message", "id": "msg_1", "role": "assistant", "content": []}}),
        json!({"type": "response.output_text.delta", "delta": "Hi."}),
        json!({"type": "response.completed", "response": {"status": "completed", "output": [{"type": "message", "role": "assistant", "content": [{"type": "output_text", "text": "Hi."}]}], "usage": {"input_tokens": 10, "output_tokens": 2}}}),
    ])])
    .await;
    let c = connector(&responses, "k", Protocol::Responses, vec![fast]);
    a.pick.speed = Some("priority".into());
    let (end, _) = run(&c, a, Vec::new()).await;
    assert!(end.ok, "{}", end.text);
    assert_eq!(responses.requests()[0].body["service_tier"], "priority");
}
