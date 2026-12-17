//! The Anthropic API connector against canned Messages API streams on a local server.

use crate::common;
use std::time::Duration;

use alpaa_connectors::{AnthropicApi, ApiConfig, Flights};
use alpaa_core::{Event, Kind, Provider, Stop, Usage};
use common::{FakeTools, Reply, Server, ask, entries, retries, run, texts, thoughts, usages};
use serde_json::{Value, json};
use tokio::sync::mpsc::unbounded_channel;
use tokio_util::sync::CancellationToken;

fn connector(server: &Server) -> AnthropicApi {
    AnthropicApi::with_flights(
        ApiConfig::new("sk-ant-test-key").with_base_url(&server.url),
        Flights::new(Duration::from_secs(8)),
    )
}

fn start(input: u64, write: u64, read: u64) -> Value {
    json!({"type": "message_start", "message": {"id": "msg_1", "type": "message", "role": "assistant", "content": [], "stop_reason": null,
        "usage": {"input_tokens": input, "cache_creation_input_tokens": write, "cache_read_input_tokens": read, "output_tokens": 1}}})
}

fn block(i: u64, block: Value) -> Value {
    json!({"type": "content_block_start", "index": i, "content_block": block})
}

fn delta(i: u64, delta: Value) -> Value {
    json!({"type": "content_block_delta", "index": i, "delta": delta})
}

fn text(i: u64, t: &str) -> Value {
    delta(i, json!({"type": "text_delta", "text": t}))
}

fn stop_block(i: u64) -> Value {
    json!({"type": "content_block_stop", "index": i})
}

fn end(stop: &str, output: u64) -> [Value; 2] {
    [
        json!({"type": "message_delta", "delta": {"stop_reason": stop, "stop_sequence": null}, "usage": {"output_tokens": output}}),
        json!({"type": "message_stop"}),
    ]
}

fn reply(lines: &str) -> Reply {
    let mut events = vec![
        start(5, 0, 100),
        block(0, json!({"type": "text", "text": ""})),
        text(0, lines),
        stop_block(0),
    ];
    events.extend(end("end_turn", 3));
    Reply::sse(&events)
}

#[tokio::test]
async fn a_text_reply_with_its_usage_and_windows() {
    let mut events = vec![
        start(10, 2000, 30000),
        json!({"type": "ping"}),
        block(0, json!({"type": "text", "text": ""})),
        text(0, "Hello"),
        text(0, " there."),
        stop_block(0),
    ];
    events.extend(end("end_turn", 7));
    let reply = Reply::sse(&events)
        .header("anthropic-ratelimit-tokens-limit", "1000")
        .header("anthropic-ratelimit-tokens-remaining", "900")
        .header("anthropic-ratelimit-tokens-reset", "2099-01-01T00:00:00Z");
    let server = Server::start(vec![reply]).await;
    let (end, events) = run(&connector(&server), ask("claude-opus-5-5", None), vec![]).await;
    assert!(end.ok, "{end:?}");
    assert_eq!(end.text, "Hello there.");
    assert_eq!(texts(&events), "Hello there.");
    assert_eq!(
        entries(&events),
        vec![(Kind::Agent, "Hello there.".to_string())]
    );
    assert_eq!(
        usages(&events),
        vec![Usage {
            input: 10,
            cache_write: 2000,
            cache_read: 30000,
            output: 7,
            web_searches: 0,
            cache_write_long: 0,
        }]
    );
    assert!(events.iter().any(|e| matches!(e, Event::Window { name, used, resets_in: Some(_) } if name == "tokens" && (*used - 0.1).abs() < 1e-6)));

    let got = &server.requests()[0];
    assert_eq!(got.path, "/v1/messages");
    assert_eq!(got.headers["x-api-key"], "sk-ant-test-key");
    assert_eq!(got.headers["anthropic-version"], "2023-06-01");
    let body = &got.body;
    assert_eq!(body["model"], "claude-opus-5-5");
    assert_eq!(body["stream"], true);
    assert_eq!(body["max_tokens"], 128_000);
    assert_eq!(
        body["system"][0]["cache_control"],
        json!({"type": "ephemeral"})
    );
    assert_eq!(
        body["cache_control"],
        json!({"type": "ephemeral"}),
        "a marked end sets the top-level mark too"
    );
    let content = &body["messages"][0]["content"];
    assert_eq!(content[0]["cache_control"], json!({"type": "ephemeral"}));
    assert!(content[1].get("cache_control").is_none());
    assert_eq!(content[2]["cache_control"], json!({"type": "ephemeral"}));
    assert_eq!(body["output_config"]["effort"], "high");
    assert!(body.get("tools").is_none(), "no tool host: no tools");
}

/// The longer cache (docs/CONNECTORS.md §6.20): every mark asks for an hour, and the part of the
/// writes kept an hour is read, to be priced as such.
#[tokio::test]
async fn the_longer_cache_asks_an_hour_and_counts_its_writes() {
    let mut first = start(10, 2000, 0);
    first["message"]["usage"]["cache_creation"] =
        json!({"ephemeral_5m_input_tokens": 0, "ephemeral_1h_input_tokens": 2000});
    let mut events = vec![
        first,
        block(0, json!({"type": "text", "text": "ok"})),
        stop_block(0),
    ];
    events.extend(end("end_turn", 1));
    let server = Server::start(vec![Reply::sse(&events)]).await;
    let long = AnthropicApi::with_flights(
        ApiConfig::new("k")
            .with_base_url(&server.url)
            .with_long_cache(true),
        Flights::new(Duration::from_secs(8)),
    );
    let (end, events) = run(&long, ask("claude-opus-5-5", None), vec![]).await;
    assert!(end.ok, "{end:?}");
    assert_eq!(usages(&events)[0].cache_write_long, 2000);
    let hour = json!({"type": "ephemeral", "ttl": "1h"});
    assert_eq!(
        server.requests()[0].body["system"][0]["cache_control"],
        hour
    );
    assert_eq!(long.caps("claude-opus-5-5").cache.ttl_ms, 3_600_000);
}

#[tokio::test]
async fn thinking_and_a_tool_round_trip_with_a_message_handed_mid_call() {
    let mut first = vec![
        start(5, 1000, 0),
        block(0, json!({"type": "thinking", "thinking": ""})),
        delta(
            0,
            json!({"type": "thinking_delta", "thinking": "Let me look that up."}),
        ),
        delta(0, json!({"type": "signature_delta", "signature": "sig-1"})),
        stop_block(0),
        block(1, json!({"type": "text", "text": ""})),
        text(1, "Looking."),
        stop_block(1),
        block(
            2,
            json!({"type": "tool_use", "id": "toolu_1", "name": "lookup", "input": {}}),
        ),
        delta(
            2,
            json!({"type": "input_json_delta", "partial_json": "{\"id\": 0,"}),
        ),
        delta(
            2,
            json!({"type": "input_json_delta", "partial_json": " \"n\": 2}"}),
        ),
        stop_block(2),
    ];
    first.extend(end("tool_use", 30));
    let server = Server::start(vec![Reply::sse(&first), reply("It says hello.")]).await;
    let (in_tx, in_rx) = unbounded_channel();
    let tools = FakeTools::new(Some(in_tx.clone()));
    let (tx, mut rx) = unbounded_channel();
    let p = connector(&server);
    let end = p
        .call(
            ask("claude-opus-5-5", Some(tools.clone())),
            tx,
            in_rx,
            CancellationToken::new(),
        )
        .await;
    let events: Vec<Event> = std::iter::from_fn(|| rx.try_recv().ok()).collect();
    assert!(end.ok, "{end:?}");
    assert_eq!(end.text, "It says hello.");
    assert!(end.left.is_empty());
    assert_eq!(thoughts(&events), "Let me look that up.");
    assert_eq!(
        entries(&events),
        vec![
            (Kind::Agent, "Looking.".to_string()),
            (Kind::Tool, r#"lookup {"id":0,"n":2}"#.to_string()),
            (Kind::Echo, "0+1|hello".to_string()),
            (Kind::Agent, "It says hello.".to_string()),
        ]
    );
    assert_eq!(
        tools.calls.lock().unwrap().clone(),
        vec![("lookup".to_string(), json!({"id": 0, "n": 2}))]
    );
    assert_eq!(usages(&events).len(), 2, "one usage per request");

    let got = server.requests();
    assert_eq!(got.len(), 2);
    let first_body = &got[0].body;
    assert_eq!(first_body["tools"][0]["name"], "lookup");
    assert_eq!(first_body["tools"][0]["eager_input_streaming"], true);
    let second = &got[1].body["messages"];
    assert_eq!(
        second[0], first_body["messages"][0],
        "the prefix is sent again unchanged"
    );
    assert_eq!(second[1]["role"], "assistant");
    assert_eq!(
        second[1]["content"][0],
        json!({"type": "thinking", "thinking": "Let me look that up.", "signature": "sig-1"})
    );
    assert_eq!(second[1]["content"][2]["input"], json!({"id": 0, "n": 2}));
    assert_eq!(second[2]["role"], "user");
    assert_eq!(
        second[2]["content"][0],
        json!({"type": "tool_result", "tool_use_id": "toolu_1", "content": [{"type": "text", "text": "0+1|hello"}], "is_error": false})
    );
    assert_eq!(
        second[2]["content"][1],
        json!({"type": "text", "text": "Also: say hi."}),
        "a message handed mid-call follows the results"
    );
    assert_eq!(second.as_array().unwrap().len(), 3);
}

#[tokio::test]
async fn a_message_handed_during_the_last_reply_gets_its_own_step() {
    let server = Server::start(vec![reply("First."), reply("Hi again.")]).await;
    let (end, events) = run(
        &connector(&server),
        ask("claude-haiku-5-5", None),
        vec![alpaa_core::Say::text("One more thing")],
    )
    .await;
    assert!(end.ok);
    assert_eq!(end.text, "Hi again.");
    assert_eq!(entries(&events).len(), 2);
    let got = server.requests();
    assert_eq!(
        got[1].body["messages"][2]["content"][0]["text"],
        "One more thing"
    );
}

#[tokio::test]
async fn a_rejected_key_is_auth_and_never_retried() {
    let server = Server::start(vec![Reply::error(401, json!({"type": "error", "error": {"type": "authentication_error", "message": "invalid x-api-key"}}))]).await;
    let (end, events) = run(&connector(&server), ask("claude-opus-5-5", None), vec![]).await;
    assert!(!end.ok);
    assert_eq!(end.stop, Some(Stop::Auth));
    assert_eq!(end.text, "HTTP 401: invalid x-api-key");
    assert_eq!(server.requests().len(), 1);
    assert_eq!(retries(&events), 0);
}

#[tokio::test]
async fn overloaded_is_retried_then_down() {
    let overloaded = Reply::error(
        529,
        json!({"type": "error", "error": {"type": "overloaded_error", "message": "Overloaded"}}),
    )
    .header("retry-after", "0.01");
    let server = Server::start(vec![overloaded; 8]).await;
    let (end, events) = run(&connector(&server), ask("claude-opus-5-5", None), vec![]).await;
    assert_eq!(end.stop, Some(Stop::Down));
    assert!(end.text.contains("Overloaded"), "{}", end.text);
    assert_eq!(server.requests().len(), 8);
    assert_eq!(retries(&events), 7);
}

#[tokio::test]
async fn a_rate_limit_passes() {
    let limited = Reply::error(
        429,
        json!({"type": "error", "error": {"type": "rate_limit_error", "message": "slow down"}}),
    )
    .header("retry-after", "0.01");
    let server = Server::start(vec![limited, reply("Fine.")]).await;
    let (end, events) = run(&connector(&server), ask("claude-opus-5-5", None), vec![]).await;
    assert!(end.ok);
    assert_eq!(end.text, "Fine.");
    assert_eq!(retries(&events), 1);
    assert_eq!(server.requests().len(), 2);
}

#[tokio::test]
async fn a_stream_error_drops_what_it_streamed_and_asks_again() {
    let broken = Reply::sse(&[
        start(5, 0, 0),
        block(0, json!({"type": "text", "text": ""})),
        text(0, "Half"),
        json!({"type": "error", "error": {"type": "overloaded_error", "message": "Overloaded"}}),
    ])
    .header("retry-after", "0.01");
    let server = Server::start(vec![broken, reply("Whole.")]).await;
    let (end, events) = run(&connector(&server), ask("claude-opus-5-5", None), vec![]).await;
    assert!(end.ok);
    let at = events
        .iter()
        .position(|e| matches!(e, Event::Retry { .. }))
        .expect("a retry");
    assert_eq!(texts(&events[..at]), "Half");
    assert_eq!(texts(&events[at..]), "Whole.");
    assert_eq!(
        entries(&events),
        vec![(Kind::Agent, "Whole.".to_string())],
        "the dropped try is never logged"
    );
}

#[tokio::test]
async fn a_refusal_fails_and_logs_what_it_said() {
    let mut events = vec![
        start(5, 0, 0),
        block(0, json!({"type": "text", "text": ""})),
        text(0, "I can"),
    ];
    events.push(json!({"type": "message_delta", "delta": {"stop_reason": "refusal", "stop_details": {"type": "refusal", "category": "cyber", "explanation": "declined"}}, "usage": {"output_tokens": 2}}));
    events.push(json!({"type": "message_stop"}));
    let server = Server::start(vec![Reply::sse(&events)]).await;
    let (end, events) = run(&connector(&server), ask("claude-opus-5-5", None), vec![]).await;
    assert_eq!(end.stop, Some(Stop::Fail));
    assert_eq!(end.text, "stopped: refusal (declined)");
    assert_eq!(
        entries(&events),
        vec![(
            Kind::Agent,
            "I can\n[cut off: stopped: refusal (declined)]".to_string()
        )]
    );
    assert_eq!(server.requests().len(), 1);
}

#[tokio::test]
async fn exhausted_credit_needs_the_user() {
    let server = Server::start(vec![Reply::error(400, json!({"type": "error", "error": {"type": "invalid_request_error", "message": "Your credit balance is too low to access the Anthropic API."}}))]).await;
    let (end, _) = run(&connector(&server), ask("claude-opus-5-5", None), vec![]).await;
    // No window resets it: only the key's owner can add credit.
    assert_eq!(end.stop, Some(Stop::Credit));
    assert!(end.text.contains("credit balance"), "{}", end.text);
    assert_eq!(server.requests().len(), 1);
}

#[tokio::test]
async fn a_stop_ends_the_call_at_once_and_keeps_what_streamed() {
    let mut events = vec![
        start(5, 0, 0),
        block(0, json!({"type": "text", "text": ""})),
        text(0, "Partial"),
    ];
    events.extend(end("end_turn", 3));
    let full = Reply::sse(&events);
    let cut = full.body.find("message_delta").unwrap() - "event: ".len();
    let server = Server::start(vec![full.hang_after(cut)]).await;
    let (tx, mut rx) = unbounded_channel();
    let (in_tx, in_rx) = unbounded_channel();
    in_tx.send(alpaa_core::Say::text("queued").into()).unwrap();
    let stop = CancellationToken::new();
    let p = connector(&server);
    let call = tokio::spawn(p.call(ask("claude-opus-5-5", None), tx, in_rx, stop.clone()));
    loop {
        if let Some(Event::Text(_)) = rx.recv().await {
            break;
        }
    }
    stop.cancel();
    let end = tokio::time::timeout(Duration::from_secs(5), call)
        .await
        .expect("stops at once")
        .unwrap();
    let events: Vec<Event> = std::iter::from_fn(|| rx.try_recv().ok()).collect();
    assert_eq!(end.stop, Some(Stop::Lost));
    assert_eq!(end.left.len(), 1, "the message never taken comes back");
    assert_eq!(
        entries(&events),
        vec![(Kind::Agent, "Partial\n[cut off: stopped]".to_string())]
    );
}

#[tokio::test]
async fn no_key_is_auth() {
    let server = Server::start(vec![]).await;
    let p = AnthropicApi::with_flights(
        ApiConfig::new("").with_base_url(&server.url),
        Flights::new(Duration::from_secs(8)),
    );
    let (end, _) = run(&p, ask("claude-opus-5-5", None), vec![]).await;
    assert_eq!(end.stop, Some(Stop::Auth));
    assert!(server.requests().is_empty());
}

#[tokio::test]
async fn a_call_waits_for_the_leader_writing_its_prefix() {
    let server = Server::start(vec![reply("First.").delay(400), reply("Second.")]).await;
    let p = std::sync::Arc::new(connector(&server));
    let a = ask("claude-opus-5-5", None);
    let mut b = a.clone();
    b.blocks[2].text = "Turn: the user's new message:\n\nAnother".into();
    let first = tokio::spawn({
        let p = p.clone();
        async move { run(&*p, a, vec![]).await }
    });
    tokio::time::sleep(Duration::from_millis(100)).await;
    let started = std::time::Instant::now();
    let (end, _) = run(&*p, b, vec![]).await;
    assert!(end.ok);
    assert!(first.await.unwrap().0.ok);
    let got = server.requests();
    assert_eq!(got.len(), 2);
    let waited = got[1].at.duration_since(started);
    assert!(
        waited >= Duration::from_millis(250),
        "the second request went before the first began: {waited:?}"
    );
}

#[tokio::test]
async fn calls_with_another_prefix_do_not_wait() {
    let server = Server::start(vec![reply("First.").delay(400), reply("Second.")]).await;
    let p = std::sync::Arc::new(connector(&server));
    let a = ask("claude-opus-5-5", None);
    let mut b = a.clone();
    b.blocks[0].text = "<chat>another view</chat>".into();
    let first = tokio::spawn({
        let p = p.clone();
        async move { run(&*p, a, vec![]).await }
    });
    tokio::time::sleep(Duration::from_millis(100)).await;
    let started = std::time::Instant::now();
    run(&*p, b, vec![]).await;
    first.await.unwrap();
    let got = server.requests();
    assert!(got[1].at.duration_since(started) < Duration::from_millis(250));
}

#[tokio::test]
async fn a_stream_reads_alike_however_its_lines_end_and_its_data_splits() {
    let mut events = vec![
        start(5, 0, 100),
        block(0, json!({"type": "text", "text": ""})),
        text(0, "Hi"),
        stop_block(0),
    ];
    events.extend(end("end_turn", 3));
    // Lone CRs end the lines, and each event's JSON spans several `data:` lines.
    let body: String = events
        .iter()
        .map(|e| {
            let data: String = serde_json::to_string_pretty(e)
                .unwrap()
                .lines()
                .map(|l| format!("data: {l}\r"))
                .collect();
            format!(
                ": keep-alive\revent: {}\r{data}\r",
                e["type"].as_str().unwrap()
            )
        })
        .collect();
    let server = Server::start(vec![Reply {
        body,
        ..Reply::sse(&[])
    }])
    .await;
    let (end, events) = run(&connector(&server), ask("claude-opus-5-5", None), vec![]).await;
    assert!(end.ok, "{end:?}");
    assert_eq!(end.text, "Hi");
    assert_eq!(retries(&events), 0);
}

#[tokio::test]
async fn a_request_too_large_fails_a_turn_and_only_delays_a_background_call() {
    let too_large = || {
        Reply::error(
            413,
            json!({"type": "error", "error": {"type": "request_too_large", "message": "Request exceeds the maximum allowed number of bytes."}}),
        )
    };
    let server = Server::start(vec![too_large(), too_large()]).await;
    let (end, events) = run(
        &connector(&server),
        ask("claude-opus-5-5", Some(FakeTools::new(None))),
        vec![],
    )
    .await;
    assert_eq!(end.stop, Some(Stop::Fail), "a turn: {end:?}");
    assert!(end.text.contains("maximum allowed"), "{}", end.text);
    assert_eq!(retries(&events), 0);
    let (end, events) = run(&connector(&server), ask("claude-opus-5-5", None), vec![]).await;
    assert_eq!(end.stop, Some(Stop::Down), "a background call: {end:?}");
    assert_eq!(retries(&events), 0);
    assert_eq!(server.requests().len(), 2, "each sent once");
}

/// A reply cut by the output limit after `said`, a thought first.
fn cut(said: &str) -> Vec<Value> {
    let mut events = vec![
        start(5, 1000, 0),
        block(0, json!({"type": "thinking", "thinking": ""})),
        delta(
            0,
            json!({"type": "thinking_delta", "thinking": "Long one."}),
        ),
        delta(0, json!({"type": "signature_delta", "signature": "sig-1"})),
        stop_block(0),
    ];
    if !said.is_empty() {
        events.extend([
            block(1, json!({"type": "text", "text": ""})),
            text(1, said),
            stop_block(1),
        ]);
    }
    events
}

#[tokio::test]
async fn a_reply_cut_by_the_output_limit_goes_on_as_one_reply() {
    let mut first = cut("The quick brown fo");
    first.extend(end("max_tokens", 128_000));
    let server = Server::start(vec![Reply::sse(&first), reply("x jumps.")]).await;
    let (end, events) = run(
        &connector(&server),
        ask("claude-opus-5-5", Some(FakeTools::new(None))),
        vec![],
    )
    .await;
    assert!(end.ok, "{end:?}");
    assert_eq!(end.text, "The quick brown fox jumps.");
    assert_eq!(texts(&events), "The quick brown fox jumps.");
    assert_eq!(
        entries(&events),
        vec![(Kind::Agent, "The quick brown fox jumps.".to_string())],
        "logged once, whole"
    );
    let got = server.requests();
    assert_eq!(got.len(), 2);
    let second = &got[1].body["messages"];
    assert_eq!(
        second[0], got[0].body["messages"][0],
        "the prefix is unchanged"
    );
    assert_eq!(second[1]["role"], "assistant");
    assert_eq!(
        second[1]["content"][0],
        json!({"type": "thinking", "thinking": "Long one.", "signature": "sig-1"}),
        "the cut output goes back whole"
    );
    assert_eq!(second[1]["content"][1]["text"], "The quick brown fo");
    assert_eq!(
        second[2]["role"], "user",
        "no prefill: a user turn asks to go on"
    );
    let note = second[2]["content"][0]["text"].as_str().unwrap();
    assert!(note.contains("cut off by the output limit"), "{note}");
    assert_eq!(second.as_array().unwrap().len(), 3);
}

#[tokio::test]
async fn a_tool_call_cut_by_the_output_limit_is_not_run_and_written_again() {
    let mut first = cut("Zooming.");
    first.extend([
        block(
            2,
            json!({"type": "tool_use", "id": "toolu_1", "name": "lookup", "input": {}}),
        ),
        delta(
            2,
            json!({"type": "input_json_delta", "partial_json": "{\"id\": 0, \"n\""}),
        ),
    ]);
    first.extend(end("max_tokens", 128_000));
    let mut again = vec![
        start(5, 0, 1000),
        block(
            0,
            json!({"type": "tool_use", "id": "toolu_2", "name": "lookup", "input": {}}),
        ),
        delta(
            0,
            json!({"type": "input_json_delta", "partial_json": "{\"id\": 0, \"n\": 2}"}),
        ),
        stop_block(0),
    ];
    again.extend(end("tool_use", 20));
    let server = Server::start(vec![Reply::sse(&first), Reply::sse(&again), reply("Done.")]).await;
    let tools = FakeTools::new(None);
    let (end, events) = run(
        &connector(&server),
        ask("claude-opus-5-5", Some(tools.clone())),
        vec![],
    )
    .await;
    assert!(end.ok, "{end:?}");
    assert_eq!(
        tools.calls.lock().unwrap().len(),
        1,
        "only the call written whole runs"
    );
    assert_eq!(
        entries(&events),
        vec![
            (Kind::Agent, "Zooming.".to_string()),
            (Kind::Tool, r#"lookup {"id":0,"n":2}"#.to_string()),
            (Kind::Echo, "0+1|hello".to_string()),
            (Kind::Agent, "Done.".to_string()),
        ],
        "the cut call is never logged: it never ran"
    );
    let second = &server.requests()[1].body["messages"];
    let back = &second[2]["content"];
    assert_eq!(back[0]["type"], "tool_result");
    assert_eq!(back[0]["tool_use_id"], "toolu_1");
    assert_eq!(back[0]["is_error"], true);
    assert!(back[1]["text"].as_str().unwrap().contains("output limit"));
}

#[tokio::test]
async fn cuts_with_nothing_but_thoughts_end_the_call() {
    let mut first = cut("");
    first.extend(end("max_tokens", 128_000));
    let server = Server::start(vec![Reply::sse(&first), Reply::sse(&first)]).await;
    let (end, events) = run(
        &connector(&server),
        ask("claude-opus-5-5", Some(FakeTools::new(None))),
        vec![],
    )
    .await;
    assert_eq!(end.stop, Some(Stop::Cut));
    assert_eq!(end.text, "stopped: max_tokens");
    assert!(entries(&events).is_empty());
    assert_eq!(server.requests().len(), 2, "one more try, then it stops");
}

#[tokio::test]
async fn a_cut_reply_is_logged_before_a_retry_drops_the_screen() {
    let mut first = cut("Half a ");
    first.extend(end("max_tokens", 128_000));
    let busy = Reply::error(
        529,
        json!({"type": "error", "error": {"type": "overloaded_error", "message": "Overloaded"}}),
    )
    .header("retry-after", "0.01");
    let server = Server::start(vec![Reply::sse(&first), busy, reply("reply.")]).await;
    let (end, events) = run(
        &connector(&server),
        ask("claude-opus-5-5", Some(FakeTools::new(None))),
        vec![],
    )
    .await;
    assert!(end.ok, "{end:?}");
    let at = events
        .iter()
        .position(|e| matches!(e, Event::Retry { .. }))
        .expect("a retry");
    assert_eq!(
        entries(&events[..at]),
        vec![(Kind::Agent, "Half a".to_string())],
        "what the screen showed is logged before the retry drops it"
    );
    assert_eq!(
        entries(&events[at..]),
        vec![(Kind::Agent, "reply.".to_string())]
    );
}

#[tokio::test]
async fn an_image_too_large_is_made_smaller_before_it_is_sent() {
    use base64::Engine;
    let mut png = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgb8(image::RgbImage::new(9000, 20))
        .write_to(&mut png, image::ImageFormat::Png)
        .unwrap();
    let original = alpaa_core::Img {
        mime: "image/png".into(),
        data: png.into_inner().into(),
    };
    let server = Server::start(vec![reply("A thin line.")]).await;
    let mut a = ask("claude-opus-5-5", None);
    a.imgs = vec![original.clone()];
    let (end, _) = run(&connector(&server), a, vec![]).await;
    assert!(end.ok, "{end:?}");
    let body = &server.requests()[0].body;
    let content = body["messages"][0]["content"].as_array().unwrap();
    let sent = content
        .iter()
        .find(|c| c["type"] == "image")
        .expect("the image");
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(sent["source"]["data"].as_str().unwrap())
        .unwrap();
    let pic = image::load_from_memory(&bytes).unwrap();
    assert_eq!(
        (pic.width(), pic.height()),
        (8000, 17),
        "Anthropic takes 8000 px a side at most"
    );
    assert_eq!(sent["source"]["media_type"], "image/png");
}

#[tokio::test]
async fn a_background_call_cut_by_the_output_limit_ends_at_once() {
    // A title asks for one line, with no tools: it never goes on.
    let mut first = cut("A line that never");
    first.extend(end("max_tokens", 128_000));
    let server = Server::start(vec![Reply::sse(&first)]).await;
    let (end, _) = run(&connector(&server), ask("claude-haiku-5-5", None), vec![]).await;
    assert_eq!(end.stop, Some(Stop::Fail));
    assert_eq!(server.requests().len(), 1);
}

/// A chat goes before the call's own blocks as messages: the user's as
/// theirs (the mark on their last), the agent's as its own text (docs/MEMORY.md §9 bis).
#[tokio::test]
async fn the_chat_so_far_goes_as_messages() {
    struct Past;
    impl alpaa_core::ToolHost for Past {
        fn specs(&self) -> std::sync::Arc<[alpaa_core::ToolSpec]> {
            Default::default()
        }
        fn call(&self, _: String, _: Value) -> alpaa_core::BoxFuture<'static, alpaa_core::Say> {
            Box::pin(async { alpaa_core::Say::default() })
        }
        fn past(&self) -> Vec<alpaa_core::Past> {
            vec![
                alpaa_core::Past {
                    user: true,
                    text: "one".into(),
                    mark: true,
                },
                alpaa_core::Past {
                    user: false,
                    text: "ok 1".into(),
                    mark: false,
                },
            ]
        }
    }
    let server = Server::start(vec![reply("ok 2")]).await;
    let mut a = ask("claude-opus-5-5", None);
    a.system = "".into();
    a.blocks = vec![alpaa_core::Block::new("two", true)];
    a.tools = Some(std::sync::Arc::new(Past));
    let (end, _) = run(&connector(&server), a, vec![]).await;
    assert!(end.ok, "{end:?}");
    let body = &server.requests()[0].body;
    assert!(body.get("system").is_none(), "no system prompt of ours");
    let messages = body["messages"].as_array().expect("messages");
    assert_eq!(messages.len(), 3);
    assert_eq!(messages[0]["role"], "user");
    assert_eq!(messages[0]["content"][0]["text"], "one");
    assert_eq!(
        messages[0]["content"][0]["cache_control"],
        json!({"type": "ephemeral"})
    );
    assert_eq!(messages[1]["role"], "assistant");
    assert_eq!(
        messages[1]["content"],
        json!([{"type": "text", "text": "ok 1"}])
    );
    assert_eq!(messages[2]["content"][0]["text"], "two");
}

/// Fast mode asked: the request says `speed: "fast"` (and the beta header); the speed the
/// response ran at is told before its usage, from `usage.speed`.
#[tokio::test]
async fn fast_mode_is_asked_and_the_speed_served_is_told() {
    let mut fast = vec![
        json!({"type": "message_start", "message": {"id": "msg_1", "type": "message", "role": "assistant", "content": [], "stop_reason": null,
            "usage": {"input_tokens": 5, "cache_creation_input_tokens": 0, "cache_read_input_tokens": 0, "output_tokens": 1, "speed": "fast"}}}),
        block(0, json!({"type": "text", "text": ""})),
        text(0, "Quick."),
        stop_block(0),
    ];
    fast.extend(end("end_turn", 2));
    let server = Server::start(vec![Reply::sse(&fast), reply("Slow.")]).await;
    let mut a = ask("claude-opus-5-5", None);
    a.pick.speed = Some("fast".into());
    let (end, events) = run(&connector(&server), a, vec![]).await;
    assert!(end.ok, "{end:?}");
    let speeds: Vec<&Event> = events
        .iter()
        .filter(|e| matches!(e, Event::Speed { .. }))
        .collect();
    assert_eq!(
        speeds,
        [&Event::Speed {
            ran: Some("fast".into()),
            why: None
        }]
    );
    let got = &server.requests()[0];
    assert_eq!(got.body["speed"], "fast");
    assert_eq!(got.headers["anthropic-beta"], "fast-mode-2026-02-01");
    // Normal: no speed asked, none told (the stream says none).
    let (end, events) = run(&connector(&server), ask("claude-opus-5-5", None), vec![]).await;
    assert!(end.ok, "{end:?}");
    assert!(!events.iter().any(|e| matches!(e, Event::Speed { .. })));
    assert!(server.requests()[1].body.get("speed").is_none());
}

// Recorded streams: Anthropic's own, as its streaming documentation shows them whole
// (platform.claude.com/docs/en/build-with-claude/streaming, "Full HTTP stream response"), copied
// byte for byte into `fixtures/`. The streams built above cover what the documentation shows no
// recording of (refusals, cuts, errors, cache usage).

#[tokio::test]
async fn a_recorded_text_stream_is_one_reply_with_its_usage() {
    let server = Server::start(vec![Reply::recorded(include_str!(
        "fixtures/anthropic-text.sse"
    ))])
    .await;
    let (end, events) = run(&connector(&server), ask("claude-opus-5-5", None), vec![]).await;
    assert!(end.ok, "{end:?}");
    assert_eq!(end.text, "Hello!");
    assert_eq!(texts(&events), "Hello!");
    assert_eq!(entries(&events), vec![(Kind::Agent, "Hello!".to_string())]);
    assert_eq!(
        usages(&events),
        vec![Usage {
            input: 25,
            output: 15,
            ..Usage::default()
        }]
    );
}

#[tokio::test]
async fn a_recorded_tool_use_stream_runs_the_tool_and_sends_its_result_back() {
    let server = Server::start(vec![
        Reply::recorded(include_str!("fixtures/anthropic-tool-use.sse")),
        Reply::recorded(include_str!("fixtures/anthropic-text.sse")),
    ])
    .await;
    let tools = FakeTools::new(None);
    let (end, events) = run(
        &connector(&server),
        ask("claude-opus-5-5", Some(tools.clone())),
        vec![],
    )
    .await;
    assert!(end.ok, "{end:?}");
    assert_eq!(end.text, "Hello!");
    let said = entries(&events);
    assert_eq!(
        said[0],
        (
            Kind::Agent,
            "Okay, let's check the weather for San Francisco, CA:".to_string()
        )
    );
    assert_eq!(
        said[1],
        (
            Kind::Tool,
            r#"get_weather {"location":"San Francisco, CA"}"#.to_string()
        )
    );
    assert_eq!(said.last(), Some(&(Kind::Agent, "Hello!".to_string())));
    let got = server.requests();
    assert_eq!(got.len(), 2, "the result goes back in a second request");
    let second = &got[1].body["messages"];
    assert_eq!(
        second[1]["content"][1]["input"],
        json!({"location": "San Francisco, CA"})
    );
    assert_eq!(
        second[2]["content"][0]["tool_use_id"],
        "toolu_01T1x1fJ34qAmk2tNTrN7Up6"
    );
}

#[tokio::test]
async fn a_recorded_thinking_stream_shows_its_thoughts_and_logs_only_the_reply() {
    let server = Server::start(vec![Reply::recorded(include_str!(
        "fixtures/anthropic-thinking.sse"
    ))])
    .await;
    let (end, events) = run(&connector(&server), ask("claude-opus-5-5", None), vec![]).await;
    assert!(end.ok, "{end:?}");
    assert_eq!(
        end.text,
        "The greatest common divisor of 1071 and 462 is **21**."
    );
    assert!(
        thoughts(&events).ends_with("The remainder is 0, so GCD(1071, 462) = 21."),
        "{}",
        thoughts(&events)
    );
    assert_eq!(
        entries(&events),
        vec![(
            Kind::Agent,
            "The greatest common divisor of 1071 and 462 is **21**.".to_string()
        )],
        "thoughts are never logged"
    );
}

/// The provider's own web search, as its stream sends it (platform.claude.com, web search tool,
/// read 2026-11-12): offered when the conversation asks, its call and its pages logged, and its
/// blocks sent back as they came in the next request of the call.
#[tokio::test]
async fn the_providers_web_search_is_offered_logged_and_sent_back() {
    let mut first = vec![
        start(10, 0, 100),
        block(
            0,
            json!({"type": "server_tool_use", "id": "srvtoolu_1", "name": "web_search", "input": {}}),
        ),
        delta(
            0,
            json!({"type": "input_json_delta", "partial_json": "{\"query\": \"rust 1.95\"}"}),
        ),
        stop_block(0),
        block(
            1,
            json!({"type": "web_search_tool_result", "tool_use_id": "srvtoolu_1", "content": [
                {"type": "web_search_result", "url": "https://blog.rust-lang.org/", "title": "Rust Blog", "encrypted_content": "EqgfCio", "page_age": "November 6, 2026"}
            ]}),
        ),
        stop_block(1),
        block(2, json!({"type": "text", "text": ""})),
        text(2, "Rust 1.95 is out."),
        delta(
            2,
            json!({"type": "citations_delta", "citation": {"type": "web_search_result_location", "url": "https://blog.rust-lang.org/", "title": "Rust Blog", "encrypted_index": "Eo8B", "cited_text": "Rust 1.95"}}),
        ),
        stop_block(2),
        block(
            3,
            json!({"type": "tool_use", "id": "toolu_1", "name": "lookup", "input": {}}),
        ),
        delta(
            3,
            json!({"type": "input_json_delta", "partial_json": "{\"id\": 0, \"n\": 1}"}),
        ),
        stop_block(3),
    ];
    // The searches it ran and bills, told with the output.
    first.extend([
        json!({"type": "message_delta", "delta": {"stop_reason": "tool_use", "stop_sequence": null},
            "usage": {"output_tokens": 20, "server_tool_use": {"web_search_requests": 1}}}),
        json!({"type": "message_stop"}),
    ]);
    let server = Server::start(vec![Reply::sse(&first), reply("Done.")]).await;
    let tools = FakeTools::new(None);
    tools.web.store(true, std::sync::atomic::Ordering::SeqCst);
    let (end, events) = run(
        &connector(&server),
        ask("claude-opus-5-5", Some(tools)),
        vec![],
    )
    .await;
    assert!(end.ok, "{end:?}");
    let reqs = server.requests();
    let defs = reqs[0].body["tools"].as_array().unwrap();
    assert_eq!(
        defs.last(),
        Some(&json!({"type": "web_search_20250305", "name": "web_search"}))
    );
    let got = entries(&events);
    for want in [
        (
            Kind::Tool,
            r#"web_search {"query":"rust 1.95"}"#.to_string(),
        ),
        (
            Kind::Echo,
            "https://blog.rust-lang.org/ Rust Blog".to_string(),
        ),
        (Kind::Agent, "Rust 1.95 is out.".to_string()),
    ] {
        assert!(got.contains(&want), "{want:?} in {got:?}");
    }
    let back = &reqs[1].body["messages"][1]["content"];
    assert_eq!(back[1]["content"][0]["encrypted_content"], "EqgfCio");
    assert_eq!(back[2]["citations"][0]["encrypted_index"], "Eo8B");
    let searched: Vec<u64> = usages(&events).iter().map(|u| u.web_searches).collect();
    assert_eq!(searched, [1, 0], "the search counts in its own request");
}

/// A request the provider refuses for its own web search (an organization that turned it off):
/// sent again at once without it, and the call answers.
#[tokio::test]
async fn a_web_search_refused_goes_again_without_it() {
    let refused = Reply::error(
        400,
        json!({"type": "error", "error": {"type": "invalid_request_error", "message": "Web search is not enabled for this organization."}}),
    );
    let server = Server::start(vec![refused, reply("Done.")]).await;
    let tools = FakeTools::new(None);
    tools.web.store(true, std::sync::atomic::Ordering::SeqCst);
    let (end, _) = run(
        &connector(&server),
        ask("claude-opus-5-5", Some(tools)),
        vec![],
    )
    .await;
    assert!(end.ok, "{end:?}");
    let reqs = server.requests();
    let named = |k: usize| -> Vec<String> {
        reqs[k].body["tools"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["name"].as_str().unwrap_or_default().to_string())
            .collect()
    };
    assert!(named(0).contains(&"web_search".to_string()));
    assert!(!named(1).contains(&"web_search".to_string()));
}

/// Turned off for the conversation, the search is not offered; a search that failed is logged as
/// a failed call, its code its words, and is not billed (`web_search_requests` 0).
#[tokio::test]
async fn a_search_turned_off_is_not_offered_and_a_failed_one_is_logged_as_failed() {
    let mut events = vec![
        start(10, 0, 100),
        block(
            0,
            json!({"type": "server_tool_use", "id": "srvtoolu_1", "name": "web_search", "input": {"query": "x"}}),
        ),
        stop_block(0),
        block(
            1,
            json!({"type": "web_search_tool_result", "tool_use_id": "srvtoolu_1",
                "content": {"type": "web_search_tool_result_error", "error_code": "max_uses_exceeded"}}),
        ),
        stop_block(1),
        block(2, json!({"type": "text", "text": ""})),
        text(2, "No search left."),
        stop_block(2),
    ];
    events.extend([
        json!({"type": "message_delta", "delta": {"stop_reason": "end_turn", "stop_sequence": null},
            "usage": {"output_tokens": 5, "server_tool_use": {"web_search_requests": 0}}}),
        json!({"type": "message_stop"}),
    ]);
    let server = Server::start(vec![Reply::sse(&events)]).await;
    let (end, got) = run(
        &connector(&server),
        ask("claude-opus-5-5", Some(FakeTools::new(None))),
        vec![],
    )
    .await;
    assert!(end.ok, "{end:?}");
    let tools = server.requests()[0].body["tools"].clone();
    assert!(
        tools
            .as_array()
            .is_none_or(|t| t.iter().all(|d| d["name"] != "web_search")),
        "{tools}"
    );
    let logged = entries(&got);
    assert!(
        logged.contains(&(Kind::Echo, "error: max_uses_exceeded".to_string())),
        "{logged:?}"
    );
    assert_eq!(usages(&got)[0].web_searches, 0);
}
