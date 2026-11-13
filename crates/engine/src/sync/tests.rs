//! The merges of what two a1pa processes write to the same files.

use super::*;

fn meta(json: serde_json::Value) -> Meta {
    let mut base = serde_json::json!({"id": "x", "created": 1, "updated": 1});
    if let (Some(b), Some(extra)) = (base.as_object_mut(), json.as_object()) {
        for (k, v) in extra {
            b.insert(k.clone(), v.clone());
        }
    }
    serde_json::from_value(base).expect("a meta")
}

fn texts(q: &[Queued]) -> Vec<&str> {
    q.iter().map(|q| q.text.as_str()).collect()
}

#[test]
fn a_stale_copy_never_overwrites_what_the_other_process_changed() {
    // The terminal named it and picked a model; the window, from its old copy, typed a draft.
    let base = meta(serde_json::json!({}));
    let window = meta(serde_json::json!({"draft": "brouillon"}));
    let disk = meta(serde_json::json!({"title": "Plan", "updated": 5,
            "pick": {"connector": "c", "model": "m"}, "unreleased": true}));
    let m = merge_meta(Some(&base), &window, &disk).meta;
    assert_eq!(m.title, "Plan");
    assert!(m.unreleased, "its feature still not in production");
    assert_eq!(m.pick.map(|p| p.model), Some("m".into()));
    assert_eq!(m.draft, "brouillon");
    assert_eq!(m.updated, 5);
}

/// A wake-up stopped by one process stays stopped though the other moved its run on; one set
/// by either comes.
#[test]
fn wake_ups_merge_by_name_and_a_stop_wins() {
    let w = |name: &str, next: i64| {
        serde_json::json!({"name": name, "every": {"minutes": 10},
            "text": "Look.", "next": next})
    };
    let base = meta(serde_json::json!({"wakes": [w("ci", 10), w("build", 10)]}));
    // This process ran "ci" (its next moved on) and set "deploy"; the other stopped "ci" and
    // ran "build".
    let ours = meta(serde_json::json!({"wakes": [w("ci", 20), w("build", 10), w("deploy", 5)]}));
    let disk = meta(serde_json::json!({"wakes": [w("build", 30)]}));
    let m = merge_meta(Some(&base), &ours, &disk).meta;
    let got: Vec<(&str, i64)> = m.wakes.iter().map(|w| (w.name.as_str(), w.next)).collect();
    assert_eq!(got, [("build", 30), ("deploy", 5)]);
}

#[test]
fn the_mode_merges_like_the_other_fields() {
    let base = meta(serde_json::json!({}));
    let disk = meta(serde_json::json!({"mode": "supervised"}));
    let kept = merge_meta(Some(&base), &base, &disk).meta;
    assert_eq!(
        kept.mode,
        Some(alpaa_core::Mode::Supervised),
        "set elsewhere"
    );
    let ours = meta(serde_json::json!({"mode": "edits"}));
    let mine = merge_meta(Some(&base), &ours, &disk).meta;
    assert_eq!(mine.mode, Some(alpaa_core::Mode::Edits), "set here");
}

/// One process turns Plan off while the other's turn in Plan writes its plan as ready (and the
/// other way round): the mode and Plan's record always come from the same side.
#[test]
fn the_mode_and_plans_record_never_mix_two_sides() {
    use crate::plus::plan::PlanWait;
    use alpaa_core::Mode;
    let base = meta(serde_json::json!({"mode": "plan", "plan": ["edits", null]}));
    let off = meta(serde_json::json!({"mode": "edits"}));
    let ready = meta(serde_json::json!({"mode": "plan", "plan": ["edits", 7]}));
    let pair = |m: &Meta| (m.mode, m.plan);
    let plan_ready = Some(PlanWait {
        back: Some(Mode::Edits),
        ready: Some(7),
    });
    // Nothing changed here, the disk turned Plan off: the disk's, record gone with the mode.
    let m = merge_meta(Some(&base), &base, &off).meta;
    assert_eq!(pair(&m), (Some(Mode::Edits), None));
    // Ours wrote the plan (its record only), the disk turned Plan off: ours, whole, never the
    // disk's mode with our record.
    let m = merge_meta(Some(&base), &ready, &off).meta;
    assert_eq!(pair(&m), (Some(Mode::Plan), plan_ready));
    // Ours turned Plan off, the disk wrote the plan: ours, whole.
    let m = merge_meta(Some(&base), &off, &ready).meta;
    assert_eq!(pair(&m), (Some(Mode::Edits), None));
}

#[test]
fn a_mode_a_newer_version_wrote_reads_as_none() {
    let m = meta(serde_json::json!({"mode": "turbo", "title": "Plan"}));
    assert_eq!((m.mode, m.title.as_str()), (None, "Plan"));
}

#[test]
fn a_new_conversation_keeps_what_it_holds_over_its_own_first_write() {
    // Made, then given a folder before its first write came back.
    let first = meta(serde_json::json!({}));
    let now = meta(serde_json::json!({"folders": ["D:/work"], "draft": "a"}));
    let m = merge_meta(None, &now, &first).meta;
    assert_eq!(m.folders, now.folders);
    assert_eq!(m.draft, "a");
}

#[test]
fn drafts_keep_both_texts_and_queues_add_what_the_other_queued() {
    let base = meta(serde_json::json!({"draft": "a", "queue": ["sent"]}));
    let ours = meta(serde_json::json!({"draft": "a\nmine", "queue": []}));
    let disk = meta(serde_json::json!({"draft": "a\ntheirs", "queue": ["sent", "new"]}));
    let m = merge_meta(Some(&base), &ours, &disk);
    assert_eq!(m.meta.draft, "theirs\n\na\nmine");
    assert_eq!(m.extra, "theirs");
    // "sent" left from here: not queued again; "new" came from the other.
    assert_eq!(texts(&m.meta.queue), vec!["new"]);
    // Unchanged here: the other's draft comes in as it is, its new lines told.
    let same = merge_meta(Some(&base), &base, &disk);
    assert_eq!(same.meta.draft, "a\ntheirs");
    assert_eq!(same.extra, "theirs");
    // Nothing new there: ours stays.
    let none = merge_meta(Some(&base), &ours, &base);
    assert_eq!(none.meta.draft, "a\nmine");
    assert!(none.extra.is_empty());
}

/// A stale copy still holding a message the other process sent does not queue it again;
/// a message both queued is there once.
#[test]
fn a_message_sent_by_the_other_process_is_not_queued_again() {
    let base = meta(serde_json::json!({"queue": ["q"]}));
    let stale = meta(serde_json::json!({"queue": ["q"], "draft": "x"}));
    let sent = meta(serde_json::json!({"queue": []}));
    assert!(merge_meta(Some(&base), &stale, &sent).meta.queue.is_empty());
    let none = meta(serde_json::json!({}));
    let both = meta(serde_json::json!({"queue": ["same"]}));
    let m = merge_meta(Some(&none), &both, &both);
    assert_eq!(texts(&m.meta.queue), vec!["same"]);
}

#[test]
fn connectors_merge_by_id_and_a_key_added_elsewhere_stays() {
    let c = |id: &str, key: &str| ConnectorConfig {
        id: id.into(),
        kind: crate::config::ConnectorKind::AnthropicApi,
        name: id.into(),
        key: Some(key.into()),
        base_url: None,
        config_dir: None,
        server: None,
        agent: None,
        cli: None,
        own_models: None,
    };
    let base = Config {
        connectors: vec![c("a", "1"), c("b", "1")],
        ..Config::default()
    };
    // Here: a model picked, "b" removed. There: "c" added with its key, "a"'s key changed.
    let mut ours = base.clone();
    ours.default_pick = Some(alpaa_core::Pick {
        connector: "a".into(),
        model: "m".into(),
        effort: None,
        speed: None,
    });
    ours.connectors.retain(|x| x.id != "b");
    let mut disk = base.clone();
    disk.connectors = vec![c("a", "2"), c("b", "1"), c("c", "3")];
    let m = merge_config(Some(&base), &ours, &disk);
    let ids: Vec<(&str, &str)> = m
        .connectors
        .iter()
        .map(|x| (x.id.as_str(), x.key.as_deref().unwrap_or("")))
        .collect();
    assert_eq!(ids, vec![("a", "2"), ("c", "3")]);
    assert!(m.default_pick.is_some());

    // An MCP server turned off here, another written by hand in the file meanwhile: both stay.
    let mut ours = base.clone();
    ours.mcp = "[docs]\noff = true\n".parse().unwrap();
    let mut disk = base.clone();
    disk.mcp = "[mine]\ncommand = \"my-mcp\"\n".parse().unwrap();
    let m = merge_config(Some(&base), &ours, &disk);
    assert!(
        m.mcp.contains_key("docs") && m.mcp.contains_key("mine"),
        "{:?}",
        m.mcp
    );
}

/// A window this process deleted (a limit that ended) stays deleted, unless another process
/// reported it again since.
#[test]
fn a_usage_window_deleted_here_stays_deleted_unless_reported_again() {
    let window = |seen_at: i64| crate::usage::Window {
        used: 1.0,
        resets_at: None,
        seen_at,
    };
    let with = |w: Option<crate::usage::Window>| -> UsageMap {
        let mut u = ConnectorUsage::default();
        if let Some(w) = w {
            u.windows.insert("limit".into(), w);
        }
        [("k".to_string(), u)].into()
    };
    let (base, ours) = (with(Some(window(10))), with(None));
    let m = merge_usage(Some(&base), &ours, &with(Some(window(10))));
    assert!(!m["k"].windows.contains_key("limit"), "deleted here");
    let m = merge_usage(Some(&base), &ours, &with(Some(window(20))));
    assert_eq!(m["k"].windows["limit"].seen_at, 20, "reported again since");
    // Never known here: the disk's stays.
    let m = merge_usage(Some(&with(None)), &ours, &with(Some(window(10))));
    assert!(m["k"].windows.contains_key("limit"));
}

#[test]
fn usage_counts_each_process_once() {
    let day = "2026-11-08".to_string();
    let u = |input: u64, micros: u64| ConnectorUsage {
        day: day.clone(),
        today: Usage {
            input,
            ..Usage::default()
        },
        today_micros: micros,
        total: Usage {
            input,
            ..Usage::default()
        },
        total_micros: micros,
        ..ConnectorUsage::default()
    };
    let base: UsageMap = [("k".to_string(), u(10, 100))].into();
    let ours: UsageMap = [("k".to_string(), u(15, 150))].into();
    let disk: UsageMap = [("k".to_string(), u(30, 300))].into();
    let m = merge_usage(Some(&base), &ours, &disk);
    assert_eq!(m["k"].today.input, 35);
    assert_eq!(m["k"].today_micros, 350);
    assert_eq!(m["k"].total_micros, 350);
}

/// The day's switches: each process's, once each, in their order, 50 at most; another day's
/// are gone.
#[test]
fn the_days_switches_merge_once_each() {
    let mv = |at: i64| crate::usage::Moved(at, "b".into(), "over:week:93".into());
    let u = |day: &str, moves: Vec<crate::usage::Moved>| ConnectorUsage {
        day: day.into(),
        today_moves: moves,
        ..ConnectorUsage::default()
    };
    let today = "2026-11-09";
    let base: UsageMap = [("k".to_string(), u(today, vec![mv(1)]))].into();
    let ours: UsageMap = [("k".to_string(), u(today, vec![mv(1), mv(3)]))].into();
    let disk: UsageMap = [("k".to_string(), u(today, vec![mv(1), mv(2)]))].into();
    let m = merge_usage(Some(&base), &ours, &disk);
    let ats: Vec<i64> = m["k"].today_moves.iter().map(|m| m.0).collect();
    assert_eq!(ats, [1, 2, 3]);
    let many: Vec<_> = (0..60).map(mv).collect();
    let ours: UsageMap = [("k".to_string(), u(today, many))].into();
    let m = merge_usage(Some(&base), &ours, &disk);
    assert_eq!(m["k"].today_moves.len(), crate::usage::MOVES_KEPT);
    assert_eq!(
        m["k"].today_moves.last().map(|m| m.0),
        Some(59),
        "the latest kept"
    );
    let yesterday: UsageMap = [("k".to_string(), u("2026-11-08", vec![mv(100)]))].into();
    let ours: UsageMap = [("k".to_string(), u(today, vec![mv(3)]))].into();
    let m = merge_usage(Some(&yesterday), &ours, &yesterday);
    let ats: Vec<i64> = m["k"].today_moves.iter().map(|m| m.0).collect();
    assert_eq!(ats, [3], "another day's are gone");
}

/// The other front end's text comes whole: a closing fence, an "ok" this one also typed, the
/// blank line between its paragraphs. Nothing it typed is dropped for looking like a known line.
#[test]
fn a_merged_draft_keeps_every_line_the_other_typed() {
    let base = "a";
    let ours = "a\nok\n```";
    let disk = "a\n```rust\nlet x = 1;\n```\n\nok";
    let (merged, extra) = merge_draft(base, ours, disk);
    assert_eq!(extra, "```rust\nlet x = 1;\n```\n\nok");
    assert_eq!(merged, "```rust\nlet x = 1;\n```\n\nok\n\na\nok\n```");
    // Too long to align line by line (lines moved around in a pasted log): counted instead,
    // what the other added still comes.
    let old: Vec<String> = (0..1500).map(|k| format!("line {k}")).collect();
    let mut new: Vec<String> = old.iter().rev().cloned().collect();
    new.insert(700, "added".into());
    let (_, extra) = merge_draft(&old.join("\n"), "mine", &new.join("\n"));
    assert_eq!(extra, "added");
}
