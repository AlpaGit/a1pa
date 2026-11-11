//! What a Claude Code session is handed and what it took: the call's first message, laid out so
//! its view is read from the cache from one turn to the next, and the mode it started in.
//!
//! The cache (docs/MEMORY.md §6, docs/CONNECTORS.md §6.7). Claude Code marks two cache entries
//! itself: the end of its system prompt and the end of the last message. Our whole text used to
//! go as one block of that message, so nothing in it ended an entry before its end, and each
//! turn wrote the view anew. Each block of the call now goes as a text block of its own, and a
//! marked block (the view's mark, §5.4) carries `cache_control`: Claude Code hands the blocks of a
//! user message to the API as they come, marks included, adding its own on the last one
//! (verified in its 2.1.319 binary, and live). The entry the view's mark wrote on one turn is a
//! prefix of the next turn's view between batches, which the API finds by looking back from the
//! new mark: the view is read from the cache, as with the API connector. Two settings of its
//! environment make it hold (`claude_env::env`): its context of the session goes before our
//! text, not after it, and every entry lives 5 minutes, ours as its own.

use alpaa_core::{Block, Img, Mode};
use serde_json::{Value, json};

use crate::anthropic;

/// How many marks of ours a message may carry: the API takes 4 a request, and Claude Code uses
/// 2 (the end of its system prompt, the end of the last message), more in a version that marks
/// more. One is all the view needs: the API looks back from it for the entry the turn before
/// wrote.
const MARKS: usize = 1;

/// The call's first message as a line of Claude Code's input: a text block per block (an empty
/// one left out, as the API refuses it), the marked ones but the last with `cache_control` (the
/// last block is the one Claude Code marks), at most `MARKS` of them (the latest), then the
/// images. A command of Claude Code's the user sent (`command`, a single block with no image)
/// goes as the message's whole text, as typed: the way its documentation sends a command
/// (code.claude.com, Agent SDK, Slash commands, read 2026-11-09: "Send a command by including it
/// in your prompt string").
pub(crate) fn first(blocks: &[Block], imgs: &[Img], command: bool) -> String {
    if let ([one], true, true) = (blocks, imgs.is_empty(), command) {
        let line = json!({"type": "user", "message": {"role": "user", "content": one.text}});
        // Allocated: the line Claude Code reads, once per call.
        return format!("{line}\n");
    }
    let last = blocks.len().saturating_sub(1);
    let marked: Vec<usize> = (0..last).filter(|&i| blocks[i].mark).collect();
    let kept = &marked[marked.len().saturating_sub(MARKS)..];
    let mut content: Vec<Value> = blocks
        .iter()
        .enumerate()
        .filter(|(_, b)| !b.text.trim().is_empty())
        .map(|(i, b)| {
            // Never a slash command of Claude Code's: the user's words (`words`).
            let mut block = json!({"type": "text", "text": super::words::as_words(&b.text)});
            if kept.contains(&i) {
                block["cache_control"] = json!({"type": "ephemeral"});
            }
            block
        })
        .collect();
    content.extend(imgs.iter().map(anthropic::image));
    line(content)
}

/// A new session's id, Smart-Compact off: a random version 4 UUID, as `--session-id` takes it.
pub(crate) fn new_id() -> String {
    use std::hash::{BuildHasher, Hasher};
    // Each `RandomState` is seeded anew: two draws, with the time, make the 128 bits.
    let draw = |salt: u8| {
        let mut h = std::collections::hash_map::RandomState::new().build_hasher();
        h.write_u8(salt);
        h.write_u128(
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos()),
        );
        h.finish()
    };
    let n = (u128::from(draw(1)) << 64) | u128::from(draw(2));
    let n = (n & !(0xF << 76) & !(0x3 << 62)) | (0x4 << 76) | (0x2 << 62);
    // Allocated: the id, as the command line and the conversation keep it.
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

/// A message handed during the call as a line of Claude Code's input: the text, then the images.
pub(crate) fn user(text: &str, imgs: &[Img]) -> String {
    let text = super::words::as_words(text);
    line(anthropic::content(&[text.as_ref()], imgs))
}

fn line(content: Vec<Value>) -> String {
    let line = json!({"type": "user", "message": {"role": "user", "content": content}});
    format!("{line}\n")
}

/// What a session that started in `took` (its `permissionMode`, from `system/init`) leaves to do
/// when `asked` was asked: run on, or run again in another mode.
///
/// - Full access refused (a setting of the user's, root): Auto; the
///   conversation switches and says so.
/// - Auto refused (`disableAutoMode`, a model without it): Manual, passed explicitly, so what
///   Claude Code forwards comes to the user as cards. Never left where it
///   fell (`dontAsk`, the user's `defaultMode`, would refuse everything without a word).
/// - Accepting edits refused, or plan mode: Manual alike (its cards let the user refuse what
///   a plan would not do). Manual itself is never run again.
pub(crate) fn again(asked: Mode, took: &str) -> Option<Mode> {
    match (asked, took) {
        (Mode::Full, "bypassPermissions")
        | (Mode::Plan, "plan")
        | (Mode::Auto, "auto" | "default")
        | (Mode::Edits, "acceptEdits" | "default")
        | (Mode::Supervised, _) => None,
        (Mode::Full, _) => Some(Mode::Auto),
        (Mode::Auto | Mode::Edits | Mode::Plan, _) => Some(Mode::Supervised),
    }
}

/// The mode a session runs in, from its `permissionMode`: what decides whether its prompts are
/// approved on their own (Auto) or come to the user. None: one we do not run in.
pub(crate) fn mode_of(took: &str) -> Option<Mode> {
    match took {
        "plan" => Some(Mode::Plan),
        "default" => Some(Mode::Supervised),
        "acceptEdits" => Some(Mode::Edits),
        "auto" => Some(Mode::Auto),
        "bypassPermissions" => Some(Mode::Full),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn content(line: &str) -> Vec<Value> {
        let v: Value = serde_json::from_str(line.trim()).unwrap();
        v["message"]["content"].as_array().unwrap().clone()
    }

    #[test]
    fn the_views_mark_goes_to_the_api_and_the_last_block_is_left_to_claude_code() {
        let blocks = [
            Block::new("<chat>\n", false),
            Block::new("0+1|a\n1+1|b\n2+1|c\n3+1|d\n", true),
            Block::new("4+1|e\n</chat>\n", false),
            Block::new("Now: 2026-11-08 07:00 (Sunday)\n\n", false),
            Block::new("", false),
            Block::new("Turn: the user's new message:\n\nhi", true),
        ];
        let got = content(&first(&blocks, &[], false));
        let texts: Vec<&str> = got.iter().map(|b| b["text"].as_str().unwrap()).collect();
        assert_eq!(
            texts.concat(),
            blocks.iter().map(|b| b.text.as_str()).collect::<String>(),
            "the same text, in the same order, nothing added"
        );
        assert_eq!(got.len(), 5, "the empty block left out");
        let marked: Vec<usize> = (0..got.len())
            .filter(|&i| got[i].get("cache_control").is_some())
            .collect();
        assert_eq!(marked, [1], "the view's mark only");
        assert_eq!(got[1]["cache_control"], json!({"type": "ephemeral"}));
    }

    #[test]
    fn at_most_one_mark_of_ours_the_latest() {
        let blocks: Vec<Block> = (0..5).map(|i| Block::new(format!("b{i}"), true)).collect();
        let got = content(&first(&blocks, &[], false));
        let marked: Vec<usize> = (0..got.len())
            .filter(|&i| got[i].get("cache_control").is_some())
            .collect();
        assert_eq!(marked, [3]);
    }

    #[test]
    fn images_follow_the_text() {
        let img = Img {
            mime: "image/png".into(),
            data: std::sync::Arc::from(&b"png"[..]),
        };
        let got = content(&first(&[Block::new("look", true)], &[img], false));
        assert_eq!(got[0]["text"], "look");
        assert!(got[0].get("cache_control").is_none());
        assert_eq!(got[1]["type"], "image");
    }

    #[test]
    fn a_mode_refused_falls_back_and_never_lands_in_dont_ask() {
        assert_eq!(again(Mode::Full, "bypassPermissions"), None);
        assert_eq!(again(Mode::Full, "default"), Some(Mode::Auto));
        assert_eq!(again(Mode::Full, "dontAsk"), Some(Mode::Auto));
        assert_eq!(again(Mode::Auto, "auto"), None);
        assert_eq!(again(Mode::Auto, "default"), None, "Manual: cards");
        assert_eq!(again(Mode::Auto, "dontAsk"), Some(Mode::Supervised));
        assert_eq!(again(Mode::Edits, "acceptEdits"), None);
        assert_eq!(again(Mode::Edits, "dontAsk"), Some(Mode::Supervised));
        assert_eq!(again(Mode::Supervised, "dontAsk"), None, "no loop");
        assert_eq!(again(Mode::Plan, "plan"), None);
        assert_eq!(
            again(Mode::Plan, "dontAsk"),
            Some(Mode::Supervised),
            "cards, not silence"
        );
        assert_eq!(mode_of("auto"), Some(Mode::Auto));
        assert_eq!(mode_of("dontAsk"), None);
    }

    /// A user's message that starts with `/` reaches the model as words, at a call's start and
    /// handed during it: Claude Code reads a slash command in a turn's last text block.
    #[test]
    fn a_message_starting_with_a_slash_is_never_a_command() {
        let at_start = content(&first(&[Block::new("/goal ship it", true)], &[], false));
        let during = content(&user("/compact", &[]));
        for (got, text) in [(at_start, "/goal ship it"), (during, "/compact")] {
            let last = got.last().and_then(|b| b["text"].as_str()).unwrap();
            assert!(!last.trim_start().starts_with('/'), "{last:?}");
            assert!(last.ends_with(text), "word for word: {last:?}");
        }
    }

    /// A command of Claude Code's the user sent goes as the message's whole text, as typed;
    /// with an image, or among other blocks, it stays words.
    #[test]
    fn a_command_the_user_sent_goes_as_typed() {
        let line: Value =
            serde_json::from_str(&first(&[Block::new("/review 12", true)], &[], true)).unwrap();
        assert_eq!(line["message"]["content"], "/review 12");
        let two = [Block::new("view", true), Block::new("/review", true)];
        let got = content(&first(&two, &[], true));
        let last = got.last().and_then(|b| b["text"].as_str()).unwrap();
        assert!(!last.starts_with('/'), "{last:?}");
    }
}
