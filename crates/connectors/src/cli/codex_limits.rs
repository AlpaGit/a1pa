//! A ChatGPT account's plan windows, read by Codex's app server (`codex app-server`, JSON-RPC
//! on stdio: `initialize`, `initialized`, then `account/rateLimits/read`): no model call. A
//! window is `primary` (5 hours) or `secondary` (a week), its `usedPercent` and `resetsAt`.
//!
//! `codex exec` tells no windows, so they are read after its calls (docs/CONNECTORS.md §3), and
//! at rest. The app server starts the user's MCP servers only with a thread, and none is
//! started here (verified on Codex 0.166 with a config whose MCP server leaves a mark): it
//! reads the account, refreshes its model list, and answers. That list (`model/list`) is what the
//! account offers: its models, their efforts and their speeds (`serviceTiers`).

use std::ffi::OsString;
use std::path::Path;
use std::time::Duration;

use alpaa_core::Event;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::offer::{Offer, OfferedModel, OfferedSpeed};
use super::plan::PlanLimits;
use super::probe::Probe;
use crate::limits;

/// How long the app server has to answer.
const LIMIT: Duration = Duration::from_secs(20);

/// How long it has to say who the account is, once the windows are read: an answer read from
/// the files it already holds (a fraction of a second, seen on Codex 0.166); a Codex that says
/// nothing costs the read no more than this.
const ACCOUNT: Duration = Duration::from_secs(3);

pub(super) async fn read(bin: &Path, env: Vec<(OsString, OsString)>) -> Result<PlanLimits, String> {
    let mut probe = Probe::start(bin, &["app-server".to_string()], env, "Codex").await?;
    let ask = async {
        let init = json!({"id": 1, "method": "initialize", "params": {"clientInfo": {"name": "a1pa", "title": "a1pa", "version": env!("CARGO_PKG_VERSION")}}});
        probe.send(&init).await?;
        probe.until(|m| answer(m, 1)).await??;
        probe.send(&json!({"method": "initialized"})).await?;
        probe.send(&json!({"id": 2, "method": "account/rateLimits/read", "params": {"excludeResetCreditDetails": true}})).await?;
        let limits = probe.until(|m| answer(m, 2)).await??;
        // Who it is, on the same connection, without refreshing its tokens: the windows stand
        // without it (a Codex that does not know the request, or that is slow to say).
        probe
            .send(&json!({"id": 3, "method": "account/read", "params": {"refreshToken": false}}))
            .await?;
        let account = tokio::time::timeout(ACCOUNT, probe.until(|m| answer(m, 3))).await;
        let identity = match account {
            Ok(Ok(Ok(account))) => read_identity(&account),
            _ => None,
        };
        // Its models, the same way: the windows and who it is stand without them.
        let mut models = Vec::new();
        let mut cursor = Value::Null;
        for page in 0..PAGES {
            let id = 4 + page;
            let params = json!({"cursor": cursor, "includeHidden": false});
            probe
                .send(&json!({"id": id, "method": "model/list", "params": params}))
                .await?;
            let listed = tokio::time::timeout(ACCOUNT, probe.until(|m| answer(m, id))).await;
            let Ok(Ok(Ok(listed))) = listed else {
                break;
            };
            models.extend(read_models(&listed));
            // Moved out of the answer, which is dropped with this page.
            cursor = listed["nextCursor"].clone();
            if !cursor.is_string() {
                break;
            }
        }
        Ok::<_, String>((limits, identity, models))
    };
    let got = tokio::time::timeout(LIMIT, ask).await;
    probe.end().await;
    let (result, identity, models) =
        got.map_err(|_| format!("Codex did not answer in {} s", LIMIT.as_secs()))??;
    let mut limits = read_limits(&result);
    let offer = Offer {
        identity,
        models,
        ..Offer::default()
    };
    limits.offer = (offer != Offer::default()).then_some(offer);
    Ok(limits)
}

/// How many pages of models are asked for at most: Codex lists a dozen in one.
const PAGES: u64 = 4;

/// The models of a `model/list` answer (Codex 0.166's `ModelListResponse`), those its own picker
/// hides left out: what `turn/start` takes (`model`), the name Codex shows, the efforts, and the
/// speeds of its `serviceTiers` (else the older `additionalSpeedTiers`). Codex names its Fast
/// tier `priority` (and takes `fast` for it): it is our `fast`; `flex`, slower and cheaper, is no
/// speed to choose here; any other tier keeps Codex's word.
pub(super) fn read_models(result: &Value) -> Vec<OfferedModel> {
    // Owned: the offer outlives the answer (it goes to the engine and on to the interfaces).
    let text = |v: &Value| v.as_str().map(str::trim).unwrap_or_default().to_string();
    let speed = |id: String| match id.as_str() {
        "priority" | "fast" => alpaa_core::FAST.to_string(),
        _ => id,
    };
    result["data"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|m| m["hidden"] != true)
        .filter_map(|m| {
            let model = Some(text(&m["model"]))
                .filter(|s| !s.is_empty())
                .or_else(|| Some(text(&m["id"])).filter(|s| !s.is_empty()))?;
            let efforts = m["supportedReasoningEfforts"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|e| text(&e["reasoningEffort"]))
                .filter(|e| !e.is_empty())
                .collect();
            let tiers: Vec<OfferedSpeed> = match m["serviceTiers"].as_array() {
                Some(tiers) if !tiers.is_empty() => tiers
                    .iter()
                    .map(|t| OfferedSpeed {
                        id: speed(text(&t["id"])),
                        name: text(&t["name"]),
                        about: text(&t["description"]),
                    })
                    .collect(),
                _ => m["additionalSpeedTiers"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|t| OfferedSpeed::bare(&speed(text(t))))
                    .collect(),
            };
            let speeds = tiers
                .into_iter()
                .filter(|t| !t.id.is_empty() && t.id != "flex" && t.id != "default")
                .collect();
            Some(OfferedModel {
                // Twice: Codex takes the model by the name it lists it under.
                id: model.clone(),
                model,
                name: text(&m["displayName"]),
                about: text(&m["description"]),
                // What Codex runs it at when no effort is asked, as its list says.
                default_effort: Some(text(&m["defaultReasoningEffort"])).filter(|e| !e.is_empty()),
                efforts,
                speeds,
            })
        })
        .collect()
}

/// Who a ChatGPT account is, in `account/read`'s answer (`{account: {type: "chatgpt", email,
/// workspaceName}}`, Codex 0.166): its email, else its workspace; None for a key, or an
/// account that says neither.
fn read_identity(result: &Value) -> Option<String> {
    let account = &result["account"];
    if account["type"].as_str() != Some("chatgpt") {
        return None;
    }
    ["email", "workspaceName"]
        .into_iter()
        .filter_map(|field| account[field].as_str())
        .find(|said| !said.is_empty())
        // Kept with the windows, past this answer.
        .map(str::to_string)
}

/// The answer to request `id`, if `msg` is it.
fn answer(msg: &Value, id: u64) -> Option<Result<Value, String>> {
    if msg["id"].as_u64() != Some(id) {
        return None;
    }
    Some(match msg["error"]["message"].as_str() {
        Some(why) => Err(format!("Codex: {why}")),
        None => Ok(msg["result"].clone()),
    })
}

/// `account/rateLimits/read`'s windows.
pub(super) fn read_limits(result: &Value) -> PlanLimits {
    let limits = &result["rateLimits"];
    let now = limits::now();
    let windows = ["primary", "secondary"]
        .into_iter()
        .filter_map(|slot| {
            let w = &limits[slot];
            let used = w["usedPercent"].as_f64()?;
            let name = match w["windowDurationMins"].as_u64() {
                Some(300) => "five_hour".to_string(),
                Some(10_080) => "seven_day".to_string(),
                Some(m) => format!("{m}_minutes"),
                None => slot.to_string(),
            };
            let resets_in = w["resetsAt"].as_u64().map(|at| at.saturating_sub(now));
            Some(Event::Window {
                name,
                used: (used / 100.0).clamp(0.0, 1.0) as f32,
                resets_in,
            })
        })
        .collect();
    PlanLimits {
        plan: limits["planType"].as_str().map(str::to_string),
        windows,
        offer: None,
        // The reserve's count comes with every read, its details asked for or not.
        resets: result["rateLimitResetCredits"]["availableCount"]
            .as_u64()
            .map(|n| u32::try_from(n).unwrap_or(u32::MAX)),
    }
}

/// What spending one of a ChatGPT account's banked resets came to, as Codex 0.166's app server
/// answers `account/rateLimitResetCredit/consume` (`ConsumeAccountRateLimitResetCreditOutcome`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ResetOutcome {
    /// The account's windows were reset.
    Reset,
    /// Nothing was used up: the reset was not spent.
    NothingToReset,
    /// No reset left in the reserve.
    NoCredit,
    /// That attempt (its key) was spent already: by an earlier try that did not hear back.
    AlreadyRedeemed,
}

impl ResetOutcome {
    fn read(word: &str) -> Option<ResetOutcome> {
        Some(match word {
            "reset" => ResetOutcome::Reset,
            "nothingToReset" => ResetOutcome::NothingToReset,
            "noCredit" => ResetOutcome::NoCredit,
            "alreadyRedeemed" => ResetOutcome::AlreadyRedeemed,
            _ => return None,
        })
    }
}

/// A banked reset spent, and the windows read again right after on the same connection (None:
/// they did not come in time; the next read at rest tells them).
#[derive(Clone, Debug, PartialEq)]
pub struct ResetSpent {
    pub outcome: ResetOutcome,
    pub limits: Option<PlanLimits>,
}

/// Spends one banked reset (`account/rateLimitResetCredit/consume`, the reserve's next one),
/// under `key`: one attempt, the same key when it is tried again (Codex then answers
/// `alreadyRedeemed` rather than spending a second one). No model call.
pub(super) async fn use_reset(
    bin: &Path,
    env: Vec<(OsString, OsString)>,
    key: &str,
) -> Result<ResetSpent, String> {
    let mut probe = Probe::start(bin, &["app-server".to_string()], env, "Codex").await?;
    let ask = async {
        let init = json!({"id": 1, "method": "initialize", "params": {"clientInfo": {"name": "a1pa", "title": "a1pa", "version": env!("CARGO_PKG_VERSION")}}});
        probe.send(&init).await?;
        probe.until(|m| answer(m, 1)).await??;
        probe.send(&json!({"method": "initialized"})).await?;
        let params = json!({"idempotencyKey": key});
        probe
            .send(&json!({"id": 2, "method": "account/rateLimitResetCredit/consume", "params": params}))
            .await?;
        let spent = probe.until(|m| answer(m, 2)).await??;
        let outcome = spent["outcome"]
            .as_str()
            .and_then(ResetOutcome::read)
            .ok_or_else(|| format!("Codex: an answer a1pa does not know: {spent}"))?;
        // The windows as they stand now, on the same connection: what waited may go on.
        probe
            .send(&json!({"id": 3, "method": "account/rateLimits/read", "params": {"excludeResetCreditDetails": true}}))
            .await?;
        let read = tokio::time::timeout(ACCOUNT, probe.until(|m| answer(m, 3))).await;
        let limits = match read {
            Ok(Ok(Ok(result))) => Some(read_limits(&result)),
            _ => None,
        };
        Ok::<_, String>(ResetSpent { outcome, limits })
    };
    let got = tokio::time::timeout(LIMIT, ask).await;
    probe.end().await;
    got.map_err(|_| format!("Codex did not answer in {} s", LIMIT.as_secs()))?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plan_windows() {
        let result = json!({"rateLimits": {
            "primary": {"usedPercent": 42, "windowDurationMins": 300, "resetsAt": 4_102_444_800u64},
            "secondary": {"usedPercent": 7, "windowDurationMins": 10080, "resetsAt": null},
            "planType": "pro"
        }});
        let got = read_limits(&result);
        assert_eq!(got.plan.as_deref(), Some("pro"));
        assert!(
            matches!(&got.windows[0], Event::Window { name, used, resets_in: Some(_) } if name == "five_hour" && (*used - 0.42).abs() < 1e-6)
        );
        assert_eq!(
            got.windows[1],
            Event::Window {
                name: "seven_day".into(),
                used: 0.07,
                resets_in: None
            }
        );
    }

    #[test]
    fn answers_and_errors() {
        assert_eq!(answer(&json!({"method": "configWarning"}), 2), None);
        assert_eq!(answer(&json!({"id": 1, "result": {}}), 2), None);
        assert_eq!(
            answer(
                &json!({"id": 2, "error": {"code": -32600, "message": "codex account authentication required to read rate limits"}}),
                2
            ),
            Some(Err(
                "Codex: codex account authentication required to read rate limits".into()
            ))
        );
    }

    /// A `model/list` answer in Codex 0.166's shape (its `ModelListResponse`), models and tiers
    /// as its catalog lists them: every model its picker shows, its efforts, and its speeds, Fast
    /// as ours, Flex left out, a tier we do not name kept as Codex says it.
    #[test]
    fn a_chatgpt_accounts_models_and_their_speeds() {
        let listed = json!({"data": [
            {"id": "gpt-6-astra", "model": "gpt-6-astra", "displayName": "GPT-6-Astra",
             "description": "Frontier intelligence for the most demanding work.",
             "hidden": false, "isDefault": true,
             "supportedReasoningEfforts": [{"reasoningEffort": "low", "description": ""},
                {"reasoningEffort": "high", "description": ""}],
             "defaultReasoningEffort": "high", "additionalSpeedTiers": ["fast"],
             "serviceTiers": [
                {"id": "priority", "name": "Fast", "description": "2x speed, increased usage"},
                {"id": "ultrafast", "name": "Ultrafast", "description": "Even faster"}],
             "defaultServiceTier": null},
            {"id": "gpt-6-luna", "model": "gpt-6-luna", "displayName": "GPT-6-Luna",
             "description": "", "hidden": false, "supportedReasoningEfforts": [],
             "additionalSpeedTiers": ["fast"], "defaultServiceTier": "priority"},
            {"id": "gpt-daybreak", "model": "gpt-daybreak", "displayName": "Daybreak",
             "hidden": true, "supportedReasoningEfforts": [], "serviceTiers": []},
            {"id": "gpt-5.5", "model": "gpt-5.5", "displayName": "GPT-5.5", "hidden": false,
             "supportedReasoningEfforts": [], "serviceTiers": [
                {"id": "flex", "name": "Flex", "description": ""},
                {"id": "turbo", "name": "Turbo", "description": ""}]}
        ], "nextCursor": null});
        let models = read_models(&listed);
        let seen: Vec<(&str, &str, Vec<&str>, Vec<&str>)> = models
            .iter()
            .map(|m| {
                let efforts = m.efforts.iter().map(String::as_str).collect();
                let speeds = m.speeds.iter().map(|s| s.id.as_str()).collect();
                (m.id.as_str(), m.name.as_str(), efforts, speeds)
            })
            .collect();
        assert_eq!(
            seen,
            [
                (
                    "gpt-6-astra",
                    "GPT-6-Astra",
                    vec!["low", "high"],
                    vec!["fast", "ultrafast"]
                ),
                ("gpt-6-luna", "GPT-6-Luna", vec![], vec!["fast"]),
                ("gpt-5.5", "GPT-5.5", vec![], vec!["turbo"]),
            ]
        );
        assert_eq!(models[0].speeds[0].about, "2x speed, increased usage");
        assert_eq!(
            models[0].about, "Frontier intelligence for the most demanding work.",
            "what Codex's own list says of the model"
        );
        assert_eq!(models[1].about, "", "nothing said: nothing kept");
        assert_eq!(
            models[0].default_effort.as_deref(),
            Some("high"),
            "the effort Codex runs it at when none is asked"
        );
        assert_eq!(models[1].default_effort, None);
    }

    /// Recorded from Codex 0.166 (`account/read`, no model call), the email and the account id
    /// replaced.
    #[test]
    fn a_chatgpt_account_says_who_it_is_and_a_key_does_not() {
        let recorded = json!({"account": {"type": "chatgpt", "email": "someone@example.com",
            "planType": "promax", "workspaceName": null}, "requiresOpenaiAuth": true,
            "workspaceRouting": {"chatgptAccountId": "00000000-0000-0000-0000-000000000000",
            "backendOrigin": "https://chatgpt.com", "accountRoutingOverride": "NO_CONSTRAINT"}});
        assert_eq!(
            read_identity(&recorded).as_deref(),
            Some("someone@example.com")
        );
        let workspace = json!({"account": {"type": "chatgpt", "email": null,
            "planType": "team", "workspaceName": "Atelier"}});
        assert_eq!(read_identity(&workspace).as_deref(), Some("Atelier"));
        let key = json!({"account": {"type": "apiKey"}, "requiresOpenaiAuth": true});
        assert_eq!(read_identity(&key), None);
        assert_eq!(read_identity(&json!({"account": null})), None);
    }
}
