//! The recall tool, with Smart-Compact off (docs/MEMORY.md §9 bis): the journal word for word, a
//! page at a time. A new session is handed some of the chat before it; recall reads the rest, as
//! `zoom` opens a line of the view with Smart-Compact on.

use alpaa_core::ToolSpec;
use alpaa_memory::Memory;
use alpaa_memory::text::CAP;
use serde_json::json;

pub(crate) const NAME: &str = "recall";

pub(crate) fn spec() -> ToolSpec {
    ToolSpec {
        name: NAME.into(),
        description: "Read this chat's messages word for word from message id on, a page at a \
                      time: every message written in it, tool steps included, those this \
                      session was not handed too. Ends saying where to go on."
            .into(),
        schema: json!({
            "type": "object",
            "properties": { "id": { "type": "integer" } },
            "required": ["id"],
        }),
    }
}

/// Message `k` as a line of a page: `k|kind: text`, kind and images named as the model reads them.
pub(crate) fn line(mem: &Memory, k: u64) -> String {
    // Allocated: the line, measured before it goes in a page.
    match mem.message(k) {
        Some(r) => format!("{k}|{}\n", r.show()),
        None => format!("{k}|(unreadable)\n"),
    }
}

/// The lines of the messages from `id` on, as many whole pages as fit `CAP` characters (one at
/// least, as a page never holds more), and the first message left after them.
pub(crate) fn pages(mem: &Memory, id: u64) -> (String, u64) {
    let count = mem.count();
    // Allocated: the page read, built once per call.
    let mut out = String::new();
    let mut chars = 0;
    let mut next = id;
    while next < count {
        // A page past `CAP` waits for the next call.
        let line = line(mem, next);
        let n = line.chars().count();
        if next > id && chars + n > CAP {
            break;
        }
        chars += n;
        out.push_str(&line);
        next += 1;
    }
    (out, next)
}

/// The messages from `id` on, as many whole pages as fit `CAP` characters (one at least, as a
/// page never holds more), then where to go on.
pub(crate) fn recall(mem: &Memory, id: u64) -> String {
    let count = mem.count();
    if id >= count {
        // Allocated: the tool's short answer.
        return match count {
            0 => "The chat holds no message yet.".into(),
            n => format!("No message {id}: the chat holds messages 0 to {}.", n - 1),
        };
    }
    let (mut out, next) = pages(mem, id);
    // Allocated: the closing mark, a few dozen bytes.
    if next < count {
        out.push_str(&format!(
            "[messages {id} to {} of {count}; go on with recall({next})]",
            next - 1
        ));
    } else {
        out.push_str(&format!(
            "[messages {id} to {}: the end of the chat]",
            count - 1
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::super::tests::memory_of;
    use super::*;
    use alpaa_core::Kind;

    /// Pages from where asked, whole, as many as fit a page; then where to go on, to the end.
    #[tokio::test]
    async fn recall_pages_through_the_journal() {
        let long = "x".repeat(CAP / 3);
        let msgs: Vec<(Kind, String)> = (0..7)
            .map(|k| {
                let kind = if k % 2 == 0 { Kind::User } else { Kind::Agent };
                (kind, format!("{k} {long}"))
            })
            .collect();
        let (_dir, mem) = memory_of(&msgs);
        let first = recall(&mem, 0);
        assert!(first.starts_with("0|user: 0 "), "{}", &first[..20]);
        assert!(first.contains("\n1|a1pa: 1 "));
        assert!(first.ends_with("[messages 0 to 1 of 7; go on with recall(2)]"));
        let last = recall(&mem, 6);
        assert!(last.starts_with("6|user: 6 "));
        assert!(last.ends_with("[messages 6 to 6: the end of the chat]"));
        assert_eq!(
            recall(&mem, 9),
            "No message 9: the chat holds messages 0 to 6."
        );
        mem.close().await;
    }
}
