//! What Pi offers, read when the user adds it or asks again (never at startup: it starts Pi):
//! its models (`get_available_models`: only those whose provider has its credentials, so none
//! means a sign-in), their thinking levels, and the one a new session runs on (`get_state`).
//! In a session of no file, offline (Pi then renews no sign-in it would lose when ended): no
//! prompt is sent, no model is called.

use std::process::Stdio;
use std::time::Duration;

use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, Lines};
use tokio::process::{ChildStdin, ChildStdout};

use crate::acp::{AcpConfig, AgentFacts, AgentModel, ReadFailure};
use crate::cli::process::{Errors, fatal};
use crate::cli::steady;
use crate::platform;

/// How long Pi may take to answer: it loads its extensions and its providers first.
const WAIT: Duration = Duration::from_secs(30);

/// Pi's thinking levels, in its order; the last two only where a model's map names them.
const LEVELS: [&str; 7] = ["off", "minimal", "low", "medium", "high", "xhigh", "max"];

/// A model's thinking levels: none unless it reasons; a level its map sets to null is not
/// offered, and `xhigh` and `max` only where its map names them.
pub(crate) fn levels(model: &Value) -> Vec<String> {
    if model["reasoning"] != true {
        return Vec::new();
    }
    let map = &model["thinkingLevelMap"];
    LEVELS
        .iter()
        .filter(|l| match map.get(**l) {
            Some(v) => !v.is_null(),
            None => !matches!(**l, "xhigh" | "max"),
        })
        // Owned: the facts keep them.
        .map(|l| l.to_string())
        .collect()
}

/// A model of Pi's list as a1pa names it: its provider, then its id.
fn id_of(model: &Value) -> Option<String> {
    let provider = model["provider"].as_str()?;
    let id = model["id"].as_str()?;
    Some(format!("{provider}/{id}"))
}

/// Reads what Pi offers.
pub async fn read_pi(agent: &AcpConfig) -> Result<AgentFacts, ReadFailure> {
    let said = |e: std::io::Error| ReadFailure::Said(e.to_string());
    let Some(bin) = agent.program() else {
        return Err(ReadFailure::Missing);
    };
    let cwd = steady("pi").await.map_err(said)?;
    let mut cmd = platform::command(&bin);
    cmd.args(["--mode", "rpc", "--no-session", "--offline"])
        .args(&agent.args)
        .envs(agent.env.iter().map(|(k, v)| (k, v)))
        .current_dir(&cwd)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = cmd.spawn().map_err(said)?;
    platform::guard(&child);
    let (Some(mut stdin), Some(stdout), Some(stderr)) =
        (child.stdin.take(), child.stdout.take(), child.stderr.take())
    else {
        platform::kill(&mut child).await;
        return Err(ReadFailure::Silent);
    };
    let errors = Errors::read(stderr);
    let read = async {
        let mut out = BufReader::new(stdout).lines();
        send(
            &mut stdin,
            &json!({"id": "models", "type": "get_available_models"}),
        )
        .await?;
        let listed = answer(&mut out, "models").await?;
        send(&mut stdin, &json!({"id": "state", "type": "get_state"})).await?;
        let state = answer(&mut out, "state").await?;
        // Borrowed views, gathered once per read.
        let models: Vec<&Value> = listed["models"].as_array().into_iter().flatten().collect();
        if models.is_empty() {
            return Err(ReadFailure::SignIn(
                "No model of Pi's has its credentials set up.".into(),
            ));
        }
        let images = models.iter().any(|m| {
            m["input"]
                .as_array()
                .is_some_and(|i| i.iter().any(|x| x == "image"))
        });
        let list: Vec<AgentModel> = models
            .iter()
            .filter_map(|m| {
                let id = id_of(m)?;
                Some(AgentModel {
                    // Owned: the facts keep them.
                    name: m["name"]
                        .as_str()
                        .map_or_else(|| id.clone(), str::to_string),
                    efforts: levels(m),
                    id,
                })
            })
            .collect();
        Ok(AgentFacts {
            plan: None,
            current: id_of(&state["model"]).filter(|c| list.iter().any(|m| m.id == *c)),
            models: list,
            profiles: Vec::new(),
            profile: None,
            images,
            sessions: true,
        })
    };
    let got = tokio::time::timeout(WAIT, read).await;
    // A look leaves nothing behind it (AGENTS.md §8): all it started ends with it.
    platform::stop(&mut child).await;
    let errors = errors.take();
    match got {
        Ok(Ok(facts)) => Ok(facts),
        Ok(Err(ReadFailure::Silent)) | Err(_) => match fatal(&errors) {
            "" => Err(ReadFailure::Silent),
            line => Err(ReadFailure::Said(line.to_string())),
        },
        Ok(Err(failure)) => Err(failure),
    }
}

/// Writes `msg` as a line of Pi's input.
pub(super) async fn send(stdin: &mut ChildStdin, msg: &Value) -> Result<(), ReadFailure> {
    // The line built once, with its end, for one write.
    let line = format!("{msg}\n");
    let wrote = async {
        stdin.write_all(line.as_bytes()).await?;
        stdin.flush().await
    };
    wrote.await.map_err(|e| ReadFailure::Said(e.to_string()))
}

/// The data of command `id`'s response, skipping what comes before it (events, lines that are
/// not JSON); its error, in Pi's words.
async fn answer(out: &mut Lines<BufReader<ChildStdout>>, id: &str) -> Result<Value, ReadFailure> {
    while let Some(line) = out
        .next_line()
        .await
        .map_err(|e| ReadFailure::Said(e.to_string()))?
    {
        let Ok(mut msg) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        if msg["type"] != "response" || msg["id"] != id {
            continue;
        }
        if msg["success"] != true {
            // Owned: Pi's words outlive its line.
            let why = msg["error"].as_str().unwrap_or_default().to_string();
            return Err(if why.is_empty() {
                ReadFailure::Silent
            } else {
                ReadFailure::Said(why)
            });
        }
        return Ok(msg["data"].take());
    }
    Err(ReadFailure::Silent)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A model that reasons offers Pi's levels, less those its map refuses, `xhigh` and `max`
    /// only when named; one that does not reason offers none.
    #[test]
    fn a_models_levels_follow_its_map() {
        let plain = json!({"reasoning": true});
        assert_eq!(levels(&plain), ["off", "minimal", "low", "medium", "high"]);
        let mapped = json!({"reasoning": true,
            "thinkingLevelMap": {"minimal": null, "xhigh": "xhigh", "max": null}});
        assert_eq!(levels(&mapped), ["off", "low", "medium", "high", "xhigh"]);
        assert!(levels(&json!({"reasoning": false})).is_empty());
    }
}
