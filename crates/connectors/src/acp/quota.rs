//! A Google account's plan windows, as agy tells them without a model call: its own `/usage`
//! command in print mode, in a1pa's Gemini folder (`agy --gemini-dir <dir> -p /usage
//! --output-format json`, agy 1.5.17, read 2026-11-25; it runs no turn and spends nothing). Its
//! plan meters each group of models apart (Gemini's, then Claude's and GPT's), each over five
//! hours and a week: what is left of each window and when it resets. One read at a time per
//! account, whoever asks (`cli::plan`).

use std::path::PathBuf;
use std::process::Stdio;
use std::time::Duration;

use alpaa_core::Event;
use serde_json::Value;
use tokio::io::AsyncReadExt;

use super::AcpConfig;
use crate::ConnectorError;
use crate::cli::plan::PlanLimits;
use crate::cli::process::{Errors, fatal};
use crate::cli::steady;
use crate::cli::windows_of;
use crate::platform;

/// How long agy may take to tell its usage: it starts, then asks Google.
const WAIT: Duration = Duration::from_secs(30);

/// The most of its answer read: it tells its usage in a few KiB.
const CAP: u64 = 256 * 1024;

/// How long agy may take to exit, and its error output to end, once it said all.
const EXIT: Duration = Duration::from_secs(3);

/// The groups of models agy's plan meters apart, by the key its buckets name them with
/// (`gemini-5h`, `3p-weekly`): Gemini's own models, and the other makers' (Claude's, GPT's).
pub const QUOTA_GROUPS: [&str; 2] = ["gemini", "3p"];

/// The group of model `model` (an id agy offers: `gemini-4-neon` and the Orchestrators,
/// `gemini-pro-orchestrator-neon`; `claude-opus-5-5`, `gpt-oss-120b-medium`) in agy's plan. None:
/// a model of no known group (`default`, a maker agy did not offer yet): no group's window binds
/// it.
pub fn quota_group(model: &str) -> Option<&'static str> {
    if model.starts_with("gemini-") {
        Some(QUOTA_GROUPS[0])
    } else if model.starts_with("claude-") || model.starts_with("gpt-") {
        Some(QUOTA_GROUPS[1])
    } else {
        None
    }
}

/// Account `agent`'s windows, read now or by the read under way; None: not a Google account, or
/// read within `every` already.
pub async fn read_quota(agent: &AcpConfig, every: Duration) -> Option<Result<PlanLimits, String>> {
    let agy = agent.antigravity.as_ref()?;
    let Some(bin) = agent.program() else {
        // Owned: the words of a failed read, for the log, once.
        return Some(Err(ConnectorError::Missing("Antigravity").to_string()));
    };
    // Owned: the read runs on a task of its own, which whoever asks meanwhile joins; the
    // account's settings stay the caller's.
    let read = read(bin, agy.dir.clone(), agent.env.clone());
    windows_of(&agy.dir).read(read, every).await
}

/// agy's `/usage`, run once: its windows.
async fn read(
    bin: PathBuf,
    dir: PathBuf,
    env: Vec<(String, String)>,
) -> Result<PlanLimits, String> {
    // Owned, as each failure's words below: they outlive the read, for the log, once.
    let cwd = steady("acp").await.map_err(|e| e.to_string())?;
    let mut cmd = platform::command(&bin);
    // Passed as they are, never through a shell: `/usage` stays a command, not a path.
    cmd.arg("--gemini-dir")
        .arg(&dir)
        .args(["-p", "/usage", "--output-format", "json"])
        .envs(env)
        .current_dir(&cwd)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = cmd.spawn().map_err(|e| e.to_string())?;
    platform::guard(&child);
    let (Some(out), Some(err)) = (child.stdout.take(), child.stderr.take()) else {
        platform::kill(&mut child).await;
        return Err("agy started without its pipes".into());
    };
    let mut errors = Errors::read(err);
    // Grown to the answer's size, `CAP` at most: read once per read.
    let mut said = Vec::with_capacity(8 * 1024);
    let got = tokio::time::timeout(WAIT, out.take(CAP).read_to_end(&mut said)).await;
    // Its exit code, once it said all (`no_quota`).
    let code = match &got {
        Ok(Ok(_)) => tokio::time::timeout(EXIT, child.wait())
            .await
            .ok()
            .and_then(Result::ok)
            .and_then(|s| s.code()),
        _ => None,
    };
    // A look leaves nothing behind, whatever it did.
    platform::stop(&mut child).await;
    errors.ended(EXIT).await;
    let errors = errors.take();
    match got {
        Err(_) => return Err(format!("agy told no usage in {} s", WAIT.as_secs())),
        Ok(Err(e)) => return Err(e.to_string()),
        Ok(Ok(_)) => {}
    }
    if code == Some(2) && no_quota(&said, &errors) {
        return Ok(PlanLimits::default());
    }
    let Some(answer) = answer(&said) else {
        // Owned: its own words, else ours.
        return Err(match fatal(&errors) {
            "" => "agy told its usage in no form a1pa reads".to_string(),
            words => words.to_string(),
        });
    };
    Ok(PlanLimits {
        windows: windows(&answer, chrono::Utc::now().timestamp())?,
        ..PlanLimits::default()
    })
}

/// Whether agy said its sign-in has no plan quota to tell: a Gemini API key's (agy 1.5.17
/// explains it, pointing to the key's usage in AI Studio, and exits with code 2). No window then,
/// and no failed read either.
fn no_quota(said: &[u8], errors: &str) -> bool {
    // Lowered copies of a few lines, once per such read.
    let key = |t: &str| t.to_ascii_lowercase().contains("api key");
    key(&String::from_utf8_lossy(said)) || key(errors)
}

/// The JSON object agy answered with: its whole output, else its last line that is one (a
/// notice of its own may come first).
fn answer(said: &[u8]) -> Option<Value> {
    serde_json::from_slice(said).ok().or_else(|| {
        said.split(|&b| b == b'\n')
            .rev()
            .filter(|l| l.trim_ascii_start().starts_with(b"{"))
            .find_map(|l| serde_json::from_slice(l).ok())
    })
}

/// The windows agy's `/usage` answer tells, as of `now` (seconds since the epoch): each bucket of
/// each group, named by its length and its group (`five_hour_gemini`, `seven_day_3p`: the group
/// is its id without its length, `gemini-5h`, `3p-weekly`), used as the share it has not left.
/// One turned off, or that tells no share, says nothing; a reset that is not ahead (agy says
/// 1970 for a window not begun) is none known.
pub(crate) fn windows(answer: &Value, now: i64) -> Result<Vec<Event>, String> {
    if answer["status"] != "SUCCESS" {
        // Owned: its words for the log.
        return Err(answer["response"]
            .as_str()
            .or(answer["status"].as_str())
            .unwrap_or("agy did not tell its usage")
            .to_string());
    }
    let command = &answer["command"];
    // Anything but its command's answer (a turn of the model's) tells no window.
    if command["name"] != "usage" {
        // Owned: as the words above.
        return Err("agy did not run its usage command".into());
    }
    let buckets = command["data"]["groups"]
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|g| g["buckets"].as_array().into_iter().flatten());
    // Allocated: the windows a read tells, a handful, handed on whole (`PlanLimits`).
    Ok(buckets.filter_map(|b| window(b, now)).collect())
}

fn window(bucket: &Value, now: i64) -> Option<Event> {
    if bucket["disabled"] == true {
        return None;
    }
    let left = bucket["remaining_fraction"].as_f64()?;
    let length = match bucket["window"].as_str()? {
        "5h" => "five_hour",
        "weekly" => "seven_day",
        _ => return None,
    };
    let (group, _) = bucket["id"].as_str()?.rsplit_once('-')?;
    if group.is_empty() || !group.bytes().all(|b| b.is_ascii_alphanumeric()) {
        return None;
    }
    let resets_in = bucket["reset_time"]
        .as_str()
        .and_then(|t| chrono::DateTime::parse_from_rfc3339(t).ok())
        .map(|t| t.timestamp())
        .filter(|&at| at > now)
        .and_then(|at| u64::try_from(at - now).ok());
    Some(Event::Window {
        // Allocated: the window's name, a few bytes, once per read.
        name: format!("{length}_{group}"),
        used: (1.0 - left).clamp(0.0, 1.0) as f32,
        resets_in,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What agy 1.5.17 answered on 2026-11-25 (its descriptions shortened, and a bucket turned
    /// off added), as the fake agy answers too.
    const ANSWER: &str = include_str!("../../tests/fake_cli/agy_usage.json");

    #[test]
    fn each_group_tells_its_five_hours_and_its_week() {
        // 2026-11-25T14:00:00Z.
        let now = 1_795_615_200;
        let answer: Value = serde_json::from_str(ANSWER).unwrap();
        let told: Vec<(String, f32, Option<u64>)> = windows(&answer, now)
            .unwrap()
            .into_iter()
            .map(|w| match w {
                Event::Window {
                    name,
                    used,
                    resets_in,
                } => (name, (used * 1000.0).round() / 1000.0, resets_in),
                other => panic!("{other:?}"),
            })
            .collect();
        assert_eq!(
            told,
            [
                ("seven_day_gemini".to_string(), 0.01, Some(598_663)),
                ("five_hour_gemini".to_string(), 0.031, Some(11_863)),
                // Not begun: no reset known.
                ("seven_day_3p".to_string(), 0.0, None),
                ("five_hour_3p".to_string(), 0.0, None),
            ]
        );
        // A turn of the model's is no usage told.
        let turn = serde_json::json!({"status": "SUCCESS", "response": "Hi", "num_turns": 1});
        assert!(windows(&turn, now).is_err());
    }
}
