//! The OpenAI API connector against canned Responses API streams on a local server.

use crate::common;
use std::time::Duration;

use alpaa_connectors::{ApiConfig, Flights, OpenAiApi};
use alpaa_core::{Event, Kind, Provider, Stop, Usage};
use common::{FakeTools, Reply, Server, ask, entries, retries, run, texts, thoughts, usages};
use serde_json::{Value, json};
use tokio::sync::mpsc::unbounded_channel;
use tokio_util::sync::CancellationToken;

fn connector(server: &Server) -> OpenAiApi {
    OpenAiApi::with_flights(
        ApiConfig::new("sk-test-openai-key-0123456789").with_base_url(&server.url),
        Flights::new(Duration::from_secs(8)),
    )
}

fn usage(input: u64, cached: u64, written: u64, output: u64) -> Value {
    json!({"input_tokens": input, "input_tokens_details": {"cached_tokens": cached, "cache_write_tokens": written}, "output_tokens": output, "output_tokens_details": {"reasoning_tokens": 10}})
}

fn completed(status: &str, output: Value, usage: Value) -> Value {
    json!({"type": "response.completed", "response": {"id": "resp_1", "status": status, "service_tier": "default", "output": output, "usage": usage}})
}

fn message(text: &str) -> Value {
    json!({"type": "message", "id": "msg_1", "role": "assistant", "status": "completed", "content": [{"type": "output_text", "text": text, "annotations": []}]})
}

fn reply(text: &str) -> Reply {
    Reply::sse(&[
        json!({"type": "response.created", "response": {"id": "resp_1", "status": "in_progress"}}),
        json!({"type": "response.output_item.added", "output_index": 0, "item": {"type": "message", "id": "msg_1", "role": "assistant", "content": []}}),
        json!({"type": "response.output_text.delta", "output_index": 0, "delta": text}),
        completed("completed", json!([message(text)]), usage(100, 0, 0, 5)),
    ])
}

#[tokio::test]
async fn reasoning_text_and_usage() {
    let reasoning = json!({"type": "reasoning", "id": "rs_1", "summary": [{"type": "summary_text", "text": "First. Second."}], "encrypted_content": "gAAA"});
    let server = Server::start(vec![
        Reply::sse(&[
            json!({"type": "response.output_item.added", "output_index": 0, "item": {"type": "reasoning", "id": "rs_1", "summary": []}}),
            json!({"type": "response.reasoning_summary_part.added", "summary_index": 0}),
            json!({"type": "response.reasoning_summary_text.delta", "summary_index": 0, "delta": "First."}),
            json!({"type": "response.reasoning_summary_part.added", "summary_index": 1}),
            json!({"type": "response.reasoning_summary_text.delta", "summary_index": 1, "delta": "Second."}),
            json!({"type": "response.output_item.added", "output_index": 1, "item": {"type": "message", "id": "msg_1", "role": "assistant", "content": []}}),
            json!({"type": "response.output_text.delta", "delta": "Hello"}),
            json!({"type": "response.output_text.delta", "delta": " world."}),
            completed("completed", json!([reasoning, message("Hello world.")]), usage(32_000, 30_000, 1_500, 50)),
        ])
        .header("x-ratelimit-limit-requests", "100")
        .header("x-ratelimit-remaining-requests", "75")
        .header("x-ratelimit-reset-requests", "6m0s"),
    ])
    .await;
    let (end, events) = run(&connector(&server), ask("gpt-6.1-sol", None), vec![]).await;
    assert!(end.ok, "{end:?}");
    assert_eq!(end.text, "Hello world.");
    assert_eq!(texts(&events), "Hello world.");
    assert_eq!(thoughts(&events), "First.\n\nSecond.");
    assert_eq!(
        entries(&events),
        vec![(Kind::Agent, "Hello world.".to_string())],
        "thoughts are never logged"
    );
    assert_eq!(
        usages(&events),
        vec![Usage {
            input: 500,
            cache_read: 30_000,
            cache_write: 1_500,
            output: 50,
            web_searches: 0,
            cache_write_long: 0,
        }]
    );
    assert!(events.contains(&Event::Window {
        name: "requests".into(),
        used: 0.25,
        resets_in: Some(360)
    }));

    let got = &server.requests()[0];
    assert_eq!(got.path, "/v1/responses");
    assert_eq!(
        got.headers["authorization"],
        "Bearer sk-test-openai-key-0123456789"
    );
    let body = &got.body;
    assert_eq!(body["store"], false);
    assert_eq!(body["service_tier"], "default");
    assert_eq!(
        body["reasoning"],
        json!({"effort": "high", "summary": "auto", "context": "all_turns"})
    );
    assert_eq!(
        body["input"][0],
        json!({"role": "developer", "content": [{"type": "input_text", "text": "You are a1pa."}]})
    );
    let content = &body["input"][1]["content"];
    assert_eq!(
        content[0]["prompt_cache_breakpoint"],
        json!({"mode": "explicit"})
    );
    assert!(content[1].get("prompt_cache_breakpoint").is_none());
    assert_eq!(
        content[2]["prompt_cache_breakpoint"],
        json!({"mode": "explicit"})
    );
    assert!(
        body.get("prompt_cache_options").is_none(),
        "a marked end is cached implicitly"
    );
    assert_eq!(body["tools"], json!([]));
}

#[tokio::test]
async fn a_function_call_round_trip_with_a_message_handed_mid_call() {
    let call = json!({"type": "function_call", "id": "fc_1", "call_id": "call_1", "name": "lookup", "arguments": "{\"id\":0,\"n\":2}", "status": "completed"});
    let server = Server::start(vec![
        Reply::sse(&[
            json!({"type": "response.output_item.added", "output_index": 0, "item": {"type": "function_call", "id": "fc_1", "call_id": "call_1", "name": "lookup", "arguments": ""}}),
            json!({"type": "response.function_call_arguments.delta", "delta": "{\"id\":0,"}),
            json!({"type": "response.function_call_arguments.delta", "delta": "\"n\":2}"}),
            completed("completed", json!([call.clone()]), usage(100, 0, 0, 20)),
        ]),
        reply("It says hello."),
    ])
    .await;
    let (in_tx, in_rx) = unbounded_channel();
    let tools = FakeTools::new(Some(in_tx.clone()));
    let (tx, mut rx) = unbounded_channel();
    let end = connector(&server)
        .call(
            ask("gpt-6.1-sol", Some(tools.clone())),
            tx,
            in_rx,
            CancellationToken::new(),
        )
        .await;
    let events: Vec<Event> = std::iter::from_fn(|| rx.try_recv().ok()).collect();
    assert!(end.ok, "{end:?}");
    assert_eq!(end.text, "It says hello.");
    assert_eq!(
        entries(&events),
        vec![
            (Kind::Tool, r#"lookup {"id":0,"n":2}"#.to_string()),
            (Kind::Echo, "0+1|hello".to_string()),
            (Kind::Agent, "It says hello.".to_string()),
        ]
    );
    let got = server.requests();
    assert_eq!(
        got[0].body["tools"][0],
        json!({"type": "function", "name": "lookup", "description": "Read a page of records.", "parameters": tools_schema()})
    );
    let input = got[1].body["input"].as_array().unwrap().clone();
    assert_eq!(
        input[1], got[0].body["input"][1],
        "the prefix is sent again unchanged"
    );
    assert_eq!(input[2], call, "the call goes back as it came");
    assert_eq!(
        input[3],
        json!({"type": "function_call_output", "call_id": "call_1", "output": [{"type": "input_text", "text": "0+1|hello"}]})
    );
    assert_eq!(
        input[4],
        json!({"role": "user", "content": [{"type": "input_text", "text": "Also: say hi."}]})
    );
    assert_eq!(input.len(), 5);
}

fn tools_schema() -> Value {
    json!({"type": "object", "properties": {"id": {"type": "integer"}, "n": {"type": "integer"}}, "required": ["id", "n"]})
}

#[tokio::test]
async fn a_rejected_key_is_auth() {
    let server = Server::start(vec![Reply::error(401, json!({"error": {"message": "Incorrect API key provided: sk-test-************6789.", "type": "invalid_request_error", "code": "invalid_api_key"}}))]).await;
    let (end, events) = run(&connector(&server), ask("gpt-6-luna", None), vec![]).await;
    assert_eq!(end.stop, Some(Stop::Auth));
    assert_eq!(retries(&events), 0);
    assert_eq!(server.requests().len(), 1);
}

#[tokio::test]
async fn exhausted_quota_needs_the_user_and_is_never_retried() {
    let server = Server::start(vec![Reply::error(429, json!({"error": {"message": "You exceeded your current quota, please check your plan and billing details.", "type": "insufficient_quota", "code": "insufficient_quota"}}))]).await;
    let (end, events) = run(&connector(&server), ask("gpt-6-luna", None), vec![]).await;
    // No window resets it: only the key's owner can add credit.
    assert_eq!(end.stop, Some(Stop::Credit));
    assert_eq!(retries(&events), 0);
}

#[tokio::test]
async fn rate_limits_and_server_errors_pass_then_down() {
    let limited = Reply::error(429, json!({"error": {"message": "Rate limit reached for requests", "type": "requests", "code": "rate_limit_exceeded"}})).header("retry-after", "0.01");
    let server = Server::start(vec![limited; 8]).await;
    let (end, events) = run(&connector(&server), ask("gpt-6-luna", None), vec![]).await;
    assert_eq!(end.stop, Some(Stop::Down));
    assert_eq!(server.requests().len(), 8);
    assert_eq!(retries(&events), 7);

    let failed = Reply::sse(&[json!({"type": "response.failed", "response": {"status": "failed", "error": {"code": "server_error", "message": "The server had an error"}, "output": []}})]).header("retry-after", "0.01");
    let server = Server::start(vec![failed, reply("Fine.")]).await;
    let (end, events) = run(&connector(&server), ask("gpt-6-luna", None), vec![]).await;
    assert!(end.ok);
    assert_eq!(retries(&events), 1);
}

#[tokio::test]
async fn refused_and_incomplete_responses_fail() {
    let refused = json!({"type": "message", "role": "assistant", "content": [{"type": "refusal", "refusal": "I can't help with that."}]});
    let server = Server::start(vec![Reply::sse(&[completed(
        "completed",
        json!([refused]),
        usage(10, 0, 0, 5),
    )])])
    .await;
    let (end, _) = run(&connector(&server), ask("gpt-6-luna", None), vec![]).await;
    assert_eq!(end.stop, Some(Stop::Fail));
    assert_eq!(end.text, "refused: I can't help with that.");

    let incomplete = json!({"type": "response.incomplete", "response": {"status": "incomplete", "incomplete_details": {"reason": "content_filter"}, "output": [message("Half")], "usage": usage(10, 0, 0, 5)}});
    let server = Server::start(vec![Reply::sse(&[
        json!({"type": "response.output_text.delta", "delta": "Half"}),
        incomplete,
    ])])
    .await;
    let (end, events) = run(&connector(&server), ask("gpt-6-luna", None), vec![]).await;
    assert_eq!(end.stop, Some(Stop::Fail));
    assert_eq!(end.text, "incomplete: content_filter");
    assert_eq!(
        entries(&events),
        vec![(
            Kind::Agent,
            "Half\n[cut off: incomplete: content_filter]".to_string()
        )]
    );
}

#[tokio::test]
async fn a_response_cut_by_the_output_limit_goes_on_as_one_reply() {
    let reasoning =
        json!({"type": "reasoning", "id": "rs_1", "summary": [], "encrypted_content": "gAAA"});
    let half = json!({"type": "message", "id": "msg_1", "role": "assistant", "status": "incomplete", "content": [{"type": "output_text", "text": "The quick brown ", "annotations": []}]});
    let incomplete = json!({"type": "response.incomplete", "response": {"status": "incomplete", "incomplete_details": {"reason": "max_output_tokens"}, "output": [reasoning, half], "usage": usage(10, 0, 0, 5)}});
    let server = Server::start(vec![
        Reply::sse(&[
            json!({"type": "response.output_text.delta", "delta": "The quick brown "}),
            incomplete,
        ]),
        reply("fox jumps."),
    ])
    .await;
    let tools = FakeTools::new(None);
    let (end, events) = run(
        &connector(&server),
        ask("gpt-6-luna", Some(tools.clone())),
        vec![],
    )
    .await;
    assert!(end.ok, "{end:?}");
    assert_eq!(texts(&events), "The quick brown fox jumps.");
    assert_eq!(
        entries(&events),
        vec![(Kind::Agent, "The quick brown fox jumps.".to_string())],
        "one reply, the blank where it was cut kept"
    );
    assert!(tools.calls.lock().unwrap().is_empty());
    let got = server.requests();
    assert_eq!(got.len(), 2);
    let input = got[1].body["input"].as_array().unwrap().clone();
    let first = got[0].body["input"].as_array().unwrap();
    assert_eq!(input[..first.len()], first[..], "the prefix is unchanged");
    let tail = &input[first.len()..];
    assert_eq!(
        tail[0]["type"], "reasoning",
        "the cut output goes back whole"
    );
    assert_eq!(tail[1]["type"], "message");
    assert_eq!(tail[2]["role"], "user");
    assert!(
        tail[2]["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("output limit")
    );
}

#[tokio::test]
async fn an_unknown_speed_is_not_sent() {
    let server = Server::start(vec![]).await;
    let mut a = ask("gpt-6-luna", None);
    a.pick.speed = Some("warp".into());
    let (end, _) = run(&connector(&server), a, vec![]).await;
    assert!(!end.ok);
    assert!(server.requests().is_empty());
}

#[tokio::test]
async fn an_unknown_model_fails_a_turn_and_only_delays_a_background_call() {
    let not_found = || {
        Reply::error(
            404,
            json!({"error": {"message": "The model `gpt-9` does not exist or you do not have access to it.", "type": "invalid_request_error", "code": "model_not_found"}}),
        )
    };
    let server = Server::start(vec![not_found(), not_found()]).await;
    let (end, events) = run(
        &connector(&server),
        ask("gpt-9", Some(FakeTools::new(None))),
        vec![],
    )
    .await;
    assert_eq!(end.stop, Some(Stop::Fail), "a turn: {end:?}");
    assert!(end.text.contains("does not exist"), "{}", end.text);
    assert_eq!(retries(&events), 0);
    let (end, events) = run(&connector(&server), ask("gpt-9", None), vec![]).await;
    assert_eq!(end.stop, Some(Stop::Down), "a background call: {end:?}");
    assert_eq!(retries(&events), 0);
    assert_eq!(server.requests().len(), 2, "each sent once");
}

fn keyed(key: &str, base: &str) -> OpenAiApi {
    OpenAiApi::with_flights(
        ApiConfig::new(key).with_base_url(base),
        Flights::new(Duration::from_secs(8)),
    )
}

#[tokio::test]
async fn a_pasted_key_is_trimmed_and_one_that_cannot_be_sent_is_auth() {
    let server = Server::start(vec![reply("Hi.")]).await;
    let p = keyed("  sk-test-openai-key-0123456789\r\n", &server.url);
    let (end, _) = run(&p, ask("gpt-6-luna", None), vec![]).await;
    assert!(end.ok, "{end:?}");
    assert_eq!(
        server.requests()[0].headers["authorization"],
        "Bearer sk-test-openai-key-0123456789"
    );
    let p = keyed("sk-test-openai\nkey-0123456789", &server.url);
    let (end, events) = run(&p, ask("gpt-6-luna", None), vec![]).await;
    assert_eq!(end.stop, Some(Stop::Auth), "{end:?}");
    assert_eq!(retries(&events), 0);
    assert_eq!(server.requests().len(), 1, "never sent");
}

#[tokio::test]
async fn a_base_url_that_is_none_is_never_asked_again() {
    for base in ["not a url", "ftp://example.com/v1", "localhost:8080/v1"] {
        let p = keyed("sk-test-openai-key-0123456789", base);
        let (end, events) = run(&p, ask("gpt-6-luna", Some(FakeTools::new(None))), vec![]).await;
        assert_eq!(end.stop, Some(Stop::Fail), "{base}: {end:?}");
        assert!(end.text.contains("base URL"), "{}", end.text);
        assert_eq!(retries(&events), 0);
        let (end, _) = run(&p, ask("gpt-6-luna", None), vec![]).await;
        assert_eq!(
            end.stop,
            Some(Stop::Down),
            "{base}: a background call is only delayed"
        );
    }
}

#[tokio::test]
async fn a_small_models_call_in_the_wrong_shape_is_mended() {
    // The arguments as a JSON string inside the JSON, and a number in quotes.
    let args = r#""{\"id\": 0, \"n\": \"2\"}""#;
    let call = json!({"type": "function_call", "id": "fc_1", "call_id": "call_1", "name": "lookup", "arguments": args});
    let server = Server::start(vec![
        Reply::sse(&[completed("completed", json!([call]), usage(10, 0, 0, 5))]),
        reply("Read it."),
    ])
    .await;
    let tools = FakeTools::new(None);
    let (end, events) = run(
        &connector(&server),
        ask("gpt-6-luna", Some(tools.clone())),
        vec![],
    )
    .await;
    assert!(end.ok, "{end:?}");
    assert_eq!(
        tools.calls.lock().unwrap().clone(),
        vec![("lookup".to_string(), json!({"id": 0, "n": 2}))]
    );
    assert_eq!(
        entries(&events)[0],
        (Kind::Tool, format!("lookup {args}")),
        "the call is logged as the model wrote it"
    );
}

/// Fast asked as its service tier, served at the standard speed (`service_tier: "default"`): the
/// speed told is normal, so its usage is priced so.
#[tokio::test]
async fn a_fast_request_served_at_the_normal_speed_says_so() {
    let server = Server::start(vec![reply("Done.")]).await;
    let mut a = ask("gpt-6.1-sol", None);
    a.pick.speed = Some("fast".into());
    let (end, events) = run(&connector(&server), a, vec![]).await;
    assert!(end.ok, "{end:?}");
    assert_eq!(server.requests()[0].body["service_tier"], "fast");
    let at = |want: fn(&Event) -> bool| events.iter().position(want);
    let speed = at(|e| matches!(e, Event::Speed { ran: None, .. }));
    let usage = at(|e| matches!(e, Event::Usage(_)));
    assert!(
        speed.is_some() && speed < usage,
        "told before the usage: {events:?}"
    );
}

/// The provider's own web search (developers.openai.com, web search, read 2026-11-12): offered
/// with the pages each search read, its call and its pages logged, and left out of what goes
/// back (nothing is stored there); only a search that ran is counted, a page it opened is not.
#[tokio::test]
async fn the_providers_web_search_is_offered_and_logged() {
    let search = json!({"type": "web_search_call", "id": "ws_1", "status": "completed",
        "action": {"type": "search", "query": "rust 1.95", "sources": [{"type": "url", "url": "https://blog.rust-lang.org/"}]}});
    let opened = json!({"type": "web_search_call", "id": "ws_2", "status": "completed",
        "action": {"type": "open_page", "url": "https://blog.rust-lang.org/"}});
    let failed = json!({"type": "web_search_call", "id": "ws_3", "status": "failed",
        "action": {"type": "search", "query": "rust 1.96"}});
    let cited = json!({"type": "message", "id": "msg_1", "role": "assistant", "status": "completed", "content": [{"type": "output_text", "text": "Rust 1.95 is out.",
        "annotations": [{"type": "url_citation", "start_index": 0, "end_index": 9, "url": "https://blog.rust-lang.org/", "title": "Rust Blog"}]}]});
    let call = json!({"type": "function_call", "id": "fc_1", "call_id": "call_1", "name": "lookup", "arguments": "{\"id\": 0, \"n\": 1}"});
    let server = Server::start(vec![
        Reply::sse(&[
            json!({"type": "response.output_item.added", "output_index": 0, "item": {"type": "web_search_call", "id": "ws_1"}}),
            completed(
                "completed",
                json!([search, opened, failed, cited, call]),
                usage(100, 0, 0, 5),
            ),
        ]),
        reply("Done."),
    ])
    .await;
    let tools = FakeTools::new(None);
    tools.web.store(true, std::sync::atomic::Ordering::SeqCst);
    let (end, events) = run(&connector(&server), ask("gpt-6.1-sol", Some(tools)), vec![]).await;
    assert!(end.ok, "{end:?}");
    let reqs = server.requests();
    let body = &reqs[0].body;
    assert!(
        body["tools"]
            .as_array()
            .unwrap()
            .contains(&json!({"type": "web_search"}))
    );
    assert_eq!(body["include"], json!(["web_search_call.action.sources"]));
    let got = entries(&events);
    // Each call, then its result, in order: the pages titled by the reply's citations; a page
    // opened named by its address; a failed search said so.
    let cited = "https://blog.rust-lang.org/ Rust Blog".to_string();
    let mut at = 0;
    for want in [
        (
            Kind::Tool,
            r#"web_search {"query":"rust 1.95"}"#.to_string(),
        ),
        (Kind::Echo, cited.clone()),
        (
            Kind::Tool,
            r#"web_search {"url":"https://blog.rust-lang.org/"}"#.to_string(),
        ),
        (Kind::Echo, cited),
        (
            Kind::Tool,
            r#"web_search {"query":"rust 1.96"}"#.to_string(),
        ),
        (Kind::Echo, "error: the search failed".to_string()),
        (Kind::Agent, "Rust 1.95 is out.".to_string()),
    ] {
        let Some(k) = got[at..].iter().position(|g| *g == want) else {
            panic!("{want:?} after {at} in {got:?}");
        };
        at += k + 1;
    }
    let back = reqs[1].body["input"].as_array().unwrap();
    assert!(back.iter().all(|i| i["type"] != "web_search_call"));
    assert_eq!(usages(&events)[0].web_searches, 1, "{events:?}");
}
