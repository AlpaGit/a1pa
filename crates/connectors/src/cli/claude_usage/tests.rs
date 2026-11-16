use super::*;
use serde_json::json;

fn message(id: &str) -> Value {
    json!({"type":"assistant","message":{"id":id,"model":"sonnet","usage":{
        "input_tokens":10,"cache_read_input_tokens":900,"cache_creation_input_tokens":90,"output_tokens":1
    }}})
}
fn bill(event: Option<Subagent>) -> Usage {
    match event {
        Some(Subagent::Usage { usage, .. }) => usage,
        _ => Usage::default(),
    }
}
fn total(events: Vec<Subagent>) -> Usage {
    let mut u = Usage::default();
    for event in events {
        u.add(bill(Some(event)));
    }
    u
}
fn start(c: &mut Counts, id: &str) {
    c.own("child", &json!({"type":"stream_event","event":{"type":"message_start","message":message(id)["message"]}}));
}
fn output(c: &mut Counts, n: u64) {
    c.own("child", &json!({"type":"stream_event","event":{"type":"message_delta","usage":{"output_tokens":n}}}));
}
fn stop(c: &mut Counts) -> Option<Subagent> {
    c.own(
        "child",
        &json!({"type":"stream_event","event":{"type":"message_stop"}}),
    )
}

/// Copies share an id; placeholder output is unknown, then the detailed stream corrects it.
/// Snapshots are reconciled only after all forwarded messages, not at an intermediate result.
#[test]
fn native_usage_counts_requests_once_and_reconciles_models() {
    let mut c = Counts::default();
    let first = c.own("child", &message("m1"));
    assert!(matches!(
        first,
        Some(Subagent::Usage {
            request: true,
            completed: false,
            usage: Usage { output: 0, .. },
            ..
        })
    ));
    let mut all = bill(first);
    assert_eq!(c.own("child", &message("m1")), None);
    start(&mut c, "m1");
    output(&mut c, 80);
    let correction = stop(&mut c);
    assert!(matches!(
        correction,
        Some(Subagent::Usage {
            request: false,
            completed: true,
            ..
        })
    ));
    all.add(bill(correction));
    assert_eq!(c.own("child", &message("m1")), None);
    let result = json!({"modelUsage":{"sonnet":{"inputTokens":20,"cacheReadInputTokens":1800,
        "cacheCreationInputTokens":180,"outputTokens":90}}});
    c.result(&result);
    // A forwarded request can arrive after the snapshot. No aggregate has been billed yet.
    all.add(bill(c.own("nested", &message("m2"))));
    c.result(&result);
    all.add(total(c.finish()));
    assert_eq!((all.prefix(), all.output), (2000, 90));
    assert!(c.finish().is_empty());
}

/// New activity after a result remains billed even if no later result arrives.
#[test]
fn a_new_request_after_an_aggregate_is_not_hidden_by_a_credit() {
    let mut c = Counts::default();
    c.result(&json!({"modelUsage":{"sonnet":{"inputTokens":10}}}));
    let observed = bill(c.own("child", &message("new")));
    assert_eq!(observed.prefix(), 1000);
    let extra = total(c.finish());
    assert_eq!(extra.input, 0);
}

/// A resumed session's first aggregate includes history. Only later internal spend can be
/// recovered; the first interval remains the requests actually observed, not invented tokens.
#[test]
fn resumed_totals_do_not_charge_history_again() {
    let mut c = Counts {
        resumed: true,
        ..Default::default()
    };
    assert_eq!(bill(c.own("child", &message("new"))).prefix(), 1000);
    c.result(&json!({"modelUsage":{"sonnet":{"inputTokens":10010,"outputTokens":5020}}}));
    c.result(&json!({"modelUsage":{"sonnet":{"inputTokens":10010,"outputTokens":5040}}}));
    assert_eq!(total(c.finish()).output, 20);
}

/// A stream interrupted before message_stop preserves partial counters and says no final
/// output was observed. Merely receiving an assistant block never invents that final count.
#[test]
fn interrupted_native_stream_preserves_only_received_counters() {
    let mut c = Counts::default();
    start(&mut c, "stream");
    output(&mut c, 80);
    let cut = c.cut();
    assert!(matches!(
        &cut[..],
        [Subagent::Usage {
            completed: false,
            request: true,
            ..
        }]
    ));
    assert_eq!(total(cut).output, 80);
    assert!(c.cut().is_empty());
}

/// SDK aliases normalize both ledgers; two root models must not be folded into the last one.
#[test]
fn canonical_models_and_multiple_root_models_are_reconciled_once() {
    let mut c = Counts::default();
    c.main(
        "sonnet",
        Usage {
            input: 10,
            ..Default::default()
        },
    );
    c.main(
        "opus",
        Usage {
            input: 20,
            ..Default::default()
        },
    );
    c.result(&json!({"modelUsage":{
        "sonnet":{"canonicalModel":"claude-sonnet","inputTokens":10},
        "opus":{"canonicalModel":"claude-opus","inputTokens":20}
    }}));
    assert!(c.finish().is_empty());
    let mut unknown = Counts::default();
    unknown.main(
        "",
        Usage {
            input: 30,
            ..Default::default()
        },
    );
    unknown.result(&json!({"modelUsage":{"sonnet":{"inputTokens":10},"opus":{"inputTokens":20}}}));
    assert!(unknown.finish().is_empty());
}

/// A resumed child's input may already belong to the first snapshot while its stream is still
/// open. That input must not absorb an unrelated internal call after the baseline.
#[test]
fn a_resumed_baseline_includes_received_in_flight_counters() {
    let mut c = Counts {
        resumed: true,
        ..Default::default()
    };
    start(&mut c, "live");
    output(&mut c, 0);
    c.result(
        &json!({"modelUsage":{"sonnet":{"inputTokens":10010,"cacheReadInputTokens":900,
        "cacheCreationInputTokens":90,"outputTokens":0}}}),
    );
    let seen = bill(stop(&mut c));
    c.result(
        &json!({"modelUsage":{"sonnet":{"inputTokens":10110,"cacheReadInputTokens":900,
        "cacheCreationInputTokens":90,"outputTokens":0}}}),
    );
    let extra = total(c.finish());
    assert_eq!((seen.input, extra.input), (10, 100));
}
