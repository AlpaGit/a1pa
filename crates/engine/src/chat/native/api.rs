//! Replay the recent history that fits in one API call, without splitting messages.
use super::handoff::newest;
use crate::Inner;
use crate::chat::{Chat, fit::TOKEN_BYTES};
use alpaa_core::Past;

/// Leave room for tools, instructions and output.
pub(crate) const ROOM: u64 = 33_000;
/// A window the provider does not tell, in tokens: a small one, so the chat stays within it.
const UNKNOWN: u64 = 32_768;

pub(crate) fn threshold(context: u64) -> u64 {
    let context = if context == 0 { UNKNOWN } else { context };
    (context - ROOM.min(context / 2)).saturating_mul(TOKEN_BYTES)
}

pub(crate) fn past(inner: &Inner, chat: &Chat, context: u64, first: u64) -> Vec<Past> {
    let mut limit = threshold(context);
    let mut st = chat.st.lock();
    st.shrunk = std::mem::take(&mut st.shrink);
    if st.shrunk {
        limit /= 2;
    }
    drop(st);
    // Owned by the call. Move the journal text straight into the API message unless a
    // stored file name needs expansion on this machine.
    let mut out = Vec::new();
    for s in newest(
        &chat.mem,
        0,
        chat.mem.count(),
        u64::MAX,
        limit,
        u64::MAX,
        first,
    ) {
        let text = match inner.files.expand(&s.text) {
            std::borrow::Cow::Owned(here) => here,
            std::borrow::Cow::Borrowed(_) => s.text,
        };
        let Some(left) = limit.checked_sub(text.len() as u64) else {
            break;
        };
        limit = left;
        out.push(Past {
            user: matches!(s.kind, alpaa_core::Kind::User | alpaa_core::Kind::Note),
            text,
            mark: false,
        });
    }
    out.reverse();
    if let Some(last) = out.iter_mut().rev().find(|p| p.user) {
        last.mark = true;
    }
    out
}
