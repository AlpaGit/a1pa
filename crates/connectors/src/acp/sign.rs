//! A sign-in by the protocol itself, for an agent with no sign-in command of its own (one a1pa
//! fetched or starts from the registry): `initialize`, then `authenticate` by the first way the
//! agent offers (an agent lists its usual one first). The agent opens the browser itself, or
//! writes the address for a person, on its output or its error output: the first one is opened
//! in the user's browser, once. Done when the agent answers; a stop (a second click, which
//! starts it anew) ends it at once.

use std::process::Stdio;
use std::time::Duration;

use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio_util::sync::CancellationToken;

use super::AcpConfig;
use super::read::{ReadFailure, VERSION, answer, send};
use crate::cli::process::fatal;
use crate::cli::steady;
use crate::platform;

/// How long a sign-in may take: the user signs in, in the browser.
const SIGN_IN_WAIT: Duration = Duration::from_secs(15 * 60);

/// How many of its last error lines are kept, for why it ended.
const KEPT: usize = 40;

/// The first web address of `line`, without the punctuation a sentence puts around it.
pub(crate) fn address(line: &str) -> Option<&str> {
    let at = line.find("https://")?;
    let word = line[at..].split_whitespace().next()?;
    let word = word.trim_end_matches(['.', ',', ';', ':', ')', ']', '>', '"', '\'']);
    (word.len() > "https://".len()).then_some(word)
}

/// Signs the user in to `agent` by the protocol; `open` takes the address it gives, once.
pub async fn sign_in(
    agent: &AcpConfig,
    open: impl Fn(&str),
    stop: CancellationToken,
) -> Result<(), ReadFailure> {
    let said = |e: std::io::Error| ReadFailure::Said(e.to_string());
    let Some(bin) = agent.program() else {
        return Err(ReadFailure::Missing);
    };
    let cwd = steady("acp").await.map_err(said)?;
    let mut cmd = platform::command(&bin);
    cmd.args(&agent.args)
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
    // Its error output read on its own: the addresses it gives come here, its last lines kept.
    let (urls, mut addresses) = tokio::sync::mpsc::unbounded_channel::<String>();
    let reading = tokio::spawn(async move {
        let mut lines = BufReader::new(stderr).lines();
        // Allocated: the last lines, bounded, for why it ended.
        let mut last: Vec<String> = Vec::new();
        while let Ok(Some(line)) = lines.next_line().await {
            if let Some(url) = address(&line) {
                let _ = urls.send(url.to_string());
            }
            if last.len() == KEPT {
                last.remove(0);
            }
            last.push(line);
        }
        last.join("\n")
    });
    let init = json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {
        "protocolVersion": VERSION,
        "clientCapabilities": {"fs": {"readTextFile": false, "writeTextFile": false}, "terminal": false},
        "clientInfo": {"name": "a1pa", "title": "a1pa", "version": env!("CARGO_PKG_VERSION")},
    }});
    let mut opened = false;
    let mut open_once = |url: &str| {
        if !opened {
            opened = true;
            open(url);
        }
    };
    let run = async {
        let mut out = BufReader::new(stdout).lines();
        send(&mut stdin, &init).await.map_err(said)?;
        let Some(result) = answer(&mut out, 1).await? else {
            return Err(ReadFailure::Silent);
        };
        let Some(method) = result["authMethods"][0]["id"].as_str() else {
            // Nothing to sign in by: what it needs comes otherwise (a key in its variables).
            return Ok(());
        };
        let auth = json!({"jsonrpc": "2.0", "id": 2, "method": "authenticate",
            "params": {"methodId": method}});
        send(&mut stdin, &auth).await.map_err(said)?;
        loop {
            tokio::select! {
                line = out.next_line() => {
                    let Some(line) = line.map_err(said)? else {
                        return Err(ReadFailure::Silent);
                    };
                    let Ok(mut msg) = serde_json::from_str::<Value>(&line) else {
                        if let Some(url) = address(&line) {
                            open_once(url);
                        }
                        continue;
                    };
                    if msg["id"].as_u64() != Some(2) || msg.get("method").is_some() {
                        continue;
                    }
                    return match msg.get_mut("error").map(Value::take) {
                        Some(e) => match e["message"].as_str().filter(|m| !m.trim().is_empty()) {
                            // Owned: the agent's words outlive its line.
                            Some(why) => Err(ReadFailure::Said(why.to_string())),
                            None => Err(ReadFailure::Silent),
                        },
                        None => Ok(()),
                    };
                }
                Some(url) = addresses.recv() => open_once(&url),
            }
        }
    };
    let got = tokio::select! {
        got = tokio::time::timeout(SIGN_IN_WAIT, run) => Some(got),
        _ = stop.cancelled() => None,
    };
    platform::kill(&mut child).await;
    let errors = reading.await.unwrap_or_default();
    match got {
        // Stopped: another sign-in takes over, which says how it goes.
        None => Ok(()),
        Some(Ok(Err(ReadFailure::Silent)) | Err(_)) => match fatal(&errors) {
            "" => Err(ReadFailure::Silent),
            line => Err(ReadFailure::Said(line.to_string())),
        },
        Some(Ok(other)) => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_is_taken_without_its_punctuation() {
        assert_eq!(
            address("Open (https://accounts.google.com/o/oauth2?x=1). Then"),
            Some("https://accounts.google.com/o/oauth2?x=1")
        );
        assert_eq!(address("Visit https:// now"), None);
        assert_eq!(address("no address"), None);
    }
}
