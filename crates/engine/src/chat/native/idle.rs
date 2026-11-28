//! Claude Code's session compacted while the user is away (Smart-Compact off only, docs/MEMORY.md
//! §9 bis): a session whose context is large is summarized by Claude Code's own `/compact`
//! shortly before the prompt cache of its last call expires, so the user's next message, after
//! the pause, does not pay to write the whole context into the cache again. Never twice for one
//! turn, never while a turn runs or waits, never in a conversation snoozed or put away, never
//! shown as a message of the user's: the journal gets nothing.

use std::collections::HashMap;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use alpaa_core::{Ask, Block, Native, Pick};
use parking_lot::Mutex;
use tokio_util::sync::CancellationToken;

use super::Off;
use crate::Inner;
use crate::config::ConnectorKind;
use crate::tools::MemoryTools;

/// The context a session must hold for its compaction to be worth a call, in tokens.
const MIN_TOKENS: u64 = 100_000;

/// How long Claude Code's prompt cache keeps a session on an account.
const TTL: Duration = Duration::from_secs(60 * 60);

/// How long before the cache expires the compaction runs.
const LEAD: Duration = Duration::from_secs(2 * 60);

/// The compactions waiting, by conversation: a new turn, or a new arming, stops the one before.
fn armed() -> &'static Mutex<HashMap<String, tokio::task::AbortHandle>> {
    static ARMED: OnceLock<Mutex<HashMap<String, tokio::task::AbortHandle>>> = OnceLock::new();
    ARMED.get_or_init(Mutex::default)
}

/// Stops conversation `id`'s waiting compaction (a turn starts).
pub(crate) fn disarm(id: &str) {
    if let Some(task) = armed().lock().remove(id) {
        task.abort();
    }
}

/// After a turn that went on with conversation `id`'s session on connector `connector` (Smart-
/// Compact off), its last call's context `tokens` long: Claude Code's `/compact` waits for the
/// cache to near its end, when the session is large enough.
pub(crate) fn arm(inner: &Arc<Inner>, id: &str, pick: &Pick, tokens: u64) {
    disarm(id);
    let claude = inner
        .config
        .read()
        .connector(&pick.connector)
        .is_some_and(|c| c.kind == ConnectorKind::AnthropicAccount);
    if !claude || tokens < MIN_TOKENS {
        return;
    }
    let held = inner
        .convs
        .lock()
        .get(id)
        .and_then(|m| m.smart.session.clone());
    let Some(session) = held else {
        return;
    };
    let me = Arc::downgrade(inner);
    // Owned: the task keeps which conversation, and the pick its turn ran on.
    let (key, conv, pick) = (id.to_string(), id.to_string(), pick.clone());
    let task = inner.rt.spawn(async move {
        tokio::time::sleep(TTL.saturating_sub(LEAD)).await;
        armed().lock().remove(&conv);
        let Some(inner) = me.upgrade() else {
            return;
        };
        compact(&inner, &conv, &pick, &session).await;
    });
    armed().lock().insert(key, task.abort_handle());
}

/// Whether conversation `id` is as the turn left it: Smart-Compact still off, no turn running
/// or waiting, not snoozed nor put away, the same session holding the same messages.
fn still(inner: &Inner, id: &str, session: &crate::smart::Session) -> bool {
    if inner.compacts(id) || inner.began.lock().contains_key(id) {
        return false;
    }
    let convs = inner.convs.lock();
    let Some(m) = convs.get(id) else {
        return false;
    };
    m.snoozed.is_none() && !m.settled && m.smart.session.as_ref() == Some(session)
}

/// Runs `/compact` on the session, its output read and dropped (Claude Code keeps the summary in
/// its session; the conversation's journal holds nothing of it).
async fn compact(inner: &Arc<Inner>, id: &str, pick: &Pick, session: &crate::smart::Session) {
    if !still(inner, id, session) {
        return;
    }
    // As a turn's: the accounts' own sessions in their shared store first.
    inner.sessions_joined().await;
    let Some(chat) = inner.chat(id).await else {
        return;
    };
    let Some(provider) = inner.providers.read().get(&pick.connector).map(Arc::clone) else {
        return;
    };
    let offered = provider.modes(&pick.model);
    // Sent as the session's turns are (`native::ask`), so that it reads their cache: the same
    // system prompt, skills included, the same MCP server, the same plugin of a1pa's skills (an
    // account's coding agent), read and written off the async runtime.
    let coded = !offered.is_empty() && !session.folder.is_empty();
    let crate::skills::turn::ForTurn { judged, plugin } = inner.turn_skills(id, coded).await;
    let coding = (!offered.is_empty())
        .then(|| crate::coding::Coding::of(inner, id, pick, offered, plugin, None));
    let mcp = crate::mcp::url_for(inner, id);
    let lists = coding
        .as_ref()
        .and_then(|c| c.work.as_ref())
        .is_some_and(|w| w.skills().is_some());
    let reach = crate::skills::turn::Reach::of(lists, mcp.is_some());
    let system = super::session_system(inner, &judged, reach, provider.caps(&pick.model).context);
    let off = Arc::new(Off {
        native: Some(Native {
            // Cloned: the call resumes the session the conversation keeps.
            resume: Some(session.id.clone()),
            command: true,
        }),
        past: Vec::new(),
        told: Mutex::new(None),
        // Cloned: as the turn's own.
        connector: pick.connector.clone(),
        folder: session.folder.clone(),
    });
    let tools = Arc::new(MemoryTools {
        // Cloned: a memory is a shared handle.
        mem: chat.mem.clone(),
        mcp,
        coding,
        off: Some(Arc::clone(&off)),
        seen: false,
        // Cloned: a folder's path.
        files: inner.files.clone(),
        profile: None,
        goal: None,
        ours: None,
        web: false,
        thread: None,
    });
    let ask = Ask {
        // Cloned: the call owns its pick.
        pick: pick.clone(),
        system: system.into(),
        blocks: vec![Block::new("/compact", true)],
        imgs: Vec::new(),
        tools: Some(tools),
        foreground: false,
    };
    // Where its context goes: what a1pa sends, the session holding the rest.
    let mut spread = crate::context::of_ask(&ask, provider.caps(&pick.model).context, 0);
    spread.call = crate::context::Call::Summary;
    let mut counts = crate::context::Counts::default();
    let (events, mut drained) = tokio::sync::mpsc::unbounded_channel();
    let (_inbox, quiet) = tokio::sync::mpsc::unbounded_channel();
    let call = provider.call(ask, events, quiet, CancellationToken::new());
    tokio::pin!(call);
    // What it streams is dropped; what it spends is counted, as a summary of the conversation's.
    let end = loop {
        tokio::select! {
            Some(ev) = drained.recv() => {
                if let alpaa_core::Event::Usage(u) = ev {
                    counts.see(u);
                    let micros = inner.cost_at(pick, None, &u);
                    let about = crate::tally::About {
                        conversation: Some(id),
                        purpose: crate::tally::Purpose::Summary,
                    };
                    inner.count(pick, None, u, micros, about);
                }
            }
            end = &mut call => break end,
        }
    };
    inner.told_side(pick, crate::context::Weighed { id, spread }, counts);
    tracing::info!(
        "conversation {id}: its session compacted at rest ({})",
        if end.ok { "done" } else { "not done" }
    );
}

#[cfg(test)]
mod tests {
    use alpaa_core::{BoxFuture, End, Event, Provider};
    use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender};

    use super::*;
    use crate::config::{ConnectorConfig, Paths};
    use crate::smart::Session;

    /// What a call was asked: its first block and the session it resumes.
    type Asked = Vec<(String, Option<String>)>;

    /// A Claude account hearing each call.
    struct Heard(Arc<Mutex<Asked>>);

    impl Provider for Heard {
        fn caps(&self, model: &str) -> alpaa_core::Caps {
            crate::demo::DemoProvider {
                pace: Duration::from_millis(1),
            }
            .caps(model)
        }

        fn call(
            &self,
            ask: Ask,
            _events: UnboundedSender<Event>,
            _inbox: UnboundedReceiver<alpaa_core::Input>,
            _stop: CancellationToken,
        ) -> BoxFuture<'static, End> {
            let resume = ask
                .tools
                .as_ref()
                .and_then(|t| t.native())
                .and_then(|n| n.resume);
            let first = ask
                .blocks
                .first()
                .map(|b| b.text.clone())
                .unwrap_or_default();
            self.0.lock().push((first, resume));
            Box::pin(async { End::ok("") })
        }
    }

    /// A large session gets Claude Code's `/compact` on itself shortly before its cache
    /// expires, once; a small one, or one whose conversation took a turn since, gets nothing.
    #[tokio::test(start_paused = true)]
    async fn a_large_session_is_compacted_before_its_cache_expires() {
        let dir = tempfile::tempdir().unwrap();
        let heard = Arc::new(Mutex::new(Vec::new()));
        let shared = Arc::clone(&heard);
        let (engine, _rx) = crate::Engine::start_on(
            tokio::runtime::Handle::current(),
            crate::Options {
                paths: Paths::in_dir(dir.path()),
                factory: Arc::new(move |_, _| {
                    Some(Arc::new(Heard(Arc::clone(&shared))) as Arc<dyn alpaa_core::Provider>)
                }),
                pricer: Arc::new(|_, _| 0),
                features: Default::default(),
            },
        );
        engine.set_config(|c| {
            c.connectors.push(ConnectorConfig {
                id: "claude".into(),
                ..crate::connect::tests::of(ConnectorKind::AnthropicAccount)
            })
        });
        let pick = Pick {
            connector: "claude".into(),
            model: "opus".into(),
            effort: None,
            speed: None,
        };
        let id = engine.create().id;
        let session = Session {
            connector: "claude".into(),
            id: "s1".into(),
            upto: 0,
            folder: String::new(),
        };
        engine.inner.convs.lock().update(&id, |m| {
            m.smart.on = Some(false);
            m.smart.session = Some(session);
        });
        arm(&engine.inner, &id, &pick, 50_000);
        tokio::time::sleep(TTL).await;
        assert!(heard.lock().is_empty(), "too small to be worth a call");
        arm(&engine.inner, &id, &pick, 150_000);
        tokio::time::sleep(TTL - LEAD - Duration::from_secs(1)).await;
        assert!(heard.lock().is_empty(), "not before its time");
        tokio::time::sleep(Duration::from_secs(5)).await;
        assert_eq!(
            *heard.lock(),
            [("/compact".to_string(), Some("s1".to_string()))]
        );
        // A turn since: nothing waits any more.
        arm(&engine.inner, &id, &pick, 150_000);
        disarm(&id);
        tokio::time::sleep(TTL).await;
        assert_eq!(heard.lock().len(), 1);
    }
}
