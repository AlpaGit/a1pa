//! The thread a coding call runs on, and why it keeps one id from one turn to the next.
//!
//! Codex's prompt cache follows its session: ChatGPT routes the cache by the session id Codex
//! sends, the id of the root thread (Codex 0.166, `ModelClient::responses_session_id`; its
//! `prompt_cache_key` defaults to the same). A fresh thread a call, as a fresh session a turn
//! asks (docs/MEMORY.md §7), so read nothing of the turn before: measured, about 15 000 tokens
//! of tools and view written anew at each turn's first request.
//!
//! So a conversation's calls resume one thread id, derived from the conversation's key
//! (`ToolHost::conversation`), from a rollout of our own that holds only the thread's opening
//! (`session_meta`): no turn, no message, nothing from the call before. Each call writes it anew
//! in its scratch folder (`thread/resume` with its `path`); the view stays the only continuity,
//! and the cache follows (measured: 98.8 % of the prefix read from the second turn on). Codex
//! then counts the thread among the account's (its state database) as it counts a `codex exec`
//! run: one entry per conversation, updated at each turn, out of its interactive lists (source
//! `exec`), and one for all of the account's compactions, whose rollout goes with the call's
//! scratch folder. Deleting it is not offered:
//! `thread/delete` takes only an archived thread, whose rollout Codex moved into the account's
//! own folder (seen live, Codex 0.166). Without a key, or if Codex refuses the resume (its
//! `path` is marked unstable), the call starts a fresh ephemeral thread, as before.

use std::path::{Path, PathBuf};

use alpaa_core::Ask;
use serde_json::json;

/// The key of a compaction's thread: one for all of the account's compactions (a compaction has
/// no conversation of its own to go by). Its prefix, its own view, is read from the cache by its
/// content all the same, and Codex lists one thread for them all.
const COMPACTIONS: &str = "compactions";

/// The key a call's thread id is drawn from: the conversation's (`ToolHost::conversation`) for a
/// turn, the compactions' for a compaction (no tools, nobody waits). None: nothing to go by (a
/// side question or a commit message: no tools, and no compaction's).
pub(super) fn key(ask: &Ask) -> Option<String> {
    match &ask.tools {
        Some(tools) => tools.conversation(),
        None if ask.foreground => None,
        None => Some(COMPACTIONS.to_string()),
    }
}

/// The thread id of a conversation's calls on an account: a UUID drawn from both, the same for
/// every call, from one build of a1pa to the next.
pub(super) fn thread_id(connector: &str, conversation: &str) -> String {
    let half = |salt: u8| {
        let mut h = Fnv::default();
        h.write(&[salt]);
        h.write(connector.as_bytes());
        h.write(&[0]);
        h.write(conversation.as_bytes());
        h.0
    };
    let n = (u128::from(half(1)) << 64) | u128::from(half(2));
    // A version 4, RFC variant UUID, as Codex parses thread ids.
    let n = (n & !(0xF << 76) & !(0x3 << 62)) | (0x4 << 76) | (0x2 << 62);
    let hex = format!("{n:032x}");
    format!(
        "{}-{}-{}-{}-{}",
        &hex[..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..]
    )
}

/// FNV-1a, 64 bits: the standard library's hasher may change from one Rust release to the next,
/// and with it every thread id (a cache written anew, a thread more in Codex's list).
struct Fnv(u64);

impl Default for Fnv {
    fn default() -> Fnv {
        Fnv(0xcbf2_9ce4_8422_2325)
    }
}

impl Fnv {
    fn write(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.0 = (self.0 ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3);
        }
    }
}

/// Codex's version from its `userAgent` (`originator/0.166.0 (…)`), as its rollouts record it.
pub(super) fn version(user_agent: &str) -> &str {
    user_agent
        .split_whitespace()
        .next()
        .and_then(|first| first.split('/').nth(1))
        .filter(|v| !v.is_empty())
        .unwrap_or("0.0.0")
}

/// Writes in `dir` the rollout a call resumes: the thread's opening only, our system prompt as
/// its instructions. Its path.
pub(super) async fn rollout(
    dir: &Path,
    id: &str,
    cwd: &Path,
    system: &str,
    version: &str,
) -> std::io::Result<PathBuf> {
    let now = chrono::Utc::now()
        .format("%Y-%m-%dT%H:%M:%S%.3fZ")
        .to_string();
    let meta = json!({
        "timestamp": now,
        "ordinal": 0,
        "type": "session_meta",
        "payload": {
            "session_id": id,
            "id": id,
            "timestamp": now,
            "cwd": cwd.display().to_string(),
            "originator": "a1pa",
            "cli_version": version,
            "source": "exec",
            "thread_source": "user",
            "model_provider": "openai",
            "base_instructions": {"text": system},
        },
    });
    let path = dir.join(format!("rollout-{id}.jsonl"));
    tokio::fs::write(&path, format!("{meta}\n")).await?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use alpaa_core::{Block, Pick, ToolHost};

    use super::*;

    #[test]
    fn one_id_per_conversation_and_account() {
        let a = thread_id("chatgpt-1", "conv-a");
        assert_eq!(a, thread_id("chatgpt-1", "conv-a"), "the same every call");
        assert_ne!(a, thread_id("chatgpt-1", "conv-b"));
        assert_ne!(a, thread_id("chatgpt-2", "conv-a"));
        assert_ne!(thread_id("ab", "c"), thread_id("a", "bc"));
        let parts: Vec<&str> = a.split('-').collect();
        assert_eq!(
            parts.iter().map(|p| p.len()).collect::<Vec<_>>(),
            [8, 4, 4, 4, 12]
        );
        assert!(parts[2].starts_with('4'), "version 4: {a}");
        assert!("89ab".contains(&parts[3][..1]), "RFC variant: {a}");
        // Drawn the same way by every build: a conversation keeps its thread across updates.
        assert_eq!(a, "9193a9ae-431e-4f93-b566-1eab89d26e76");
    }

    #[test]
    fn a_turn_goes_by_its_conversation_and_compactions_share_one_key() {
        let ask = |tools: Option<Arc<dyn ToolHost>>| Ask {
            pick: Pick {
                connector: "c".into(),
                model: "m".into(),
                effort: None,
                speed: None,
            },
            system: "S".into(),
            blocks: vec![Block::new("view", true), Block::new("turn", false)],
            imgs: Vec::new(),
            foreground: tools.is_some(),
            tools,
        };
        assert_eq!(key(&ask(None)), Some(COMPACTIONS.into()));
        // No tools, yet someone waits (a side question): not the compactions' thread.
        let side = Ask {
            foreground: true,
            ..ask(None)
        };
        assert_eq!(key(&side), None);
        assert_eq!(
            key(&ask(Some(Arc::new(In(Some("conv-1".into())))))),
            Some("conv-1".into())
        );
        assert_eq!(
            key(&ask(Some(Arc::new(In(None))))),
            None,
            "nothing to go by"
        );
    }

    /// A conversation's tools, or none known.
    struct In(Option<String>);

    impl ToolHost for In {
        fn specs(&self) -> Vec<alpaa_core::ToolSpec> {
            Vec::new()
        }

        fn call(
            &self,
            _: String,
            _: serde_json::Value,
        ) -> alpaa_core::BoxFuture<'static, alpaa_core::Say> {
            Box::pin(async { alpaa_core::Say::default() })
        }

        fn conversation(&self) -> Option<String> {
            self.0.clone()
        }
    }

    #[test]
    fn codexs_version_from_its_user_agent() {
        assert_eq!(
            version("a1pa/0.166.0 (Windows 10.0.26100; x86_64) unknown"),
            "0.166.0"
        );
        assert_eq!(version(""), "0.0.0");
        assert_eq!(version("codex"), "0.0.0");
    }

    #[tokio::test]
    async fn the_rollout_holds_the_opening_only() {
        let dir = std::env::temp_dir().join(format!("a1pa-rollout-test-{}", std::process::id()));
        tokio::fs::create_dir_all(&dir).await.unwrap();
        let path = rollout(&dir, "id-1", Path::new("D:/p"), "SYSTEM", "0.166.0")
            .await
            .unwrap();
        let text = tokio::fs::read_to_string(&path).await.unwrap();
        assert_eq!(text.lines().count(), 1);
        let v: serde_json::Value = serde_json::from_str(text.trim()).unwrap();
        assert_eq!(v["type"], "session_meta");
        assert_eq!(v["payload"]["id"], "id-1");
        assert_eq!(v["payload"]["session_id"], "id-1");
        assert_eq!(v["payload"]["base_instructions"]["text"], "SYSTEM");
        assert_eq!(v["payload"]["cli_version"], "0.166.0");
        let _ = tokio::fs::remove_dir_all(&dir).await;
    }
}
