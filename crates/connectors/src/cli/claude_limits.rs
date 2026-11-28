//! A Claude account's plan and its windows, read through Claude Code's control protocol the way
//! the Agent SDK reads them: Claude Code started with `stream-json` in and out, then the
//! control requests `initialize` and `get_usage` on its input, each answered by a
//! `control_response` with the same `request_id`. No user message is ever written, so no model
//! is called; `get_usage` asks the plan's usage service with the account's session.
//! `initialize`'s answer also tells what the account offers (`offer`): who it is signed in as,
//! its models and their efforts, its CLI's commands.
//!
//! The windows kept are `five_hour` and `seven_day`, which bind every model, and the model
//! families' `seven_day_opus` and `seven_day_sonnet`, which bind only calls to their family: read
//! at rest too, a family's limit is seen to lift as soon as it does, not only at its next turn
//! (the engine tells the scope by the window's name). `get_usage`'s utilization is a percentage
//! (0 to 100), its reset an RFC 3339 time; a window the plan does not have comes as `null`.
//!
//! What starts with it is only Claude Code itself (`claude_args::probe`): no hook, no MCP
//! server, no user setting (verified on Claude Code 2.1.319 with a config whose hook and MCP
//! server leave a mark).

use std::ffi::OsString;
use std::path::Path;
use std::time::Duration;

use alpaa_core::Event;
use serde_json::{Value, json};

use super::claude_args;
use super::offer;
use super::plan::PlanLimits;
use super::probe::Probe;
use crate::limits;

/// How long Claude Code has to answer both requests.
const LIMIT: Duration = Duration::from_secs(20);

/// The windows that bind every call of the account, then those of a model family.
const WINDOWS: [&str; 4] = [
    "five_hour",
    "seven_day",
    "seven_day_opus",
    "seven_day_sonnet",
];

pub(super) async fn read(bin: &Path, env: Vec<(OsString, OsString)>) -> Result<PlanLimits, String> {
    let mut probe = Probe::start(bin, &claude_args::probe(), env, "Claude Code").await?;
    let ask = async {
        probe
            .send(&control("a1pa-init", json!({"subtype": "initialize"})))
            .await?;
        let init = probe.until(|m| answer(m, "a1pa-init")).await??;
        // Only the windows: the scan of local transcripts behind `behaviors` is skipped.
        let usage = json!({"subtype": "get_usage", "skip_behaviors": true});
        probe.send(&control("a1pa-usage", usage)).await?;
        let usage = probe.until(|m| answer(m, "a1pa-usage")).await??;
        Ok::<_, String>((init, usage))
    };
    let got = tokio::time::timeout(LIMIT, ask).await;
    probe.end().await;
    let (init, usage) =
        got.map_err(|_| format!("Claude Code did not answer in {} s", LIMIT.as_secs()))??;
    Ok(PlanLimits {
        offer: offer::from_claude(&init),
        ..read_usage(&usage, &init["account"])
    })
}

/// The commands Claude Code announces in `folders` (started in the first, the others added, with
/// every source of settings: `claude_args::probe_in`), through `initialize` alone: what a coding
/// conversation there offers at `/` (the user's own commands and skills, the folders').
pub(super) async fn read_commands(
    bin: &Path,
    env: Vec<(OsString, OsString)>,
    folders: &[std::path::PathBuf],
) -> Result<Vec<offer::OfferedCommand>, String> {
    if folders.is_empty() {
        return Err("no folder to read Claude Code's commands in".to_string());
    }
    // Only pass existing folders (without creating directories on a passive probe); if none
    // exists, fall back to a scratch folder so the user's global commands still load.
    // Allocated: at most the conversation's few folders, owned for `probe_in`.
    let mut existing = Vec::with_capacity(folders.len());
    for dir in folders {
        if tokio::fs::metadata(dir).await.is_ok_and(|m| m.is_dir()) {
            // Cloned: kept for `probe_in` when another folder is absent.
            existing.push(dir.clone());
        }
    }
    let (first, extra) = match existing.split_first() {
        Some((first, extra)) => (Some(first.as_path()), extra),
        None => (None, &[][..]),
    };
    let args = claude_args::probe_in(extra);
    let mut probe = Probe::start_in(bin, &args, env, "Claude Code", first).await?;
    let ask = async {
        probe
            .send(&control("a1pa-init", json!({"subtype": "initialize"})))
            .await?;
        probe.until(|m| answer(m, "a1pa-init")).await?
    };
    let got = tokio::time::timeout(LIMIT, ask).await;
    probe.end().await;
    let init =
        got.map_err(|_| format!("Claude Code did not answer in {} s", LIMIT.as_secs()))??;
    Ok(offer::claude_commands(&init))
}

/// A control request, as a line of Claude Code's input.
fn control(id: &str, request: Value) -> Value {
    json!({"type": "control_request", "request_id": id, "request": request})
}

/// The answer to control request `id`, if `msg` is it.
fn answer(msg: &Value, id: &str) -> Option<Result<Value, String>> {
    let r = &msg["response"];
    if msg["type"] != "control_response" || r["request_id"] != id {
        return None;
    }
    Some(if r["subtype"] == "success" {
        Ok(r["response"].clone())
    } else {
        let why = r["error"].as_str().unwrap_or("the request failed");
        Err(format!("Claude Code: {why}"))
    })
}

/// `get_usage`'s plan and windows; `account`: `initialize`'s, for the plan if `get_usage`
/// does not say it. No window when its plan limits do not apply (an API key, another
/// provider).
fn read_usage(usage: &Value, account: &Value) -> PlanLimits {
    let plan = usage["subscription_type"]
        .as_str()
        .or_else(|| account["subscriptionType"].as_str())
        .map(str::to_string);
    let limits = &usage["rate_limits"];
    let now = limits::now();
    let windows = if usage["rate_limits_available"] == true {
        WINDOWS
            .into_iter()
            .filter_map(|name| {
                let w = &limits[name];
                let used = w["utilization"].as_f64()?;
                let resets_in = w["resets_at"]
                    .as_str()
                    .and_then(limits::rfc3339)
                    .map(|at| at.saturating_sub(now));
                Some(Event::Window {
                    name: name.to_string(),
                    used: (used / 100.0).clamp(0.0, 1.0) as f32,
                    resets_in,
                })
            })
            .collect()
    } else {
        Vec::new()
    };
    PlanLimits {
        plan,
        windows,
        offer: None,
        resets: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `get_usage`'s answer as Claude Code 2.1.319 gave it for a Max account (shortened: the
    /// many windows of other products are null).
    const USAGE: &str = r#"{"type":"control_response","response":{"subtype":"success","request_id":"a1pa-usage","response":{"session":{"total_cost_usd":0,"total_api_duration_ms":0,"total_duration_ms":983,"total_lines_added":0,"total_lines_removed":0,"model_usage":{}},"subscription_type":"max","rate_limits_available":true,"rate_limits":{"five_hour":{"utilization":94,"resets_at":"2100-01-01T01:59:59.931471+00:00","limit_dollars":null,"used_dollars":null,"remaining_dollars":null,"locked_reason":null},"seven_day":{"utilization":71,"resets_at":"2100-01-02T16:59:59.931492+00:00","limit_dollars":null,"used_dollars":null,"remaining_dollars":null,"locked_reason":null},"seven_day_oauth_apps":null,"seven_day_opus":null,"seven_day_sonnet":null,"extra_usage":{"is_enabled":false,"monthly_limit":null,"used_credits":null,"utilization":null,"currency":null},"limits":[{"kind":"session","group":"session","percent":94,"severity":"critical","resets_at":"2100-01-01T01:59:59.931471+00:00","scope":null,"is_active":true}],"model_scoped":[{"display_name":"Fable","utilization":0,"resets_at":"2100-01-02T17:00:00+00:00"}]},"behaviors":null}}}"#;

    /// The same, for an account its plan limits do not apply to (a fresh config dir, signed
    /// out).
    const NO_LIMITS: &str = r#"{"type":"control_response","response":{"subtype":"success","request_id":"a1pa-usage","response":{"session":{"total_cost_usd":0,"total_api_duration_ms":0,"total_duration_ms":639,"total_lines_added":0,"total_lines_removed":0,"model_usage":{}},"subscription_type":null,"rate_limits_available":false,"rate_limits":null,"behaviors":null}}}"#;

    fn usage_of(line: &str) -> Value {
        let msg: Value = serde_json::from_str(line).unwrap();
        answer(&msg, "a1pa-usage").unwrap().unwrap()
    }

    #[test]
    fn plan_and_windows() {
        let got = read_usage(&usage_of(USAGE), &Value::Null);
        assert_eq!(got.plan.as_deref(), Some("max"));
        let names: Vec<(&str, f32)> = got
            .windows
            .iter()
            .filter_map(|w| match w {
                Event::Window {
                    name,
                    used,
                    resets_in: Some(_),
                } => Some((name.as_str(), *used)),
                _ => None,
            })
            .collect();
        assert_eq!(
            names,
            [("five_hour", 0.94), ("seven_day", 0.71)],
            "the windows that bind every call, as shares, with their reset"
        );
    }

    #[test]
    fn a_model_familys_window_is_read_at_rest() {
        let line = USAGE.replace(
            r#""seven_day_opus":null"#,
            r#""seven_day_opus":{"utilization":100,"resets_at":"2100-01-03T09:00:00+00:00"}"#,
        );
        let got = read_usage(&usage_of(&line), &Value::Null);
        let names: Vec<(&str, f32)> = got
            .windows
            .iter()
            .filter_map(|w| match w {
                Event::Window { name, used, .. } => Some((name.as_str(), *used)),
                _ => None,
            })
            .collect();
        assert_eq!(
            names,
            [
                ("five_hour", 0.94),
                ("seven_day", 0.71),
                ("seven_day_opus", 1.0)
            ],
            "Opus's own window beside the account's; Sonnet's, absent from the plan, left out"
        );
    }

    #[test]
    fn no_plan_limits_no_windows() {
        let got = read_usage(
            &usage_of(NO_LIMITS),
            &json!({"subscriptionType": "pro", "tokenSource": "none"}),
        );
        assert_eq!(got.windows, Vec::new());
        assert_eq!(
            got.plan.as_deref(),
            Some("pro"),
            "initialize's account tells the plan"
        );
    }

    #[test]
    fn answers_by_request() {
        let other = json!({"type": "control_response", "response": {"subtype": "success", "request_id": "a1pa-init", "response": {}}});
        assert_eq!(answer(&other, "a1pa-usage"), None);
        let event = json!({"type": "system", "subtype": "hook_started"});
        assert_eq!(answer(&event, "a1pa-usage"), None);
        let failed = json!({"type": "control_response", "response": {"subtype": "error", "request_id": "a1pa-usage", "error": "get_usage is not supported in this context"}});
        assert_eq!(
            answer(&failed, "a1pa-usage"),
            Some(Err(
                "Claude Code: get_usage is not supported in this context".into()
            ))
        );
        assert_eq!(
            control("a1pa-init", json!({"subtype": "initialize"})),
            json!({"type": "control_request", "request_id": "a1pa-init", "request": {"subtype": "initialize"}})
        );
    }
}
