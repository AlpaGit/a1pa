//! Pi, driven through its own RPC mode (`pi --mode rpc`: one JSON object per line on its stdio,
//! docs/CONNECTORS.md §1.4): the user's own install, signed in its own way, with its own tools.
//!
//! Pi asks nobody before a tool runs and takes no system prompt of a client's on the wire: a
//! small extension of a1pa's (`extension`), loaded with `--extension`, gives it our system prompt,
//! asks before what the conversation's mode does not let go (the answer is a1pa's, `ask`), and
//! offers our memory's tools from the local MCP server. Each call is a process: a session of no
//! file with Smart-Compact on; off, the conversation's own session file, gone on with.

mod extension;
mod read;
mod run;

use std::sync::Arc;

use alpaa_core::{Ask, BoxFuture, CacheCaps, Caps, End, Event, ImageCaps, Mode, Provider, Stop};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender};
use tokio_util::sync::CancellationToken;

pub use read::read_pi;

use crate::acp::{AcpConfig, CONTEXT, JOBS, MODES, TTL_MS};

/// Pi, as the user set it up (its program, arguments and variables: the same settings as an
/// agent of the Agent Client Protocol).
pub struct PiAgent {
    config: Arc<AcpConfig>,
}

impl PiAgent {
    pub fn new(config: AcpConfig) -> PiAgent {
        PiAgent {
            config: Arc::new(config),
        }
    }
}

impl Provider for PiAgent {
    fn caps(&self, _model: &str) -> Caps {
        Caps {
            vision: self.config.images,
            // Our memory's tools, through the extension.
            tools: true,
            reasoning: false,
            context: CONTEXT,
            cache: CacheCaps {
                explicit: false,
                marks: 0,
                lookback: 0,
                ttl_ms: TTL_MS,
            },
            concurrency: JOBS,
            images: ImageCaps::ANY,
            pdf_bytes: 0,
        }
    }

    fn modes(&self, _model: &str) -> &'static [Mode] {
        &MODES
    }

    // Smart-Compact off: the conversation's own session file, gone on with.
    fn sessions(&self) -> bool {
        true
    }

    fn call(
        &self,
        ask: Ask,
        events: UnboundedSender<Event>,
        mut inbox: UnboundedReceiver<alpaa_core::Input>,
        stop: CancellationToken,
    ) -> BoxFuture<'static, End> {
        // Shared: the call outlives this borrow.
        let config = Arc::clone(&self.config);
        Box::pin(async move {
            let mut end = run::turn(&config, &ask, &events, &mut inbox, &stop).await;
            if stop.is_cancelled() && end.stop != Some(Stop::Lost) {
                let left = std::mem::take(&mut end.left);
                end = End::failed(Stop::Lost, "Stopped.");
                end.left = left;
            }
            end
        })
    }
}

/// The protocol's word for what a tool of Pi's own does (`kind`, which each interface's summary
/// of a turn reads, and which the mode answers by): its built-in tools by their names, any other
/// tool as an other.
pub(crate) fn kind_of(tool: &str) -> &'static str {
    match tool {
        "read" => "read",
        "grep" | "find" | "ls" => "search",
        "edit" | "write" => "edit",
        "bash" => "execute",
        _ => "other",
    }
}

/// A model of Pi's as the settings name it: its provider and its id (`anthropic/claude-sonnet`),
/// split back at the first `/`, since an id may hold more.
pub(crate) fn split_model(model: &str) -> Option<(&str, &str)> {
    model
        .split_once('/')
        .filter(|(p, m)| !p.is_empty() && !m.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_model_keeps_the_slashes_of_its_id() {
        assert_eq!(
            split_model("openrouter/qwen/qwen3"),
            Some(("openrouter", "qwen/qwen3"))
        );
        assert_eq!(split_model("default"), None);
        assert_eq!(kind_of("grep"), "search");
        assert_eq!(kind_of("my_tool"), "other");
    }
}
