//! A call straight to a model through the account's connector, with no memory and no tools: the
//! full-history baseline and the judge. A passing failure (an outage, a usage limit) is tried
//! again after a wait, as a1pa's own calls are; what only the user can mend ends the run.

use std::sync::Arc;
use std::time::{Duration, Instant};

use alpaa_core::{Ask, Block, Event, Kind, Pick, Provider, Stop};
use serde::Serialize;
use tokio::sync::mpsc::unbounded_channel;
use tokio_util::sync::CancellationToken;

/// The system prompt of a call that has none of its own (the official code sends none).
pub const SYSTEM: &str = "You are a helpful assistant.";

/// How a direct call went.
#[derive(Debug, Default, Serialize)]
pub struct Direct {
    pub text: String,
    pub ok: bool,
    /// Tries, the last included.
    pub tries: u32,
    /// Why each failed try failed.
    pub failures: Vec<String>,
    /// Time spent waiting between tries.
    pub waited_ms: u64,
    pub ms: u64,
}

/// Waits after a usage limit when the provider says nothing of its reset.
const LIMIT_WAIT: Duration = Duration::from_secs(600);
/// Tries at most for passing failures (outages, unknown ones).
const TRIES: u32 = 12;
/// How long a call may take, usage limits waited out included.
const LONGEST: Duration = Duration::from_secs(12 * 3600);

pub async fn ask(provider: &Arc<dyn Provider>, pick: &Pick, text: &str) -> Direct {
    let started = Instant::now();
    let mut out = Direct::default();
    loop {
        out.tries += 1;
        let (tx, mut rx) = unbounded_channel();
        let (_inbox_tx, inbox) = unbounded_channel();
        let ask = Ask {
            // Cloned: each try owns its ask (a pick of a few words).
            pick: pick.clone(),
            // Allocated per try: the ask owns its system prompt, a short line.
            system: Arc::from(SYSTEM),
            // Copied per try: the ask owns its blocks (the prompt, up to 530 KB, copied once a try,
            // a cost next to the call's).
            blocks: vec![Block::new(text, false)],
            imgs: Vec::new(),
            tools: None,
            foreground: true,
        };
        let end = provider
            .call(ask, tx, inbox, CancellationToken::new())
            .await;
        // Allocated: the replies the call logged, a few.
        let (mut replies, mut resets) = (Vec::new(), None::<u64>);
        while let Ok(e) = rx.try_recv() {
            match e {
                Event::Entry {
                    kind: Kind::Agent,
                    text,
                } => replies.push(text),
                Event::Window {
                    used, resets_in, ..
                } if used >= 0.999 => resets = resets.max(resets_in),
                _ => {}
            }
        }
        if end.ok {
            out.ok = true;
            out.text = if end.text.trim().is_empty() {
                replies.join("\n\n")
            } else {
                end.text
            };
            break;
        }
        let stop = end.stop.unwrap_or(Stop::Unknown);
        // Allocated: why this try failed, kept with the results.
        out.failures.push(format!("{stop:?}: {}", end.text));
        let wait = match stop {
            Stop::Limit => resets
                .map(|s| Duration::from_secs(s + 30))
                .unwrap_or(LIMIT_WAIT),
            Stop::Down | Stop::Unknown | Stop::Lost if out.tries < TRIES => {
                Duration::from_secs(30 * u64::from(out.tries.min(10)))
            }
            // A refusal, a cut, or what only the user mends: no answer (its words are in
            // `failures`).
            _ => break,
        };
        if started.elapsed() + wait > LONGEST {
            break;
        }
        println!(
            "  direct call on {}: {stop:?}, again in {} s",
            pick.model,
            wait.as_secs()
        );
        out.waited_ms += wait.as_millis() as u64;
        tokio::time::sleep(wait).await;
    }
    out.ms = started.elapsed().as_millis() as u64;
    out
}

/// The official judge's reading of its answer.
pub fn label(answer: &str) -> bool {
    answer.to_lowercase().contains("yes")
}
