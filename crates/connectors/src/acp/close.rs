//! Bounded acknowledgement of a negotiated v1 session close. The call's result already stands;
//! shutdown errors only decide when its process can be released.

use std::time::Duration;

use serde_json::Value;
use tokio::io::{AsyncBufRead, Lines};

pub(super) const WAIT: Duration = Duration::from_secs(1);

/// Reads only the close acknowledgement: late prompt replies cannot start another prompt.
pub(super) async fn wait<R: AsyncBufRead + Unpin>(lines: &mut Lines<R>, id: u64) {
    let read = async {
        while let Ok(Some(line)) = lines.next_line().await {
            // Owned protocol value: one bounded-lifetime line, dropped before reading the next.
            let Ok(msg) = serde_json::from_str::<Value>(&line) else {
                continue;
            };
            if msg.get("method").is_some() || msg["id"].as_u64() != Some(id) {
                continue;
            }
            if msg["error"]["code"].as_i64() == Some(-32002)
                || msg["result"].as_object().is_some_and(|o| o.is_empty())
            {
                return;
            }
            // Error text can quote the conversation; keep only its occurrence above trace.
            tracing::debug!("acp: the session close was not acknowledged");
            return;
        }
    };
    if tokio::time::timeout(WAIT, read).await.is_err() {
        tracing::debug!("acp: the session close timed out");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

    #[tokio::test(start_paused = true)]
    async fn closing_accepts_empty_and_already_gone_and_does_not_wait_on_other_lines() {
        for response in [
            serde_json::json!({"id": 7, "result": {}}),
            serde_json::json!({"id": 7, "error": {"code": -32002}}),
        ] {
            let (read, mut write) = tokio::io::duplex(1024);
            let mut lines = BufReader::new(read).lines();
            write
                .write_all(b"{\"id\":6,\"result\":{}}\n")
                .await
                .unwrap();
            write
                .write_all(format!("{response}\n").as_bytes())
                .await
                .unwrap();
            let started = tokio::time::Instant::now();
            wait(&mut lines, 7).await;
            assert_eq!(started.elapsed(), Duration::ZERO);
        }
        let (read, _write) = tokio::io::duplex(64);
        let started = tokio::time::Instant::now();
        wait(&mut BufReader::new(read).lines(), 7).await;
        assert_eq!(
            started.elapsed(),
            WAIT,
            "a silent close has a fixed deadline"
        );
    }
}
